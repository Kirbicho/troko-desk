use serde::Serialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tauri::State;

use crate::db::AppState;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Serialize)]
pub struct ChatState {
    pub active: i64,
    pub conversations: Vec<Value>,
    pub messages: Vec<Value>,
}

async fn conversations(pool: &SqlitePool) -> Result<Vec<Value>, String> {
    let rows: Vec<(i64, String, i64, String, i64)> = sqlx::query_as(
        "SELECT c.id, c.titulo, c.archivada, c.fecha_actualizacion, \
         (SELECT COUNT(*) FROM mensaje_chat m WHERE m.conversacion_id = c.id) \
         FROM conversacion c ORDER BY c.archivada, c.id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(err)?;
    Ok(rows
        .into_iter()
        .map(|(id, titulo, archivada, fecha, mensajes)| {
            json!({"id": id, "titulo": titulo, "archivada": archivada != 0, "fecha": fecha, "mensajes": mensajes})
        })
        .collect())
}

async fn set_active(pool: &SqlitePool, id: i64) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO configuracion (clave, valor) VALUES ('active_conversation', ?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor, fecha_modificacion = datetime('now')",
    )
    .bind(serde_json::json!(id).to_string())
    .execute(pool)
    .await
    .map_err(err)?;
    Ok(())
}

pub async fn active_conversation(pool: &SqlitePool) -> Result<i64, String> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT valor FROM configuracion WHERE clave = 'active_conversation'")
            .fetch_optional(pool)
            .await
            .map_err(err)?;
    if let Some((raw,)) = row {
        if let Ok(id) = serde_json::from_str::<i64>(&raw) {
            let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM conversacion WHERE id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await
                .map_err(err)?;
            if exists.is_some() {
                return Ok(id);
            }
        }
    }
    let first: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM conversacion ORDER BY archivada, id LIMIT 1")
            .fetch_optional(pool)
            .await
            .map_err(err)?;
    let id = match first {
        Some((id,)) => id,
        None => {
            let id: (i64,) = sqlx::query_as("SELECT COALESCE(MAX(id),0)+1 FROM conversacion")
                .fetch_one(pool)
                .await
                .map_err(err)?;
            sqlx::query("INSERT INTO conversacion (id, titulo) VALUES (?, 'Principal')")
                .bind(id.0)
                .execute(pool)
                .await
                .map_err(err)?;
            id.0
        }
    };
    set_active(pool, id).await?;
    Ok(id)
}

async fn messages(pool: &SqlitePool, id: i64) -> Result<Vec<Value>, String> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT rol, contenido FROM mensaje_chat WHERE conversacion_id = ? ORDER BY id",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(err)?;
    Ok(rows
        .into_iter()
        .map(|(rol, text)| {
            let role = if rol == "USUARIO" { "me" } else { "ai" };
            json!({"role": role, "text": text})
        })
        .collect())
}

pub async fn chat_state(pool: &SqlitePool) -> Result<ChatState, String> {
    let active = active_conversation(pool).await?;
    Ok(ChatState {
        active,
        conversations: conversations(pool).await?,
        messages: messages(pool, active).await?,
    })
}

pub async fn create_conversation(pool: &SqlitePool) -> Result<ChatState, String> {
    let id: (i64,) = sqlx::query_as("SELECT COALESCE(MAX(id),0)+1 FROM conversacion")
        .fetch_one(pool)
        .await
        .map_err(err)?;
    sqlx::query("INSERT INTO conversacion (id, titulo) VALUES (?, 'Nueva conversación')")
        .bind(id.0)
        .execute(pool)
        .await
        .map_err(err)?;
    set_active(pool, id.0).await?;
    chat_state(pool).await
}

pub async fn select_conversation(pool: &SqlitePool, id: i64) -> Result<ChatState, String> {
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM conversacion WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(err)?;
    if exists.is_none() {
        return Err("Conversación no encontrada".to_string());
    }
    set_active(pool, id).await?;
    chat_state(pool).await
}

pub async fn archive_conversation(
    pool: &SqlitePool,
    id: i64,
    archived: bool,
) -> Result<ChatState, String> {
    sqlx::query("UPDATE conversacion SET archivada = ? WHERE id = ?")
        .bind(archived as i64)
        .bind(id)
        .execute(pool)
        .await
        .map_err(err)?;
    let active = active_conversation(pool).await?;
    if id == active && archived {
        let next: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM conversacion WHERE archivada = 0 ORDER BY id LIMIT 1",
        )
        .fetch_optional(pool)
        .await
        .map_err(err)?;
        match next {
            Some((next_id,)) => set_active(pool, next_id).await?,
            None => return create_conversation(pool).await,
        }
    }
    chat_state(pool).await
}

