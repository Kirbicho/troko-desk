use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Local;
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use crate::db::AppState;

#[derive(Default)]
pub struct Scheduler {
    pub shutting_down: AtomicBool,
    pub habits: Mutex<HabitRuntime>,
    pub focus: Mutex<FocusTimer>,
}

#[derive(Default)]
pub struct HabitRuntime {
    fired: HashMap<String, i64>,
    snooze: HashMap<i64, i64>,
}

type HabitCheckRow = (i64, String, i64, String, i64, Option<String>, Option<String>, String, i64);

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusTimer {
    pub active: bool,
    pub running: bool,
    pub kind: String,
    pub total: u64,
    pub left: u64,
    pub task_id: Option<i64>,
    pub task_label: String,
}

fn hhmm_to_min(s: &str) -> Option<i64> {
    let mut parts = s.split(':');
    let h: i64 = parts.next()?.trim().parse().ok()?;
    let m: i64 = parts.next()?.trim().parse().ok()?;
    Some(h * 60 + m)
}

fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn now_min() -> i64 {
    let now = Local::now();
    let h: i64 = now.format("%H").to_string().parse().unwrap_or(0);
    let m: i64 = now.format("%M").to_string().parse().unwrap_or(0);
    h * 60 + m
}

pub(crate) fn due_slot_key(
    fecha: &str,
    id: i64,
    minute: i64,
    every: i64,
    from: Option<&str>,
    to: Option<&str>,
    time: &str,
) -> Option<String> {
    if every > 0 {
        let start = from.and_then(hhmm_to_min).or_else(|| hhmm_to_min(time)).unwrap_or(0);
        let end = to.and_then(hhmm_to_min).unwrap_or(24 * 60);
        if minute < start || minute > end {
            return None;
        }
        Some(format!("{fecha}:{id}:{}", (minute - start) / every))
    } else {
        if Some(minute) != hhmm_to_min(time) {
            return None;
        }
        Some(format!("{fecha}:{id}:diario"))
    }
}

pub fn start(app: AppHandle, sched: Arc<Scheduler>) {
    let a = app.clone();
    let s = sched.clone();
    tauri::async_runtime::spawn(async move { habit_loop(a, s).await });
    tauri::async_runtime::spawn(async move { focus_loop(app, sched).await });
}

async fn habit_loop(app: AppHandle, sched: Arc<Scheduler>) {
    let mut ticker = tokio::time::interval(Duration::from_secs(2));
    loop {
        ticker.tick().await;
        if sched.shutting_down.load(Ordering::Relaxed) {
            break;
        }
        let pool = app.state::<AppState>().pool.clone();
        if let Err(e) = check_habits(&app, &sched, &pool).await {
            eprintln!("[habitos] {e}");
        }
    }
}

async fn check_habits(app: &AppHandle, sched: &Scheduler, pool: &SqlitePool) -> Result<(), String> {
    let fecha = today();
    let minute = now_min();
    let epoch = Local::now().timestamp();
    let rows: Vec<HabitCheckRow> =
        sqlx::query_as(
            "SELECT h.id, h.nombre, h.meta_diaria, h.unidad, h.intervalo_minutos, h.hora_inicio, h.hora_fin, h.hora_recordatorio, \
             COALESCE((SELECT SUM(r.cantidad_registrada) FROM registro_habito r WHERE r.habito_id = h.id AND r.fecha = ?), 0) \
             FROM habito h WHERE h.activo = 1",
        )
        .bind(&fecha)
        .fetch_all(pool)
        .await
        .map_err(|e| e.to_string())?;

    for (id, nombre, meta, unidad, every, from, to, time, done) in rows {
        if meta > 0 && done >= meta {
            continue;
        }
        if sched
            .habits
            .lock()
            .map(|rt| rt.snooze.get(&id).map(|until| *until > epoch).unwrap_or(false))
            .unwrap_or(false)
        {
            continue;
        }
        let key = match due_slot_key(&fecha, id, minute, every, from.as_deref(), to.as_deref(), &time) {
            Some(key) => key,
            None => continue,
        };

        let should_fire = {
            let mut rt = match sched.habits.lock() {
                Ok(rt) => rt,
                Err(_) => continue,
            };
            let already = rt.fired.insert(key, epoch).is_some();
            rt.fired.retain(|k, _| k.starts_with(&fecha));
            !already
        };
        if !should_fire {
            continue;
        }

        let detalle = if meta > 1 {
            let u = if unidad.is_empty() { "veces" } else { unidad.as_str() };
            format!("{nombre} ({meta} {u})")
        } else {
            nombre.clone()
        };
        let _ = app
            .notification()
            .builder()
            .title("Troko Desk")
            .body(format!("Es hora de: {detalle}"))
            .show();
        let _ = app.emit(
            "habit-due",
            json!({"id": id, "name": nombre, "meta": meta, "unit": unidad, "every": every, "done": done}),
        );
    }
    Ok(())
}

