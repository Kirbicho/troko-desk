use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use candle_core::quantized::gguf_file;
use candle_core::{DType, Device, Tensor};
use candle_transformers::generation::LogitsProcessor;
use candle_transformers::models::{quantized_llama, quantized_qwen2};
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::State;
use tokenizers::Tokenizer;
use tokio::io::AsyncWriteExt;

use crate::db::AppState;

const SYSTEM_PROMPT: &str =
    "Eres Troko, un asistente de escritorio en español. Responde de forma breve, clara y útil.";
const MAX_PROMPT_TOKENS: usize = 3000;
const MAX_NEW_TOKENS: usize = 160;

#[derive(serde::Deserialize, Clone)]
pub struct ChatTurn {
    pub role: String,
    pub text: String,
}

pub struct LoadedModel {
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
    pub size_bytes: u64,
    weights: Weights,
    tokenizer: Tokenizer,
    eos_token_ids: Vec<u32>,
    template: ChatTemplate,
}

enum Weights {
    Qwen2(quantized_qwen2::ModelWeights),
    Llama(quantized_llama::ModelWeights),
}

impl Weights {
    fn forward(&mut self, x: &Tensor, index_pos: usize) -> candle_core::Result<Tensor> {
        match self {
            Weights::Qwen2(m) => m.forward(x, index_pos),
            Weights::Llama(m) => m.forward(x, index_pos),
        }
    }

    fn clear_kv_cache(&mut self) {
        match self {
            Weights::Qwen2(m) => m.clear_kv_cache(),
            Weights::Llama(m) => m.clear_kv_cache(),
        }
    }
}

#[derive(Clone, Copy)]
enum ChatTemplate {
    ChatMl,
    Llama3,
    Llama2,
    Gemma,
}

impl ChatTemplate {
    fn detect(template: Option<&str>) -> Self {
        let t = template.unwrap_or("");
        if t.contains("<|im_start|>") {
            ChatTemplate::ChatMl
        } else if t.contains("<|start_header_id|>") {
            ChatTemplate::Llama3
        } else if t.contains("[INST]") {
            ChatTemplate::Llama2
        } else if t.contains("<start_of_turn>") {
            ChatTemplate::Gemma
        } else {
            ChatTemplate::ChatMl
        }
    }

    fn render(self, system: &str, user: &str) -> String {
        match self {
            ChatTemplate::ChatMl => format!(
                "<|im_start|>system\n{system}<|im_end|>\n<|im_start|>user\n{user}<|im_end|>\n<|im_start|>assistant\n"
            ),
            ChatTemplate::Llama3 => format!(
                "<|start_header_id|>system<|end_header_id|>\n\n{system}<|eot_id|><|start_header_id|>user<|end_header_id|>\n\n{user}<|eot_id|><|start_header_id|>assistant<|end_header_id|>\n\n"
            ),
            ChatTemplate::Llama2 => {
                format!("[INST] <<SYS>>\n{system}\n<</SYS>>\n\n{user} [/INST]")
            }
            ChatTemplate::Gemma => format!(
                "<start_of_turn>user\n{system}\n\n{user}<end_of_turn>\n<start_of_turn>model\n"
            ),
        }
    }

