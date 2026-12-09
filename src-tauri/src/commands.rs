use std::sync::atomic::Ordering;

use serde_json::Value;
use tauri::{AppHandle, State};

use crate::db::AppState;

#[tauri::command]
pub async fn state_load(state: State<'_, AppState>) -> Result<Option<Value>, String> {
    crate::store::load(&state.pool).await
}

#[tauri::command]
pub async fn state_seed(state: State<'_, AppState>, payload: Value) -> Result<(), String> {
    crate::store::seed(&state.pool, &payload).await
}

#[tauri::command]
pub async fn ui_state_save(state: State<'_, AppState>, payload: Value) -> Result<(), String> {
    crate::store::save_ui(&state.pool, &payload).await
}

#[tauri::command]
pub async fn app_shutdown(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.sched.shutting_down.store(true, Ordering::Relaxed);
    let focus_payload = match state.sched.focus.try_lock() {
        Ok(mut f) => {
            let payload = serde_json::json!({
                "active": f.active, "running": f.running, "kind": f.kind, "total": f.total, "left": f.left
            });
            f.running = false;
            Some(payload)
        }
        Err(_) => None,
    };
    if let Some(payload) = focus_payload {
        let _ = tokio::time::timeout(std::time::Duration::from_millis(500), async {
            sqlx::query(
                "INSERT INTO configuracion (clave, valor) VALUES ('focus_timer', ?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor, fecha_modificacion = datetime('now')",
            )
            .bind(payload.to_string())
            .execute(&state.pool)
            .await
        })
        .await;
    }
    if let Ok(mut engine) = state.ai.try_lock() {
        engine.model = None;
    }
    let pool = state.pool.clone();
    let _ = tokio::time::timeout(
        std::time::Duration::from_millis(800),
        async move { pool.close().await },
    )
    .await;
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(1));
        std::process::exit(0);
    });
    app.exit(0);
    Ok(())
}
