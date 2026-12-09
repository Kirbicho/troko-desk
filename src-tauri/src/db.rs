use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::SqlitePool;
use tauri::Manager;

use crate::ai::AiEngine;
use crate::pc::PcState;
use crate::scheduler::Scheduler;
use crate::voice::VoiceState;

pub struct AppState {
    pub pool: SqlitePool,
    pub models_dir: PathBuf,
    pub ai: Arc<Mutex<AiEngine>>,
    pub sched: Arc<Scheduler>,
    pub pc: PcState,
    pub voice: VoiceState,
    pub dock: Mutex<crate::island::DockState>,
}

pub async fn init(app: &tauri::AppHandle) -> Result<(SqlitePool, PathBuf), String> {
    let dir: PathBuf = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let models_dir = dir.join("models");
    std::fs::create_dir_all(&models_dir).map_err(|e| e.to_string())?;
    let path = dir.join("troko.db");

    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal);

    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .map_err(|e| e.to_string())?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|e| e.to_string())?;

    import_bundled_models(app, &models_dir, &pool).await?;

    Ok((pool, models_dir))
}

fn copy_missing(src: &std::path::Path, dst: &std::path::Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    let mut copied = Vec::new();
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copied.extend(copy_missing(&from, &to)?);
        } else if !to.exists() {
            std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
            copied.push(to);
        }
    }
    Ok(copied)
}

async fn import_bundled_models(
    app: &tauri::AppHandle,
    models_dir: &std::path::Path,
    pool: &SqlitePool,
) -> Result<(), String> {
    let resource = match app.path().resource_dir() {
        Ok(r) => r,
        Err(_) => return Ok(()),
    };
    let bundled = resource.join("models");
    if !bundled.exists() {
        return Ok(());
    }
    let copied = copy_missing(&bundled, models_dir)?;
    let active: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM modelo_ia WHERE estado = 'ACTIVO' LIMIT 1")
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
    if active.is_some() {
        return Ok(());
    }
    let Some(path) = copied.iter().find(|p| {
        p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("gguf")).unwrap_or(false)
    }) else {
        return Ok(());
    };
    let path = path.clone();
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("modelo").to_string();
    let hash_target = path.clone();
    let hash = tauri::async_runtime::spawn_blocking(move || crate::ai::sha256_file(&hash_target))
        .await
        .map_err(|e| e.to_string())??;
    let ruta = path.display().to_string();
    sqlx::query(
        "INSERT INTO modelo_ia (nombre_modelo, version, ruta_archivo, hash_sha256, tamano_bytes, estado) VALUES (?, '', ?, ?, ?, 'ACTIVO')",
    )
    .bind(&name)
    .bind(&ruta)
    .bind(&hash)
    .bind(size as i64)
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO configuracion (clave, valor) VALUES ('model', ?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor, fecha_modificacion = datetime('now')",
    )
    .bind(serde_json::json!(&name).to_string())
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_missing_is_idempotent() {
        let base = std::env::temp_dir().join(format!("troko-copy-{}", std::process::id()));
        let src = base.join("src");
        let dst = base.join("dst");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("a.txt"), b"uno").unwrap();
        std::fs::write(src.join("sub").join("b.txt"), b"dos").unwrap();

        let first = copy_missing(&src, &dst).unwrap();
        assert_eq!(first.len(), 2);
        assert_eq!(std::fs::read_to_string(dst.join("sub").join("b.txt")).unwrap(), "dos");

        std::fs::write(dst.join("a.txt"), b"modificado").unwrap();
        let second = copy_missing(&src, &dst).unwrap();
        assert!(second.is_empty());
        assert_eq!(std::fs::read_to_string(dst.join("a.txt")).unwrap(), "modificado");

        std::fs::remove_dir_all(&base).ok();
    }
}