    fn render_turns(self, system: &str, history: &[ChatTurn], user: &str) -> String {
        if history.is_empty() {
            return self.render(system, user);
        }
        match self {
            ChatTemplate::ChatMl => {
                let mut out = format!("<|im_start|>system\n{system}<|im_end|>\n");
                for turn in history {
                    let role = if turn.role == "me" { "user" } else { "assistant" };
                    out.push_str(&format!("<|im_start|>{role}\n{}<|im_end|>\n", turn.text));
                }
                out.push_str(&format!(
                    "<|im_start|>user\n{user}<|im_end|>\n<|im_start|>assistant\n"
                ));
                out
            }
            ChatTemplate::Llama3 => {
                let mut out =
                    format!("<|start_header_id|>system<|end_header_id|>\n\n{system}<|eot_id|>");
                for turn in history {
                    let role = if turn.role == "me" { "user" } else { "assistant" };
                    out.push_str(&format!(
                        "<|start_header_id|>{role}<|end_header_id|>\n\n{}<|eot_id|>",
                        turn.text
                    ));
                }
                out.push_str(&format!("<|start_header_id|>user<|end_header_id|>\n\n{user}<|eot_id|><|start_header_id|>assistant<|end_header_id|>\n\n"));
                out
            }
            ChatTemplate::Llama2 => {
                let mut out = String::new();
                let mut first = true;
                for turn in history {
                    if turn.role == "me" {
                        if first {
                            out.push_str(&format!(
                                "[INST] <<SYS>>\n{system}\n<</SYS>>\n\n{} [/INST]",
                                turn.text
                            ));
                            first = false;
                        } else {
                            out.push_str(&format!("[INST] {} [/INST]", turn.text));
                        }
                    } else {
                        out.push_str(&format!(" {} </s>", turn.text));
                    }
                }
                if first {
                    out.push_str(&format!(
                        "[INST] <<SYS>>\n{system}\n<</SYS>>\n\n{user} [/INST]"
                    ));
                } else {
                    out.push_str(&format!("[INST] {user} [/INST]"));
                }
                out
            }
            ChatTemplate::Gemma => {
                let mut out = String::new();
                for turn in history {
                    let who = if turn.role == "me" { "user" } else { "model" };
                    out.push_str(&format!("<start_of_turn>{who}\n{}<end_of_turn>\n", turn.text));
                }
                out.push_str(&format!(
                    "<start_of_turn>user\n{system}\n\n{user}<end_of_turn>\n<start_of_turn>model\n"
                ));
                out
            }
        }
    }
}

#[derive(Default)]
pub struct AiEngine {
    pub model: Option<LoadedModel>,
}

fn lock_engine(
    handle: &Arc<Mutex<AiEngine>>,
    wait: std::time::Duration,
) -> Result<std::sync::MutexGuard<'_, AiEngine>, String> {
    let started = std::time::Instant::now();
    loop {
        match handle.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::Poisoned(p)) => return Ok(p.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => {
                if started.elapsed() >= wait {
                    return Err("El modelo está ocupado; intenta de nuevo".to_string());
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
}

pub fn quick_reply(
    handle: &Arc<Mutex<AiEngine>>,
    prompt: &str,
    max_tokens: usize,
) -> Result<String, String> {
    let mut engine = lock_engine(handle, std::time::Duration::from_secs(3))?;
    let model = engine
        .model
        .as_mut()
        .ok_or_else(|| "No hay modelo cargado".to_string())?;
    generate(model, &[], prompt, 0.4, max_tokens, &mut |_| {})
}

pub(crate) fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn find_tokenizer(model: &Path) -> Option<PathBuf> {
    let dir = model.parent().unwrap_or_else(|| Path::new("."));
    let stem = model.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    [dir.join("tokenizer.json"), dir.join(format!("{stem}.tokenizer.json"))]
        .into_iter()
        .find(|candidate| candidate.exists())
}

fn sanitize_model_file_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err("Nombre de archivo no válido".to_string());
    }
    if !name.to_ascii_lowercase().ends_with(".gguf") {
        return Err("El archivo debe terminar en .gguf".to_string());
    }
    Ok(name.to_string())
}

fn file_name_from_url(url: &str) -> Option<String> {
    let clean = url.split(['?', '#']).next().unwrap_or(url);
    let segment = clean.trim_end_matches('/').rsplit('/').next()?;
    if segment.is_empty() {
        None
    } else {
        Some(segment.to_string())
    }
}

fn is_gguf_file(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map(|_| &magic == b"GGUF")
        .unwrap_or(false)
}

fn cleanup_previous_model(models_dir: &Path, old: &Path) -> bool {
    let dir = models_dir
        .canonicalize()
        .unwrap_or_else(|_| models_dir.to_path_buf());
    let old_path = match old.canonicalize() {
        Ok(p) => p,
        Err(_) => return false,
    };
    if !old_path.starts_with(&dir) || !old_path.exists() {
        return false;
    }
    std::fs::remove_file(&old_path).is_ok()
}

async fn download_file(
    url: &str,
    part: &Path,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<(String, u64), String> {
    let client = reqwest::Client::new();
    let response = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("La descarga falló: HTTP {}", response.status()));
    }
    let total = response.content_length();
    let mut file = tokio::fs::File::create(part).await.map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;
    let mut last_emit = 0u64;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;
        if downloaded - last_emit >= 1024 * 1024 || Some(downloaded) == total {
            last_emit = downloaded;
            on_progress(downloaded, total);
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    on_progress(downloaded, total);
    Ok((format!("{:x}", hasher.finalize()), downloaded))
}

