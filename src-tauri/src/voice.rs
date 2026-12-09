use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use tauri::State;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::db::AppState;

static TTS_LOCK: Mutex<()> = Mutex::new(());

pub struct Recorder {
    stop: Arc<AtomicBool>,
    buffer: Arc<Mutex<Vec<f32>>>,
    sample_rate: Arc<Mutex<u32>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[derive(Default)]
pub struct VoiceState {
    pub rec: Mutex<Option<Recorder>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatus {
    pub recording: bool,
    pub model: Option<String>,
    pub models_dir: String,
}

fn find_whisper_model(models_dir: &Path) -> Option<PathBuf> {
    let dir = models_dir.join("whisper");
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("bin")).unwrap_or(false)
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

fn push_mono(buffer: &Arc<Mutex<Vec<f32>>>, frame_values: &[f32]) {
    if let Ok(mut b) = buffer.lock() {
        b.push(frame_values.iter().sum::<f32>() / frame_values.len().max(1) as f32);
    }
}

fn capture(stop: Arc<AtomicBool>, buffer: Arc<Mutex<Vec<f32>>>, sample_rate: Arc<Mutex<u32>>, device_name: Option<String>, ready: mpsc::Sender<Result<(), String>>) {
    let host = cpal::default_host();
    let device = match device_name.as_deref().filter(|n| !n.is_empty()) {
        Some(name) => host
            .input_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.description().map(|desc| desc.name() == name).unwrap_or(false)))
            .or_else(|| host.default_input_device()),
        None => host.default_input_device(),
    };
    let device = match device {
        Some(d) => d,
        None => { let _ = ready.send(Err("No se encontró micrófono".to_string())); return; }
    };
    let supported = match device.default_input_config() {
        Ok(c) => c,
        Err(e) => { let _ = ready.send(Err(format!("Micrófono no disponible: {e}"))); return; }
    };
    let rate: u32 = supported.sample_rate();
    if let Ok(mut r) = sample_rate.lock() { *r = rate; }
    let channels = supported.channels() as usize;
    let stream_config = supported.config();
    let sample_format = supported.sample_format();
    let err_fn = |e| eprintln!("[audio] {e}");

    let build = || -> Result<cpal::Stream, cpal::Error> {
        match sample_format {
            cpal::SampleFormat::F32 => {
                let b = buffer.clone();
                device.build_input_stream(stream_config, move |data: &[f32], _| {
                    for frame in data.chunks(channels) { push_mono(&b, frame); }
                }, err_fn, None)
            }
            cpal::SampleFormat::I16 => {
                let b = buffer.clone();
                device.build_input_stream(stream_config, move |data: &[i16], _| {
                    let f: Vec<f32> = data.iter().map(|v| *v as f32 / 32768.0).collect();
                    for frame in f.chunks(channels) { push_mono(&b, frame); }
                }, err_fn, None)
            }
            cpal::SampleFormat::U16 => {
                let b = buffer.clone();
                device.build_input_stream(stream_config, move |data: &[u16], _| {
                    let f: Vec<f32> = data.iter().map(|v| (*v as f32 - 32768.0) / 32768.0).collect();
                    for frame in f.chunks(channels) { push_mono(&b, frame); }
                }, err_fn, None)
            }
            other => {
                let _ = ready.send(Err(format!("Formato de audio no soportado: {other:?}")));
                Err(cpal::ErrorKind::InvalidInput.into())
            }
        }
    };

    let stream = match build() {
        Ok(s) => s,
        Err(e) => { let _ = ready.send(Err(format!("No se pudo abrir el micrófono: {e}"))); return; }
    };
    if let Err(e) = stream.play() {
        let _ = ready.send(Err(format!("No se pudo iniciar el micrófono: {e}")));
        return;
    }
    let _ = ready.send(Ok(()));
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(stream);
}

pub fn resample_to_16k(input: &[f32], from: u32) -> Vec<f32> {
    if from == 16000 || input.is_empty() {
        return input.to_vec();
    }
    let ratio = 16000.0 / from as f32;
    let out_len = (input.len() as f32 * ratio) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f32 / ratio;
        let idx = pos.floor() as usize;
        let frac = pos - idx as f32;
        let a = input[idx.min(input.len() - 1)];
        let b = input[(idx + 1).min(input.len() - 1)];
        out.push(a + (b - a) * frac);
    }
    out
}

pub fn transcribe(model_path: &Path, language: &str, samples_16k: &[f32]) -> Result<String, String> {
    whisper_rs::install_logging_hooks();
    let ctx = WhisperContext::new_with_params(model_path, WhisperContextParameters::new())
        .map_err(|e| e.to_string())?;
    let mut state = ctx.create_state().map_err(|e| e.to_string())?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some(language));
    params.set_translate(false);
    params.set_no_context(true);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_n_threads(std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(4));
    state.full(params, samples_16k).map_err(|e| e.to_string())?;

    let mut text = String::new();
    for i in 0..state.full_n_segments() {
        if let Some(segment) = state.get_segment(i) {
            if let Ok(part) = segment.to_str() {
                text.push_str(part);
            }
        }
    }
    Ok(text.trim().to_string())
}