pub async fn append(
    pool: &SqlitePool,
    role: &str,
    text: &str,
    tipo: Option<&str>,
    metadatos: Option<&str>,
) -> Result<Vec<Value>, String> {
    let active = active_conversation(pool).await?;
    let rol = match role {
        "me" => "USUARIO",
        "ai" => "TROKO",
        _ => "SISTEMA",
    };
    let tipo = match tipo {
        Some(t) if ["HABITO", "MODELO", "TAREA"].contains(&t) => t,
        _ => "TEXTO",
    };
    let count: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM mensaje_chat WHERE conversacion_id = ?")
            .bind(active)
            .fetch_one(pool)
            .await
            .map_err(err)?;
    if rol == "USUARIO" && count.0 == 0 {
        let title: String = text.chars().take(40).collect();
        sqlx::query("UPDATE conversacion SET titulo = ? WHERE id = ?")
            .bind(title.trim())
            .bind(active)
            .execute(pool)
            .await
            .map_err(err)?;
    }
    sqlx::query("INSERT INTO mensaje_chat (conversacion_id, rol, contenido, tipo_tarjeta, metadatos_json) VALUES (?, ?, ?, ?, ?)")
        .bind(active)
        .bind(rol)
        .bind(text)
        .bind(tipo)
        .bind(metadatos)
        .execute(pool)
        .await
        .map_err(err)?;
    sqlx::query("UPDATE conversacion SET fecha_actualizacion = datetime('now') WHERE id = ?")
        .bind(active)
        .execute(pool)
        .await
        .map_err(err)?;
    messages(pool, active).await
}

pub async fn clear(pool: &SqlitePool) -> Result<(), String> {
    let active = active_conversation(pool).await?;
    sqlx::query("DELETE FROM mensaje_chat WHERE conversacion_id = ?")
        .bind(active)
        .execute(pool)
        .await
        .map_err(err)?;
    Ok(())
}

#[tauri::command]
pub async fn conversations_state(state: State<'_, AppState>) -> Result<ChatState, String> {
    chat_state(&state.pool).await
}

#[tauri::command]
pub async fn conversation_create(state: State<'_, AppState>) -> Result<ChatState, String> {
    create_conversation(&state.pool).await
}

#[tauri::command]
pub async fn conversation_select(
    state: State<'_, AppState>,
    id: i64,
) -> Result<ChatState, String> {
    select_conversation(&state.pool, id).await
}

#[tauri::command]
pub async fn conversation_archive(
    state: State<'_, AppState>,
    id: i64,
    archived: bool,
) -> Result<ChatState, String> {
    archive_conversation(&state.pool, id, archived).await
}

#[tauri::command]
pub async fn chat_list(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    let active = active_conversation(&state.pool).await?;
    messages(&state.pool, active).await
}

#[tauri::command]
pub async fn chat_append(
    state: State<'_, AppState>,
    role: String,
    text: String,
    tipo: Option<String>,
    metadatos: Option<String>,
) -> Result<Vec<Value>, String> {
    append(&state.pool, &role, &text, tipo.as_deref(), metadatos.as_deref()).await
}

#[tauri::command]
pub async fn chat_clear(state: State<'_, AppState>) -> Result<(), String> {
    clear(&state.pool).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::str::FromStr;

    async fn memory_pool() -> SqlitePool {
        let options = SqliteConnectOptions::from_str("sqlite::memory:").unwrap();
        let pool = SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    #[tokio::test]
    async fn multiple_conversations_are_isolated() {
        let pool = memory_pool().await;
        let first = chat_state(&pool).await.unwrap();
        assert_eq!(first.conversations.len(), 1);

        append(&pool, "me", "Hola, primera conversación", None, None).await.unwrap();
        let created = create_conversation(&pool).await.unwrap();
        assert_eq!(created.conversations.len(), 2);
        assert_ne!(created.active, first.active);
        assert!(created.messages.is_empty());

        append(&pool, "me", "Mensaje de la segunda", None, None).await.unwrap();
        let back = select_conversation(&pool, first.active).await.unwrap();
        assert_eq!(back.messages.len(), 1);
        assert_eq!(back.messages[0]["text"], "Hola, primera conversación");

        append(&pool, "ai", "Tarjeta", Some("TAREA"), Some("{\"detalle\":\"x\"}")).await.unwrap();
        let card: (String, Option<String>) = sqlx::query_as(
            "SELECT tipo_tarjeta, metadatos_json FROM mensaje_chat ORDER BY id DESC LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(card.0, "TAREA");
        assert_eq!(card.1.as_deref(), Some("{\"detalle\":\"x\"}"));

        append(&pool, "ai", "Otro", Some("INVALIDO"), None).await.unwrap();
        let plain: (String,) =
            sqlx::query_as("SELECT tipo_tarjeta FROM mensaje_chat ORDER BY id DESC LIMIT 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(plain.0, "TEXTO");

        let archived = archive_conversation(&pool, first.active, true).await.unwrap();
        let archived_entry = archived.conversations.iter().find(|c| c["id"].as_i64() == Some(first.active)).unwrap();
        assert_eq!(archived_entry["archivada"].as_bool(), Some(true));
        assert_ne!(archived.active, first.active);
    }
}