fn eos_token_ids(tokenizer: &Tokenizer) -> Vec<u32> {
    ["<|im_end|>", "<|endoftext|>", "<|eot_id|>", "</s>", "<end_of_turn>"]
        .iter()
        .filter_map(|t| tokenizer.token_to_id(t))
        .collect()
}

pub fn load_model(path: &Path) -> Result<LoadedModel, String> {
    if !path.exists() {
        return Err(format!("No existe el archivo: {}", path.display()));
    }
    let size_bytes = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let sha256 = sha256_file(path)?;
    let tokenizer_path = find_tokenizer(path).ok_or_else(|| {
        "No encontré tokenizer.json junto al modelo. Colócalo en la misma carpeta con ese nombre."
            .to_string()
    })?;
    let tokenizer = Tokenizer::from_file(&tokenizer_path).map_err(|e| e.to_string())?;

    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let content = gguf_file::Content::read(&mut file).map_err(|e| e.to_string())?;
    let arch = content
        .metadata
        .get("general.architecture")
        .and_then(|v| v.to_string().ok())
        .cloned()
        .unwrap_or_default();
    let chat_template = content
        .metadata
        .get("tokenizer.chat_template")
        .and_then(|v| v.to_string().ok())
        .cloned();

    let device = Device::Cpu;
    let weights = match arch.as_str() {
        "qwen2" => Weights::Qwen2(
            quantized_qwen2::ModelWeights::from_gguf(content, &mut file, &device)
                .map_err(|e| e.to_string())?,
        ),
        "llama" => Weights::Llama(
            quantized_llama::ModelWeights::from_gguf(content, &mut file, &device)
                .map_err(|e| e.to_string())?,
        ),
        other => return Err(format!("Arquitectura no soportada: «{other}». Se admiten Qwen2 y Llama.")),
    };

    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("modelo")
        .to_string();

    Ok(LoadedModel {
        name,
        path: path.to_path_buf(),
        sha256,
        size_bytes,
        weights,
        eos_token_ids: eos_token_ids(&tokenizer),
        template: ChatTemplate::detect(chat_template.as_deref()),
        tokenizer,
    })
}

pub fn generate(
    model: &mut LoadedModel,
    history: &[ChatTurn],
    user: &str,
    temperature: f64,
    max_new_tokens: usize,
    on_token: &mut dyn FnMut(&str),
) -> Result<String, String> {
    let prompt = model.template.render_turns(SYSTEM_PROMPT, history, user);
    let encoding = model.tokenizer.encode(prompt, true).map_err(|e| e.to_string())?;
    let mut tokens: Vec<u32> = encoding.get_ids().to_vec();
    if tokens.is_empty() {
        return Err("El mensaje quedó vacío al tokenizarse.".to_string());
    }
    if tokens.len() > MAX_PROMPT_TOKENS {
        tokens = tokens[tokens.len() - MAX_PROMPT_TOKENS..].to_vec();
    }

    let eos = model.eos_token_ids.clone();
    let device = Device::Cpu;
    let mut sampler = LogitsProcessor::new(
        42,
        Some(temperature.clamp(0.01, 2.0)),
        Some(0.9),
    );

    model.weights.clear_kv_cache();

    let input = Tensor::new(tokens.as_slice(), &device).map_err(|e| e.to_string())?.unsqueeze(0).map_err(|e| e.to_string())?;
    let logits = model.weights.forward(&input, 0).map_err(|e| e.to_string())?;
    let start = tokens.len();
    let mut last = logits.squeeze(0).map_err(|e| e.to_string())?.to_dtype(DType::F32).map_err(|e| e.to_string())?;

    let mut generated: Vec<u32> = Vec::new();
    let mut emitted = String::new();
    for _ in 0..max_new_tokens {
        let next = sampler.sample(&last).map_err(|e| e.to_string())?;
        if eos.contains(&next) {
            break;
        }
        generated.push(next);
        let full = model.tokenizer.decode(&generated, true).map_err(|e| e.to_string())?;
        if full.len() >= emitted.len() && full.starts_with(&emitted) {
            let delta = full[emitted.len()..].to_string();
            emitted = full;
            if !delta.is_empty() {
                on_token(&delta);
            }
        }
        let position = start + generated.len() - 1;
        let token = Tensor::new(&[next], &device).map_err(|e| e.to_string())?.unsqueeze(0).map_err(|e| e.to_string())?;
        let out = model.weights.forward(&token, position).map_err(|e| e.to_string())?;
        last = out.squeeze(0).map_err(|e| e.to_string())?.to_dtype(DType::F32).map_err(|e| e.to_string())?;
    }

    Ok(emitted)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub model: Option<String>,
    pub ready: bool,
    pub models_dir: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub has_tokenizer: bool,
    pub active: bool,
}