async fn focus_loop(app: AppHandle, sched: Arc<Scheduler>) {
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    loop {
        ticker.tick().await;
        if sched.shutting_down.load(Ordering::Relaxed) {
            break;
        }
        let (snapshot, finished) = {
            let mut f = match sched.focus.lock() {
                Ok(f) => f,
                Err(_) => break,
            };
            if !f.active || !f.running {
                (None, None)
            } else {
                f.left = f.left.saturating_sub(1);
                if f.left == 0 {
                    f.running = false;
                    f.active = false;
                    let kind = f.kind.clone();
                    let label = if f.task_label.is_empty() {
                        if kind == "enfoque" { "Sesión de enfoque".to_string() } else { "Descanso".to_string() }
                    } else {
                        f.task_label.clone()
                    };
                    let session = json!({
                        "day": today(),
                        "kind": kind,
                        "min": ((f.total + 30) / 60) as i64,
                        "label": label,
                        "when": Local::now().format("%H:%M").to_string()
                    });
                    let snap = f.clone();
                    f.left = f.total;
                    (Some(snap), Some(session))
                } else {
                    (Some(f.clone()), None)
                }
            }
        };
        if let Some(snap) = snapshot {
            let _ = app.emit("focus-tick", snap);
        }
        if let Some(session) = finished {
            let pool = app.state::<AppState>().pool.clone();
            let _ = sqlx::query(
                "INSERT INTO sesion_enfoque (duracion_minutos, estado, fecha, tipo, etiqueta, hora) VALUES (?, 'COMPLETADA', ?, ?, ?, ?)",
            )
            .bind(session["min"].as_i64().unwrap_or(0))
            .bind(session["day"].as_str().unwrap_or(""))
            .bind(session["kind"].as_str().unwrap_or("enfoque"))
            .bind(session["label"].as_str().unwrap_or(""))
            .bind(session["when"].as_str().unwrap_or(""))
            .execute(&pool)
            .await;
            let _ = app
                .notification()
                .builder()
                .title("Troko Desk")
                .body("Sesión de enfoque terminada")
                .show();
            let _ = app.emit("focus-done", session);
        }
    }
}

/* ---------------- HÁBITOS ---------------- */

type HabitRow = (i64, String, String, String, i64, String, i64, Option<String>, Option<String>);

pub async fn habit_list(pool: &SqlitePool) -> Result<Vec<Value>, String> {
    let rows: Vec<HabitRow> = sqlx::query_as(
        "SELECT id, nombre, hora_recordatorio, color, meta_diaria, unidad, intervalo_minutos, hora_inicio, hora_fin FROM habito ORDER BY orden, id",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?;
    let regs: Vec<(i64, String, i64)> =
        sqlx::query_as("SELECT habito_id, fecha, cantidad_registrada FROM registro_habito ORDER BY fecha")
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
    let mut days: HashMap<i64, serde_json::Map<String, Value>> = HashMap::new();
    for (habit_id, fecha, cantidad) in regs {
        days.entry(habit_id).or_default().insert(fecha, json!(cantidad));
    }
    Ok(rows
        .into_iter()
        .map(|(id, name, time, color, meta, unit, every, from, to)| {
            let d = days.remove(&id).unwrap_or_default();
            json!({"id": id, "name": name, "time": time, "color": color, "meta": meta, "unit": unit,
                   "every": every, "from": from, "to": to, "days": d})
        })
        .collect())
}

#[tauri::command]
pub async fn habits_list(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    habit_list(&state.pool).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn habit_create(
    state: State<'_, AppState>,
    name: String,
    time: Option<String>,
    color: Option<String>,
    meta: Option<i64>,
    unit: Option<String>,
    every: Option<i64>,
    from: Option<String>,
    to: Option<String>,
) -> Result<Vec<Value>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("El nombre del hábito es obligatorio".to_string());
    }
    sqlx::query(
        "INSERT INTO habito (id, nombre, meta_diaria, unidad, intervalo_minutos, hora_inicio, hora_fin, hora_recordatorio, color, activo, orden) \
         VALUES ((SELECT COALESCE(MAX(id),0)+1 FROM habito), ?, ?, ?, ?, ?, ?, ?, ?, 1, (SELECT COALESCE(MIN(orden),0)-1 FROM habito))",
    )
    .bind(name)
    .bind(meta.unwrap_or(1).max(1))
    .bind(unit.unwrap_or_default())
    .bind(every.unwrap_or(0).max(0))
    .bind(from.filter(|s| !s.is_empty()))
    .bind(to.filter(|s| !s.is_empty()))
    .bind(time.unwrap_or_else(|| "21:00".to_string()))
    .bind(color.unwrap_or_else(|| "lime".to_string()))
    .execute(&state.pool)
    .await
    .map_err(|e| e.to_string())?;
    habit_list(&state.pool).await
}

