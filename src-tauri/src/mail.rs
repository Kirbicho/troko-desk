use serde::Serialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tauri::State;

use crate::db::AppState;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Serialize)]
pub struct MailState {
    pub accounts: Vec<Value>,
    pub mails: Vec<Value>,
}

type MailRow = (i64, i64, String, String, String, String, String, String, String, i64, i64);
type AccountRow = (i64, String, String, String, i64, String, i64, String);

pub async fn load(pool: &SqlitePool) -> Result<MailState, String> {
    let accounts: Vec<AccountRow> = sqlx::query_as(
        "SELECT id, nombre, correo, imap_host, imap_port, smtp_host, smtp_port, usuario FROM correo_cuenta ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .map_err(err)?;
    let mails: Vec<MailRow> = sqlx::query_as(
        "SELECT id, cuenta_id, carpeta, remitente, correo, color, asunto, cuerpo, fecha, leido, favorito FROM correo ORDER BY orden, id",
    )
    .fetch_all(pool)
    .await
    .map_err(err)?;
    Ok(MailState {
        accounts: accounts
            .into_iter()
            .map(|(id, name, email, imap_host, imap_port, smtp_host, smtp_port, usuario)| {
                json!({
                    "id": id, "name": name, "email": email, "imapHost": imap_host, "imapPort": imap_port,
                    "smtpHost": smtp_host, "smtpPort": smtp_port, "usuario": usuario
                })
            })
            .collect(),
        mails: mails
            .into_iter()
            .map(|(id, account, folder, from, email, color, subj, body, when, read, star)| {
                json!({
                    "id": id, "account": account, "folder": folder, "from": from, "email": email,
                    "color": color, "subj": subj, "body": body, "when": when,
                    "read": read != 0, "star": star != 0
                })
            })
            .collect(),
    })
}

pub async fn update(
    pool: &SqlitePool,
    id: i64,
    read: Option<bool>,
    star: Option<bool>,
    folder: Option<String>,
) -> Result<MailState, String> {
    if let Some(v) = read {
        sqlx::query("UPDATE correo SET leido = ? WHERE id = ?")
            .bind(v as i64)
            .bind(id)
            .execute(pool)
            .await
            .map_err(err)?;
    }
    if let Some(v) = star {
        sqlx::query("UPDATE correo SET favorito = ? WHERE id = ?")
            .bind(v as i64)
            .bind(id)
            .execute(pool)
            .await
            .map_err(err)?;
    }
    if let Some(v) = folder {
        sqlx::query("UPDATE correo SET carpeta = ? WHERE id = ?")
            .bind(v)
            .bind(id)
            .execute(pool)
            .await
            .map_err(err)?;
    }
    load(pool).await
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<MailState, String> {
    sqlx::query("DELETE FROM correo WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(err)?;
    load(pool).await
}

pub async fn mark_all_read(pool: &SqlitePool) -> Result<MailState, String> {
    sqlx::query("UPDATE correo SET leido = 1")
        .execute(pool)
        .await
        .map_err(err)?;
    load(pool).await
}

#[allow(clippy::too_many_arguments)]
pub async fn save_mail(
    pool: &SqlitePool,
    account_id: i64,
    folder: &str,
    from: &str,
    email: &str,
    subj: &str,
    body: &str,
    when: &str,
) -> Result<MailState, String> {
    let id: (i64,) = sqlx::query_as("SELECT COALESCE(MAX(id),0)+1 FROM correo")
        .fetch_one(pool)
        .await
        .map_err(err)?;
    let orden: (i64,) = sqlx::query_as("SELECT COALESCE(MIN(orden),0)-1 FROM correo")
        .fetch_one(pool)
        .await
        .map_err(err)?;
    sqlx::query(
        "INSERT INTO correo (id, cuenta_id, carpeta, remitente, correo, color, asunto, cuerpo, fecha, leido, favorito, orden) VALUES (?, ?, ?, ?, ?, '', ?, ?, ?, 1, 0, ?)",
    )
    .bind(id.0)
    .bind(account_id)
    .bind(folder)
    .bind(from)
    .bind(email)
    .bind(subj)
    .bind(body)
    .bind(when)
    .bind(orden.0)
    .execute(pool)
    .await
    .map_err(err)?;
    load(pool).await
}

#[allow(clippy::too_many_arguments)]
pub async fn save_account(
    pool: &SqlitePool,
    id: Option<i64>,
    name: &str,
    email: &str,
    imap_host: &str,
    imap_port: i64,
    smtp_host: &str,
    smtp_port: i64,
    usuario: &str,
) -> Result<MailState, String> {
    match id {
        Some(id) => {
            sqlx::query("UPDATE correo_cuenta SET nombre = ?, correo = ?, imap_host = ?, imap_port = ?, smtp_host = ?, smtp_port = ?, usuario = ? WHERE id = ?")
                .bind(name).bind(email).bind(imap_host).bind(imap_port)
                .bind(smtp_host).bind(smtp_port).bind(usuario).bind(id)
                .execute(pool)
                .await
                .map_err(err)?;
        }
        None => {
            let id: (i64,) = sqlx::query_as("SELECT COALESCE(MAX(id),0)+1 FROM correo_cuenta")
                .fetch_one(pool)
                .await
                .map_err(err)?;
            sqlx::query("INSERT INTO correo_cuenta (id, nombre, correo, imap_host, imap_port, smtp_host, smtp_port, usuario) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(id.0).bind(name).bind(email).bind(imap_host).bind(imap_port)
                .bind(smtp_host).bind(smtp_port).bind(usuario)
                .execute(pool)
                .await
                .map_err(err)?;
        }
    }
    load(pool).await
}

#[tauri::command]
pub async fn mail_state(state: State<'_, AppState>) -> Result<MailState, String> {
    load(&state.pool).await
}

#[tauri::command]
pub async fn mail_update(
    state: State<'_, AppState>,
    id: i64,
    read: Option<bool>,
    star: Option<bool>,
    folder: Option<String>,
) -> Result<MailState, String> {
    update(&state.pool, id, read, star, folder).await
}

#[tauri::command]
pub async fn mail_delete(state: State<'_, AppState>, id: i64) -> Result<MailState, String> {
    delete(&state.pool, id).await
}

#[tauri::command]
pub async fn mail_mark_all_read(state: State<'_, AppState>) -> Result<MailState, String> {
    mark_all_read(&state.pool).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn mail_save(
    state: State<'_, AppState>,
    account_id: i64,
    folder: String,
    from: String,
    email: String,
    subj: String,
    body: String,
    when: String,
) -> Result<MailState, String> {
    save_mail(&state.pool, account_id, &folder, &from, &email, &subj, &body, &when).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn account_save(
    state: State<'_, AppState>,
    id: Option<i64>,
    name: String,
    email: String,
    imap_host: String,
    imap_port: i64,
    smtp_host: String,
    smtp_port: i64,
    usuario: String,
) -> Result<MailState, String> {
    save_account(&state.pool, id, &name, &email, &imap_host, imap_port, &smtp_host, smtp_port, &usuario).await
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
    async fn mail_flow() {
        let pool = memory_pool().await;
        let state = save_account(&pool, None, "Angel", "a@ejemplo.com", "", 993, "", 587, "").await.unwrap();
        let account = state.accounts[0]["id"].as_i64().unwrap();
        let saved = save_mail(&pool, account, "enviados", "Angel", "para: b@ejemplo.com", "Hola", "Cuerpo", "10:00")
            .await
            .unwrap();
        assert_eq!(saved.mails.len(), 1);
        let id = saved.mails[0]["id"].as_i64().unwrap();
        let read = update(&pool, id, Some(true), Some(true), None).await.unwrap();
        assert_eq!(read.mails[0]["read"].as_bool(), Some(true));
        assert_eq!(read.mails[0]["star"].as_bool(), Some(true));
        let deleted = delete(&pool, id).await.unwrap();
        assert!(deleted.mails.is_empty());
    }
}