fn status(state: &AppState) -> AiStatus {
    let engine = state.ai.lock().unwrap_or_else(|e| e.into_inner());
    AiStatus {
        model: engine.model.as_ref().map(|m| m.name.clone()),
        ready: engine.model.is_some(),
        models_dir: state.models_dir.display().to_string(),
    }
}

#[tauri::command]
pub async fn ai_status(state: State<'_, AppState>) -> Result<AiStatus, String> {
    Ok(status(&state))
}

#[tauri::command]
pub async fn ai_list_models(state: State<'_, AppState>) -> Result<Vec<ModelInfo>, String> {
    let active = state
        .ai
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .model
        .as_ref()
        .map(|m| m.path.clone());
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&state.models_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_gguf = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("gguf"))
                .unwrap_or(false);
            if !is_gguf {
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.push(ModelInfo {
                name: path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("modelo")
                    .to_string(),
                has_tokenizer: find_tokenizer(&path).is_some(),
                active: active.as_ref() == Some(&path),
                path: path.display().to_string(),
                size,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCheck {
    pub name: String,
    pub path: String,
    pub ok: bool,
    pub expected: String,
    pub actual: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub name: String,
    pub local_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub url: Option<String>,
}

fn version_parts(s: &str) -> Vec<u64> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse().ok())
        .collect()
}

pub fn version_newer(latest: &str, local: &str) -> bool {
    version_parts(latest) > version_parts(local)
}

pub fn compare_catalog(catalog: &Value, installed: &[(String, String)]) -> Vec<UpdateInfo> {
    let entries = catalog
        .get("models")
        .and_then(Value::as_array)
        .or_else(|| catalog.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for entry in entries {
        let name = entry
            .get("nombre")
            .or_else(|| entry.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let latest = entry.get("version").and_then(Value::as_str).unwrap_or("");
        let url = entry.get("url").and_then(Value::as_str).map(str::to_string);
        let local = installed
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        out.push(UpdateInfo {
            name: name.to_string(),
            local_version: local.clone(),
            latest_version: latest.to_string(),
            update_available: !latest.is_empty() && version_newer(latest, &local),
            url,
        });
    }
    out
}

#[tauri::command]
pub async fn ai_check_updates(
    state: State<'_, AppState>,
    catalog: Option<String>,
) -> Result<Vec<UpdateInfo>, String> {
    let source = match catalog {
        Some(c) if !c.trim().is_empty() => c.trim().to_string(),
        _ => sqlx::query_as::<_, (String,)>(
            "SELECT valor FROM configuracion WHERE clave = 'model_catalog'",
        )
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| e.to_string())?
        .map(|(v,)| v.trim_matches('"').to_string())
        .unwrap_or_default(),
    };
    if source.is_empty() {
        return Err("Indica la URL o ruta del catálogo de modelos".to_string());
    }
    let content = if source.starts_with("http://") || source.starts_with("https://") {
        reqwest::get(&source)
            .await
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())?
    } else {
        std::fs::read_to_string(&source).map_err(|e| e.to_string())?
    };
    let catalog: Value =
        serde_json::from_str(&content).map_err(|e| format!("Catálogo inválido: {e}"))?;
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT nombre_modelo, version FROM modelo_ia")
            .fetch_all(&state.pool)
            .await
            .map_err(|e| e.to_string())?;
    Ok(compare_catalog(&catalog, &rows))
}

#[tauri::command]
pub async fn ai_check_integrity(state: State<'_, AppState>) -> Result<Vec<ModelCheck>, String> {
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT nombre_modelo, ruta_archivo, hash_sha256 FROM modelo_ia WHERE ruta_archivo IS NOT NULL ORDER BY id",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (name, path, expected) in rows {
        let expected = expected.unwrap_or_default();
        if !Path::new(&path).exists() {
            out.push(ModelCheck {
                name,
                path,
                ok: false,
                expected,
                actual: "(archivo no encontrado)".to_string(),
            });
            continue;
        }
        let target = PathBuf::from(&path);
        let actual = tauri::async_runtime::spawn_blocking(move || sha256_file(&target))
            .await
            .map_err(|e| e.to_string())??;
        let ok = !expected.is_empty() && expected == actual;
        out.push(ModelCheck { name, path, ok, expected, actual });
    }
    Ok(out)
}