#[tauri::command]
pub async fn habit_log(
    state: State<'_, AppState>,
    id: i64,
    amount: Option<i64>,
    date: Option<String>,
) -> Result<Vec<Value>, String> {
    let amount = amount.unwrap_or(1);
    let date = date.unwrap_or_else(today);
    sqlx::query(
        "INSERT INTO registro_habito (habito_id, fecha, cantidad_registrada) VALUES (?, ?, MAX(?, 0)) \
         ON CONFLICT(habito_id, fecha) DO UPDATE SET cantidad_registrada = MAX(0, registro_habito.cantidad_registrada + ?), hora_registro = datetime('now')",
    )
    .bind(id)
    .bind(&date)
    .bind(amount)
    .bind(amount)
    .execute(&state.pool)
    .await
    .map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM registro_habito WHERE habito_id = ? AND fecha = ? AND cantidad_registrada <= 0")
        .bind(id)
        .bind(&date)
        .execute(&state.pool)
        .await
        .map_err(|e| e.to_string())?;
    habit_list(&state.pool).await
}

#[tauri::command]
pub async fn habit_delete(state: State<'_, AppState>, id: i64) -> Result<Vec<Value>, String> {
    sqlx::query("DELETE FROM habito WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await
        .map_err(|e| e.to_string())?;
    habit_list(&state.pool).await
}

#[tauri::command]
pub fn habit_snooze(state: State<'_, AppState>, id: i64, minutes: Option<i64>) -> Result<(), String> {
    let mut rt = state.sched.habits.lock().map_err(|_| "Planificador bloqueado".to_string())?;
    rt.snooze.insert(id, Local::now().timestamp() + minutes.unwrap_or(15).max(1) * 60);
    let suffix = format!(":{id}:");
    rt.fired.retain(|k, _| !k.contains(&suffix));
    Ok(())
}

/* ---------------- ENFOQUE ---------------- */

#[tauri::command]
pub fn focus_status(state: State<'_, AppState>) -> FocusTimer {
    state.sched.focus.lock().map(|f| f.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn focus_start(
    state: State<'_, AppState>,
    minutes: u32,
    kind: Option<String>,
    task_id: Option<i64>,
    task_label: Option<String>,
) -> FocusTimer {
    let mut f = state.sched.focus.lock().unwrap_or_else(|e| e.into_inner());
    let minutes = minutes.clamp(1, 240) as u64;
    f.active = true;
    f.running = true;
    f.kind = kind.unwrap_or_else(|| "enfoque".to_string());
    f.total = minutes * 60;
    f.left = f.total;
    f.task_id = task_id;
    f.task_label = task_label.unwrap_or_default();
    f.clone()
}

#[tauri::command]
pub fn focus_pause(state: State<'_, AppState>) -> FocusTimer {
    let mut f = state.sched.focus.lock().unwrap_or_else(|e| e.into_inner());
    if f.active {
        f.running = false;
    }
    f.clone()
}

#[tauri::command]
pub fn focus_resume(state: State<'_, AppState>) -> FocusTimer {
    let mut f = state.sched.focus.lock().unwrap_or_else(|e| e.into_inner());
    if f.active && f.left > 0 {
        f.running = true;
    }
    f.clone()
}

#[tauri::command]
pub fn focus_reset(state: State<'_, AppState>) -> FocusTimer {
    let mut f = state.sched.focus.lock().unwrap_or_else(|e| e.into_inner());
    f.running = false;
    f.active = false;
    f.left = f.total;
    f.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_slots_by_interval_and_window() {
        assert_eq!(
            due_slot_key("2026-12-08", 1, 8 * 60, 90, Some("08:00"), Some("22:00"), "08:00").as_deref(),
            Some("2026-12-08:1:0")
        );
        assert_eq!(
            due_slot_key("2026-12-08", 1, 9 * 60 + 30, 90, Some("08:00"), Some("22:00"), "08:00").as_deref(),
            Some("2026-12-08:1:1")
        );
        assert_eq!(
            due_slot_key("2026-12-08", 1, 7 * 60, 90, Some("08:00"), Some("22:00"), "08:00"),
            None
        );
        assert_eq!(
            due_slot_key("2026-12-08", 1, 23 * 60, 90, Some("08:00"), Some("22:00"), "08:00"),
            None
        );
        assert_eq!(
            due_slot_key("2026-12-08", 1, 21 * 60, 0, None, None, "21:00").as_deref(),
            Some("2026-12-08:1:diario")
        );
        assert_eq!(due_slot_key("2026-12-08", 1, 21 * 60 + 1, 0, None, None, "21:00"), None);
    }
}
