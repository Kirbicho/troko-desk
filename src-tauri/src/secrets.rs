use aes_gcm::aead::{Aead, Generate, Key, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{engine::general_purpose::STANDARD, Engine};
use sqlx::SqlitePool;
use tauri::State;

use crate::db::AppState;

const SERVICE: &str = "troko-desk";
const MASTER_KEY_LABEL: &str = "master-key";

fn entry(key: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, key).map_err(|e| e.to_string())
}

fn master_key() -> Result<[u8; 32], String> {
    let e = entry(MASTER_KEY_LABEL)?;
    let stored = match e.get_password() {
        Ok(v) => v,
        Err(keyring::Error::NoEntry) => String::new(),
        Err(err) => return Err(err.to_string()),
    };
    if stored.trim().is_empty() {
        let key = Key::<Aes256Gcm>::generate();
        e.set_password(&STANDARD.encode(key)).map_err(|err| err.to_string())?;
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&key);
        Ok(bytes)
    } else {
        let decoded = STANDARD.decode(stored).map_err(|err| err.to_string())?;
        if decoded.len() != 32 {
            return Err("Clave maestra inválida en el almacén del sistema".to_string());
        }
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&decoded);
        Ok(bytes)
    }
}

fn encrypt_with(key: &[u8; 32], plain: &str) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| e.to_string())?;
    let nonce = Nonce::generate();
    let ciphertext = cipher
        .encrypt(&nonce, plain.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut out = nonce.to_vec();
    out.extend(ciphertext);
    Ok(STANDARD.encode(out))
}

fn decrypt_with(key: &[u8; 32], encoded: &str) -> Result<String, String> {
    let data = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
    if data.len() < 13 {
        return Err("Valor cifrado inválido".to_string());
    }
    let (nonce, ciphertext) = data.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| e.to_string())?;
    let nonce = Nonce::try_from(nonce).map_err(|e| e.to_string())?;
    let plain = cipher
        .decrypt(&nonce, ciphertext)
        .map_err(|e| e.to_string())?;
    String::from_utf8(plain).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn secret_set(key: String, value: String) -> Result<(), String> {
    entry(&key)?.set_password(&value).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn secret_get(key: String) -> Result<Option<String>, String> {
    match entry(&key)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub fn secret_delete(key: String) -> Result<(), String> {
    match entry(&key)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub async fn config_secret_set_impl(
    pool: &SqlitePool,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let master = master_key()?;
    let encrypted = encrypt_with(&master, value)?;
    sqlx::query(
        "INSERT INTO configuracion (clave, valor, cifrado) VALUES (?, ?, 1) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor, cifrado = 1, fecha_modificacion = datetime('now')",
    )
    .bind(key)
    .bind(encrypted)
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn config_secret_get_impl(pool: &SqlitePool, key: &str) -> Result<Option<String>, String> {
    let row: Option<(String, i64)> =
        sqlx::query_as("SELECT valor, cifrado FROM configuracion WHERE clave = ?")
            .bind(key)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
    match row {
        None => Ok(None),
        Some((value, 1)) => Ok(Some(decrypt_with(&master_key()?, &value)?)),
        Some((value, _)) => Ok(Some(value)),
    }
}

#[tauri::command]
pub async fn config_secret_set(
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), String> {
    config_secret_set_impl(&state.pool, &key, &value).await
}

#[tauri::command]
pub async fn config_secret_get(
    state: State<'_, AppState>,
    key: String,
) -> Result<Option<String>, String> {
    config_secret_get_impl(&state.pool, &key).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encryption_roundtrip_and_tamper() {
        let key = [7u8; 32];
        let encrypted = encrypt_with(&key, "dato secreto ñ").unwrap();
        assert_eq!(decrypt_with(&key, &encrypted).unwrap(), "dato secreto ñ");
        assert!(decrypt_with(&[8u8; 32], &encrypted).is_err());
        let mut bytes = STANDARD.decode(&encrypted).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        assert!(decrypt_with(&key, &STANDARD.encode(bytes)).is_err());
    }
}