#[tauri::command]
pub async fn ai_load_model(state: State<'_, AppState>, path: String) -> Result<AiStatus, String> {
    let previous = {
        let engine = state.ai.lock().map_err(|_| "Motor bloqueado".to_string())?;
        engine.model.as_ref().map(|m| m.path.clone())
    };
    let target = PathBuf::from(&path);
    let loaded = tauri::async_runtime::spawn_blocking(move || load_model(&target))
        .await
        .map_err(|e| e.to_string())??;

    let name = loaded.name.clone();
    let new_path = loaded.path.clone();
    let ruta = loaded.path.display().to_string();
    let mut tx = state.pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM modelo_ia WHERE ruta_archivo = ?")
        .bind(&ruta)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO modelo_ia (nombre_modelo, version, ruta_archivo, hash_sha256, tamano_bytes, estado) VALUES (?, '', ?, ?, ?, 'ACTIVO')",
    )
    .bind(&name)
    .bind(&ruta)
    .bind(&loaded.sha256)
    .bind(loaded.size_bytes as i64)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    sqlx::query("UPDATE modelo_ia SET estado = 'ELIMINADO' WHERE ruta_archivo <> ?")
        .bind(&ruta)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO configuracion (clave, valor) VALUES ('model', ?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor, fecha_modificacion = datetime('now')",
    )
    .bind(serde_json::json!(&name).to_string())
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;

    {
        let mut engine = state.ai.lock().map_err(|_| "Motor bloqueado".to_string())?;
        engine.model = Some(loaded);
    }
    if let Some(old) = previous {
        if old != new_path {
            cleanup_previous_model(&state.models_dir, &old);
        }
    }
    Ok(status(&state))
}

#[derive(Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum DownloadEvent {
    Progress { downloaded: u64, total: Option<u64> },
    Done { path: String, sha256: String, size: u64 },
    Error { message: String },
}

#[tauri::command]
pub async fn ai_download_model(
    state: State<'_, AppState>,
    url: String,
    file_name: Option<String>,
    expected_sha256: Option<String>,
    on_event: tauri::ipc::Channel<DownloadEvent>,
) -> Result<ModelInfo, String> {
    let url = url.trim().to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("La URL debe empezar por https:// (o http://)".to_string());
    }
    let name = match file_name {
        Some(n) if !n.trim().is_empty() => sanitize_model_file_name(&n)?,
        _ => {
            let seg = file_name_from_url(&url)
                .ok_or_else(|| "No pude deducir el nombre del archivo desde la URL".to_string())?;
            sanitize_model_file_name(&seg)?
        }
    };
    let target = state.models_dir.join(&name);
    if target.exists() {
        return Err(format!("Ya existe «{name}» en la carpeta de modelos"));
    }
    let part = state.models_dir.join(format!("{name}.part"));
    let _ = tokio::fs::remove_file(&part).await;

    let result = download_file(&url, &part, |downloaded, total| {
        let _ = on_event.send(DownloadEvent::Progress { downloaded, total });
    })
    .await;

    let (sha, size) = match result {
        Ok(v) => v,
        Err(e) => {
            let _ = tokio::fs::remove_file(&part).await;
            let _ = on_event.send(DownloadEvent::Error { message: e.clone() });
            return Err(e);
        }
    };
    if !is_gguf_file(&part) {
        let _ = tokio::fs::remove_file(&part).await;
        let message = "El archivo descargado no es un GGUF válido".to_string();
        let _ = on_event.send(DownloadEvent::Error { message: message.clone() });
        return Err(message);
    }
    if let Some(expected) = expected_sha256 {
        let expected = expected.trim().to_ascii_lowercase();
        if !expected.is_empty() && expected != sha {
            let _ = tokio::fs::remove_file(&part).await;
            let message = format!("El SHA-256 no coincide (esperado {expected}, obtenido {sha})");
            let _ = on_event.send(DownloadEvent::Error { message: message.clone() });
            return Err(message);
        }
    }
    tokio::fs::rename(&part, &target).await.map_err(|e| e.to_string())?;

    let ruta = target.display().to_string();
    sqlx::query("DELETE FROM modelo_ia WHERE ruta_archivo = ?")
        .bind(&ruta)
        .execute(&state.pool)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query("INSERT INTO modelo_ia (nombre_modelo, version, ruta_archivo, hash_sha256, tamano_bytes, estado) VALUES (?, '', ?, ?, ?, 'PENDIENTE_REINICIO')")
        .bind(&name)
        .bind(&ruta)
        .bind(&sha)
        .bind(size as i64)
        .execute(&state.pool)
        .await
        .map_err(|e| e.to_string())?;

    let _ = on_event.send(DownloadEvent::Done { path: ruta.clone(), sha256: sha.clone(), size });
    Ok(ModelInfo {
        name,
        path: ruta,
        size,
        has_tokenizer: find_tokenizer(&target).is_some(),
        active: false,
    })
}

