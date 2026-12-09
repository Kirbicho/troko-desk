use aes_gcm::aead::{Generate, Key};
use aes_gcm::Aes256Gcm;
use base64::{engine::general_purpose::STANDARD, Engine};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::db::AppState;

const PIN_SECRET: &str = "pin-hash";

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[tauri::command]
pub async fn config_get(state: State<'_, AppState>, key: String) -> Result<Option<String>, String> {
    let row: Option<(String,)> = sqlx::query_as("SELECT valor FROM configuracion WHERE clave = ?")
        .bind(&key)
        .fetch_optional(&state.pool)
        .await
        .map_err(err)?;
    Ok(row.map(|(v,)| v))
}

#[tauri::command]
pub async fn config_set(
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO configuracion (clave, valor) VALUES (?, ?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor, fecha_modificacion = datetime('now')",
    )
    .bind(&key)
    .bind(&value)
    .execute(&state.pool)
    .await
    .map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn autostart_get(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(err)
}

#[tauri::command]
pub fn autostart_set(app: AppHandle, enabled: bool) -> Result<bool, String> {
    if enabled {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    }
    .map_err(err)?;
    app.autolaunch().is_enabled().map_err(err)
}

#[tauri::command]
pub fn open_path(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer").arg(&path).spawn().map_err(err)?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(&path).spawn().map_err(err)?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(&path).spawn().map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
pub fn open_task_manager() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("taskmgr").spawn().map_err(err)?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Solo disponible en Windows".to_string())
    }
}

fn hash_pin(salt: &[u8], pin: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(pin.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn pin_entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new("troko-desk", PIN_SECRET).map_err(err)
}

pub async fn pin_set_impl(pin: &str) -> Result<bool, String> {
    let entry = pin_entry()?;
    if pin.trim().is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(e.to_string()),
        }
        return Ok(false);
    }
    let salt = Key::<Aes256Gcm>::generate();
    let payload = serde_json::json!({
        "salt": STANDARD.encode(salt.as_slice()),
        "hash": hash_pin(salt.as_slice(), pin)
    });
    entry.set_password(&payload.to_string()).map_err(err)?;
    Ok(true)
}

#[tauri::command]
pub async fn pin_set(pin: String) -> Result<bool, String> {
    pin_set_impl(&pin).await
}

#[tauri::command]
pub async fn pin_status() -> Result<bool, String> {
    match pin_entry()?.get_password() {
        Ok(v) => Ok(!v.trim().is_empty()),
        Err(keyring::Error::NoEntry) => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn pin_check(pin: String) -> Result<bool, String> {
    let stored = match pin_entry()?.get_password() {
        Ok(v) => v,
        Err(keyring::Error::NoEntry) => return Ok(true),
        Err(e) => return Err(e.to_string()),
    };
    let parsed: serde_json::Value = serde_json::from_str(&stored).map_err(err)?;
    let salt = STANDARD
        .decode(parsed["salt"].as_str().unwrap_or(""))
        .map_err(err)?;
    let expected = parsed["hash"].as_str().unwrap_or("");
    Ok(hash_pin(&salt, &pin) == expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_hash_is_salted_and_stable() {
        let salt = [1u8; 16];
        let a = hash_pin(&salt, "1234");
        assert_eq!(a, hash_pin(&salt, "1234"));
        assert_ne!(a, hash_pin(&salt, "4321"));
        assert_ne!(a, hash_pin(&[2u8; 16], "1234"));
        assert_eq!(a.len(), 64);
    }
}