#[tauri::command]
pub fn voice_status(state: State<'_, AppState>) -> VoiceStatus {
    let recording = state
        .voice
        .rec
        .lock()
        .map(|r| r.is_some())
        .unwrap_or(false);
    let model = find_whisper_model(&state.models_dir)
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
    VoiceStatus {
        recording,
        model,
        models_dir: state.models_dir.display().to_string(),
    }
}

#[tauri::command]
pub fn voice_inputs() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|it| it.filter_map(|d| d.description().ok().map(|desc| desc.name().to_string())).collect())
        .unwrap_or_default()
}

#[tauri::command]
pub async fn voice_record_start(state: State<'_, AppState>) -> Result<(), String> {
    let device_name: Option<String> =
        sqlx::query_as::<_, (String,)>("SELECT valor FROM configuracion WHERE clave = 'voice_device'")
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| e.to_string())?
            .map(|(v,)| v);
    let mut slot = state.voice.rec.lock().map_err(|_| "Grabadora bloqueada".to_string())?;
    if slot.is_some() {
        return Err("Ya se está grabando".to_string());
    }
    let stop = Arc::new(AtomicBool::new(false));
    let buffer = Arc::new(Mutex::new(Vec::<f32>::new()));
    let sample_rate = Arc::new(Mutex::new(16000u32));
    let (tx, rx) = mpsc::channel::<Result<(), String>>();

    let (stop_t, buffer_t, rate_t) = (stop.clone(), buffer.clone(), sample_rate.clone());
    let thread = std::thread::spawn(move || capture(stop_t, buffer_t, rate_t, device_name, tx));

    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => {
            *slot = Some(Recorder { stop, buffer, sample_rate, thread: Some(thread) });
            Ok(())
        }
        Ok(Err(e)) => Err(e),
        Err(_) => Err("El micrófono no respondió".to_string()),
    }
}

#[tauri::command]
pub async fn voice_record_stop(state: State<'_, AppState>) -> Result<String, String> {
    let recorder = {
        let mut slot = state.voice.rec.lock().map_err(|_| "Grabadora bloqueada".to_string())?;
        slot.take()
    };
    let Some(mut rec) = recorder else {
        return Err("No se está grabando".to_string());
    };
    rec.stop.store(true, Ordering::Relaxed);
    if let Some(thread) = rec.thread.take() {
        let _ = thread.join();
    }
    let samples = rec.buffer.lock().map(|b| b.clone()).unwrap_or_default();
    let rate = rec.sample_rate.lock().map(|r| *r).unwrap_or(16000);
    if samples.len() < (rate as usize / 3) {
        return Err("La grabación fue demasiado corta".to_string());
    }
    let pcm = resample_to_16k(&samples, rate);
    let model = find_whisper_model(&state.models_dir)
        .ok_or_else(|| "No hay modelo de Whisper en models/whisper/*.bin".to_string())?;
    let language: String =
        sqlx::query_as::<_, (String,)>("SELECT valor FROM configuracion WHERE clave = 'voice_language'")
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| e.to_string())?
            .map(|(v,)| v)
            .unwrap_or_else(|| "es".to_string());

    tauri::async_runtime::spawn_blocking(move || transcribe(&model, &language, &pcm))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn voice_speak(text: String) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    std::thread::spawn(move || {
        let _guard = match TTS_LOCK.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        let mut tts = match tts::Tts::default() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("[tts] {e}");
                return;
            }
        };
        if let Err(e) = tts.speak(text, true) {
            eprintln!("[tts] {e}");
            return;
        }
        std::thread::sleep(Duration::from_millis(150));
        let started = Instant::now();
        while tts.is_speaking().unwrap_or(false) && started.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(120));
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_length_and_range() {
        let input: Vec<f32> = (0..22050).map(|i| (i as f32 / 22050.0).sin()).collect();
        let out = resample_to_16k(&input, 22050);
        assert!((out.len() as i64 - 16000).abs() <= 1);
        assert!(out.iter().all(|v| v.abs() <= 1.01));
        assert_eq!(resample_to_16k(&input, 16000).len(), input.len());
    }

    #[test]
    #[ignore]
    fn smoke_transcribe() {
        let model = std::env::var("TROKO_TEST_WHISPER").expect("define TROKO_TEST_WHISPER");
        let wav = std::env::var("TROKO_TEST_WAV").expect("define TROKO_TEST_WAV");
        let mut reader = hound::WavReader::open(&wav).expect("abrir wav");
        let spec = reader.spec();
        let samples: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Int => reader
                .samples::<i16>()
                .map(|s| s.unwrap() as f32 / 32768.0)
                .collect(),
            hound::SampleFormat::Float => reader.samples::<f32>().map(|s| s.unwrap()).collect(),
        };
        let mono: Vec<f32> = if spec.channels > 1 {
            samples.chunks(spec.channels as usize).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect()
        } else {
            samples
        };
        let pcm = resample_to_16k(&mono, spec.sample_rate);
        let text = transcribe(Path::new(&model), "es", &pcm).expect("transcribir");
        println!("TRANSCRIPCIÓN: {text}");
        assert!(!text.trim().is_empty());
    }
}