#[tauri::command]
pub async fn ai_autoload(state: State<'_, AppState>) -> Result<AiStatus, String> {
    {
        let engine = state.ai.lock().map_err(|_| "Motor bloqueado".to_string())?;
        if engine.model.is_some() {
            return Ok(status(&state));
        }
    }
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT ruta_archivo FROM modelo_ia WHERE estado = 'ACTIVO' AND ruta_archivo IS NOT NULL ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| e.to_string())?;
    let Some((ruta,)) = row else {
        return Ok(status(&state));
    };
    let target = PathBuf::from(ruta);
    if !target.exists() {
        return Ok(status(&state));
    }
    let loaded = tauri::async_runtime::spawn_blocking(move || load_model(&target))
        .await
        .map_err(|e| e.to_string())??;
    {
        let mut engine = state.ai.lock().map_err(|_| "Motor bloqueado".to_string())?;
        engine.model = Some(loaded);
    }
    Ok(status(&state))
}

#[tauri::command]
pub async fn ai_chat(
    state: State<'_, AppState>,
    message: String,
    history: Option<Vec<ChatTurn>>,
    temperature: Option<f64>,
) -> Result<String, String> {
    let handle: Arc<Mutex<AiEngine>> = state.ai.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let history = history.unwrap_or_default();
        let mut engine = lock_engine(&handle, std::time::Duration::from_secs(10))?;
        let model = engine
            .model
            .as_mut()
            .ok_or_else(|| "No hay modelo cargado".to_string())?;
        generate(model, &history, &message, temperature.unwrap_or(0.7), MAX_NEW_TOKENS, &mut |_| {})
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum ChatEvent {
    Token { text: String },
    Done { text: String },
    Error { message: String },
}

#[tauri::command]
pub async fn ai_chat_stream(
    state: State<'_, AppState>,
    message: String,
    history: Option<Vec<ChatTurn>>,
    temperature: Option<f64>,
    on_event: tauri::ipc::Channel<ChatEvent>,
) -> Result<(), String> {
    let handle: Arc<Mutex<AiEngine>> = state.ai.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let history = history.unwrap_or_default();
        let mut engine = lock_engine(&handle, std::time::Duration::from_secs(10))?;
        let model = engine
            .model
            .as_mut()
            .ok_or_else(|| "No hay modelo cargado".to_string())?;
        let mut emit = |delta: &str| {
            let _ = on_event.send(ChatEvent::Token { text: delta.to_string() });
        };
        match generate(model, &history, &message, temperature.unwrap_or(0.7), MAX_NEW_TOKENS, &mut emit) {
            Ok(text) => {
                let _ = on_event.send(ChatEvent::Done { text });
                Ok(())
            }
            Err(e) => {
                let _ = on_event.send(ChatEvent::Error { message: e.clone() });
                Err(e)
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chatml_renders_history() {
        let history = vec![
            ChatTurn { role: "me".into(), text: "Hola".into() },
            ChatTurn { role: "ai".into(), text: "¿En qué te ayudo?".into() },
        ];
        let prompt = ChatTemplate::ChatMl.render_turns("SYS", &history, "Crea una tarea");
        assert!(prompt.starts_with("<|im_start|>system\nSYS<|im_end|>"));
        assert!(prompt.contains("<|im_start|>user\nHola<|im_end|>"));
        assert!(prompt.contains("<|im_start|>assistant\n¿En qué te ayudo?<|im_end|>"));
        assert!(prompt.ends_with("<|im_start|>user\nCrea una tarea<|im_end|>\n<|im_start|>assistant\n"));
    }

    #[test]
    fn sanitize_model_file_name_rules() {
        assert!(sanitize_model_file_name("../evil.gguf").is_err());
        assert!(sanitize_model_file_name("sub/model.gguf").is_err());
        assert!(sanitize_model_file_name("model.bin").is_err());
        assert_eq!(sanitize_model_file_name("model.gguf").unwrap(), "model.gguf");
        assert_eq!(
            file_name_from_url("https://x/y/model-q4.gguf?download=1").unwrap(),
            "model-q4.gguf"
        );
    }

    #[test]
    fn cleanup_only_removes_files_inside_models_dir() {
        let base = std::env::temp_dir().join(format!("troko-clean-{}", std::process::id()));
        let models = base.join("models");
        std::fs::create_dir_all(&models).unwrap();
        let old = models.join("old.gguf");
        std::fs::write(&old, b"x").unwrap();
        assert!(cleanup_previous_model(&models, &old));
        assert!(!old.exists());
        let outside = base.join("outside.gguf");
        std::fs::write(&outside, b"x").unwrap();
        assert!(!cleanup_previous_model(&models, &outside));
        assert!(outside.exists());
        std::fs::remove_dir_all(&base).ok();
    }

    #[tokio::test]
    #[ignore]
    async fn smoke_download() {
        let url = std::env::var("TROKO_TEST_DOWNLOAD_URL").expect("define TROKO_TEST_DOWNLOAD_URL");
        let dir = std::env::temp_dir().join(format!("troko-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("archivo.part");
        let (sha, size) = download_file(&url, &part, |_, _| {}).await.expect("descarga");
        assert!(size > 0);
        assert_eq!(sha.len(), 64);
        assert!(part.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn catalog_comparison_detects_updates() {
        let catalog = json!({"models":[
            {"nombre":"qwen","version":"2.0","url":"https://x"},
            {"nombre":"llama","version":"1.0"},
            {"nombre":"gemma","version":"1.10"}
        ]});
        let installed = vec![
            ("qwen".to_string(), "1.0".to_string()),
            ("llama".to_string(), "1.0".to_string()),
            ("gemma".to_string(), "1.9".to_string()),
        ];
        let out = compare_catalog(&catalog, &installed);
        assert!(out.iter().find(|u| u.name == "qwen").unwrap().update_available);
        assert!(!out.iter().find(|u| u.name == "llama").unwrap().update_available);
        assert!(out.iter().find(|u| u.name == "gemma").unwrap().update_available);
        assert!(version_newer("1.10", "1.9"));
        assert!(!version_newer("1.0", "1.0"));
    }

    #[test]
    #[ignore]
    fn smoke_generate() {
        let path = std::env::var("TROKO_TEST_MODEL").expect("define TROKO_TEST_MODEL");
        let mut model = load_model(Path::new(&path)).expect("cargar modelo");
        let mut streamed = String::new();
        let started = std::time::Instant::now();
        let mut first: Option<std::time::Duration> = None;
        let out = generate(&mut model, &[], "Saluda en una sola palabra.", 0.3, 16, &mut |d| {
            if first.is_none() {
                first = Some(started.elapsed());
            }
            streamed.push_str(d)
        })
        .expect("generar");
        let elapsed = started.elapsed();
        assert!(!out.trim().is_empty(), "respuesta vacía");
        assert_eq!(streamed, out, "el texto en streaming debe coincidir con el final");
        println!("RESPUESTA: {out} · primer token: {first:?} · total: {elapsed:?}");
    }
}
