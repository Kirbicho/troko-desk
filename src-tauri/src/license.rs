use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::NaiveDate;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::State;

use crate::db::AppState;

// Clave pública Ed25519 del proyecto. La privada NO se distribuye:
// se usa con `node tools/license.cjs sign` para emitir licencias.
const LICENSE_PUBLIC_KEY: &str = "APeTjgSLrPdxuTF5e9SNTn+N8wGk5PrfUeDECVUERsA=";
const EULA_VERSION: &str = "1.0";

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Serialize, Deserialize, Clone)]
pub struct License {
    pub producto: String,
    pub titular: String,
    #[serde(default)]
    pub emitida: String,
    #[serde(default)]
    pub expira: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GateStatus {
    pub license_active: bool,
    pub license_required: bool,
    pub titular: Option<String>,
    pub expira: Option<String>,
    pub eula_accepted: bool,
    pub eula_version: String,
    pub message: Option<String>,
}

fn embedded_key() -> Result<VerifyingKey, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(LICENSE_PUBLIC_KEY)
        .map_err(err)?;
    let arr: [u8; 32] = bytes.try_into().map_err(|_| "Clave pública inválida".to_string())?;
    VerifyingKey::from_bytes(&arr).map_err(err)
}

pub fn verify_with(key: &VerifyingKey, token: &str) -> Result<License, String> {
    let (payload_b64, sig_b64) = token
        .trim()
        .split_once('.')
        .ok_or_else(|| "Formato de licencia inválido".to_string())?;
    let payload = URL_SAFE_NO_PAD.decode(payload_b64).map_err(err)?;
    let sig = URL_SAFE_NO_PAD.decode(sig_b64).map_err(err)?;
    let signature = Signature::from_slice(&sig).map_err(err)?;
    key.verify(&payload, &signature)
        .map_err(|_| "Firma de licencia no válida".to_string())?;
    let license: License = serde_json::from_slice(&payload).map_err(err)?;
    if license.producto != "troko-desk" {
        return Err("La licencia no corresponde a Troko Desk".to_string());
    }
    if !license.expira.is_empty() {
        let expires = NaiveDate::parse_from_str(&license.expira, "%Y-%m-%d")
            .map_err(|_| "Fecha de expiración inválida en la licencia".to_string())?;
        if expires < chrono::Local::now().date_naive() {
            return Err("La licencia expiró".to_string());
        }
    }
    Ok(license)
}

pub fn verify_token(token: &str) -> Result<License, String> {
    verify_with(&embedded_key()?, token)
}

async fn status(pool: &SqlitePool) -> Result<GateStatus, String> {
    let license_row: Option<(String,)> =
        sqlx::query_as("SELECT valor FROM configuracion WHERE clave = 'license'")
            .fetch_optional(pool)
            .await
            .map_err(err)?;
    let mut active = false;
    let mut titular = None;
    let mut expira = None;
    let mut message = None;
    if let Some((raw,)) = license_row {
        let token: String = serde_json::from_str(&raw).unwrap_or_else(|_| raw.trim_matches('"').to_string());
        match verify_token(&token) {
            Ok(license) => {
                active = true;
                titular = Some(license.titular);
                expira = Some(license.expira);
            }
            Err(e) => message = Some(e),
        }
    }
    let eula_row: Option<(String,)> =
        sqlx::query_as("SELECT valor FROM configuracion WHERE clave = 'eula_accepted'")
            .fetch_optional(pool)
            .await
            .map_err(err)?;
    let eula_accepted = eula_row
        .and_then(|(v,)| serde_json::from_str::<String>(&v).ok())
        .map(|v| v == EULA_VERSION)
        .unwrap_or(false);
    Ok(GateStatus {
        license_active: active,
        license_required: !cfg!(debug_assertions),
        titular,
        expira,
        eula_accepted,
        eula_version: EULA_VERSION.to_string(),
        message,
    })
}

#[tauri::command]
pub async fn gate_status(state: State<'_, AppState>) -> Result<GateStatus, String> {
    status(&state.pool).await
}

#[tauri::command]
pub async fn license_activate(state: State<'_, AppState>, token: String) -> Result<GateStatus, String> {
    verify_token(&token)?;
    sqlx::query("INSERT INTO configuracion (clave, valor) VALUES ('license', ?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor, fecha_modificacion = datetime('now')")
        .bind(serde_json::json!(token.trim()).to_string())
        .execute(&state.pool)
        .await
        .map_err(err)?;
    status(&state.pool).await
}

#[tauri::command]
pub async fn eula_accept(state: State<'_, AppState>) -> Result<GateStatus, String> {
    sqlx::query("INSERT INTO configuracion (clave, valor) VALUES ('eula_accepted', ?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor, fecha_modificacion = datetime('now')")
        .bind(serde_json::json!(EULA_VERSION).to_string())
        .execute(&state.pool)
        .await
        .map_err(err)?;
    status(&state.pool).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn token_for(sk: &SigningKey, payload: &str) -> String {
        let sig = sk.sign(payload.as_bytes());
        format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(payload.as_bytes()),
            URL_SAFE_NO_PAD.encode(sig.to_bytes())
        )
    }

    #[test]
    fn verifies_and_rejects_licenses() {
        let sk = SigningKey::from_bytes(&[9u8; 32]);
        let vk = sk.verifying_key();

        let good = r#"{"producto":"troko-desk","titular":"Angel","emitida":"2026-01-01","expira":""}"#;
        let lic = verify_with(&vk, &token_for(&sk, good)).unwrap();
        assert_eq!(lic.titular, "Angel");

        let expired = r#"{"producto":"troko-desk","titular":"Angel","expira":"2000-01-01"}"#;
        assert!(verify_with(&vk, &token_for(&sk, expired)).is_err());

        let wrong_product = r#"{"producto":"otra-app","titular":"Angel","expira":""}"#;
        assert!(verify_with(&vk, &token_for(&sk, wrong_product)).is_err());

        let original = token_for(&sk, good);
        let mut chars: Vec<char> = original.chars().collect();
        chars[0] = if chars[0] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        assert!(verify_with(&vk, &tampered).is_err());

        let other = SigningKey::from_bytes(&[10u8; 32]);
        assert!(verify_with(&vk, &token_for(&other, good)).is_err());
    }
}
