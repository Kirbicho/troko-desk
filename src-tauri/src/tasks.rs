use serde_json::{json, Value};
use sqlx::SqlitePool;
use tauri::State;

use crate::db::AppState;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<Value>, String> {
    let rows: Vec<(i64, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, titulo, descripcion, prioridad, etiqueta, estado FROM tarea ORDER BY orden, id",
    )
    .fetch_all(pool)
    .await
    .map_err(err)?;
    Ok(rows
        .into_iter()
        .map(|(id, title, desc, prio, tag, state)| {
            json!({"id": id, "title": title, "desc": desc, "prio": prio, "tag": tag, "state": state})
        })
        .collect())
}

pub async fn create(
    pool: &SqlitePool,
    title: &str,
    desc: &str,
    prio: &str,
    tag: &str,
) -> Result<Vec<Value>, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("El título es obligatorio".to_string());
    }
    let prio = match prio {
        "alta" | "media" | "baja" => prio,
        _ => "media",
    };
    sqlx::query(
        "INSERT INTO tarea (id, titulo, descripcion, prioridad, etiqueta, estado, orden) \
         VALUES ((SELECT COALESCE(MAX(id),0)+1 FROM tarea), ?, ?, ?, ?, 'pendiente', \
                 (SELECT COALESCE(MIN(orden),0)-1 FROM tarea))",
    )
    .bind(title)
    .bind(desc)
    .bind(prio)
    .bind(tag)
    .execute(pool)
    .await
    .map_err(err)?;
    list(pool).await
}

pub async fn set_state(pool: &SqlitePool, id: i64, state: &str) -> Result<Vec<Value>, String> {
    if !["pendiente", "en progreso", "completada"].contains(&state) {
        return Err("Estado no válido".to_string());
    }
    let completed = (state == "completada") as i64;
    sqlx::query("UPDATE tarea SET estado = ?, completada = ? WHERE id = ?")
        .bind(state)
        .bind(completed)
        .bind(id)
        .execute(pool)
        .await
        .map_err(err)?;
    list(pool).await
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<Vec<Value>, String> {
    sqlx::query("DELETE FROM tarea WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(err)?;
    list(pool).await
}

pub async fn clear_completed(pool: &SqlitePool) -> Result<Vec<Value>, String> {
    sqlx::query("DELETE FROM tarea WHERE estado = 'completada'")
        .execute(pool)
        .await
        .map_err(err)?;
    list(pool).await
}

#[tauri::command]
pub async fn task_list(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    list(&state.pool).await
}

#[tauri::command]
pub async fn task_create(
    state: State<'_, AppState>,
    title: String,
    desc: Option<String>,
    prio: Option<String>,
    tag: Option<String>,
) -> Result<Vec<Value>, String> {
    create(
        &state.pool,
        &title,
        &desc.unwrap_or_default(),
        &prio.unwrap_or_else(|| "media".to_string()),
        &tag.unwrap_or_default(),
    )
    .await
}

#[tauri::command]
pub async fn task_set_state(
    app: State<'_, AppState>,
    id: i64,
    state: String,
) -> Result<Vec<Value>, String> {
    set_state(&app.pool, id, &state).await
}

#[tauri::command]
pub async fn task_delete(state: State<'_, AppState>, id: i64) -> Result<Vec<Value>, String> {
    delete(&state.pool, id).await
}

#[tauri::command]
pub async fn task_clear_completed(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    clear_completed(&state.pool).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::str::FromStr;

    async fn memory_pool() -> SqlitePool {
        let options = SqliteConnectOptions::from_str("sqlite::memory:").unwrap();
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    #[tokio::test]
    async fn crud_flow() {
        let pool = memory_pool().await;
        let after_create = create(&pool, "Estudiar", "Capítulo 3", "alta", "Escuela")
            .await
            .unwrap();
        assert_eq!(after_create.len(), 1);
        assert_eq!(after_create[0]["title"], "Estudiar");
        assert_eq!(after_create[0]["prio"], "alta");
        let id = after_create[0]["id"].as_i64().unwrap();

        let after_state = set_state(&pool, id, "completada").await.unwrap();
        assert_eq!(after_state[0]["state"], "completada");
        let done: (i64,) = sqlx::query_as("SELECT completada FROM tarea WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(done.0, 1);

        let after_clear = clear_completed(&pool).await.unwrap();
        assert!(after_clear.is_empty());

        create(&pool, "Comprar pan", "", "media", "").await.unwrap();
        let second = create(&pool, "Llamar", "", "baja", "").await.unwrap();
        assert_eq!(second.len(), 2);
        let id2 = second[0]["id"].as_i64().unwrap();
        let after_delete = delete(&pool, id2).await.unwrap();
        assert_eq!(after_delete.len(), 1);
        assert_eq!(after_delete[0]["title"], "Comprar pan");

        assert!(create(&pool, "   ", "", "media", "").await.is_err());
        assert!(set_state(&pool, id, "inventado").await.is_err());
    }
}
