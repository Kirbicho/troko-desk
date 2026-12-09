use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, Message, SmtpTransport, Transport};
use mail_parser::MessageParser;
use serde::Serialize;
use sqlx::SqlitePool;
use tauri::State;

use crate::db::AppState;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchedMail {
    pub uid: String,
    pub from: String,
    pub email: String,
    pub subj: String,
    pub body: String,
    pub when: String,
}

#[derive(Debug)]
pub struct AccountNet {
    pub name: String,
    pub email: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub usuario: String,
}

fn password_key(id: i64) -> String {
    format!("mail-password-{id}")
}

pub fn set_password(id: i64, password: &str) -> Result<(), String> {
    keyring::Entry::new("troko-desk", &password_key(id))
        .map_err(|e| e.to_string())?
        .set_password(password)
        .map_err(|e| e.to_string())
}

fn get_password(id: i64) -> Result<String, String> {
    match keyring::Entry::new("troko-desk", &password_key(id))
        .map_err(|e| e.to_string())?
        .get_password()
    {
        Ok(v) => Ok(v),
        Err(keyring::Error::NoEntry) => {
            Err("No hay contraseña guardada para esta cuenta".to_string())
        }
        Err(e) => Err(e.to_string()),
    }
}

pub async fn account(pool: &SqlitePool, id: i64) -> Result<AccountNet, String> {
    let row: Option<(i64, String, String, String, i64, String, i64, String)> = sqlx::query_as(
        "SELECT id, nombre, correo, imap_host, imap_port, smtp_host, smtp_port, usuario FROM correo_cuenta WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;
    let (_id, name, email, imap_host, imap_port, smtp_host, smtp_port, usuario) =
        row.ok_or_else(|| "Cuenta no encontrada".to_string())?;
    Ok(AccountNet {
        name,
        email,
        imap_host,
        imap_port: imap_port as u16,
        smtp_host,
        smtp_port: smtp_port as u16,
        usuario,
    })
}

pub fn test_imap(acc: &AccountNet, password: &str) -> Result<u32, String> {
    if acc.imap_host.trim().is_empty() {
        return Err("Falta el servidor IMAP de esta cuenta".to_string());
    }
    let tls = native_tls::TlsConnector::builder()
        .build()
        .map_err(|e| e.to_string())?;
    let client = imap::connect((acc.imap_host.as_str(), acc.imap_port), &acc.imap_host, &tls)
        .map_err(|e| e.to_string())?;
    let mut session = client.login(&acc.usuario, password).map_err(|e| {
        format!(
            "No se pudo iniciar sesión como «{}»: {}. Usa una contraseña de aplicación (16 caracteres, sin espacios) y el correo completo como usuario.",
            acc.usuario, e.0
        )
    })?;
    let mailbox = session.select("INBOX").map_err(|e| e.to_string())?;
    let exists = mailbox.exists;
    let _ = session.logout();
    Ok(exists)
}

pub fn fetch_inbox(
    acc: &AccountNet,
    password: &str,
    limit: usize,
) -> Result<Vec<FetchedMail>, String> {
    if acc.imap_host.trim().is_empty() {
        return Err("Falta el servidor IMAP de esta cuenta".to_string());
    }
    let tls = native_tls::TlsConnector::builder()
        .build()
        .map_err(|e| e.to_string())?;
    let client = imap::connect((acc.imap_host.as_str(), acc.imap_port), &acc.imap_host, &tls)
        .map_err(|e| e.to_string())?;
    let mut session = client.login(&acc.usuario, password).map_err(|e| {
        format!(
            "No se pudo iniciar sesión como «{}»: {}. Usa una contraseña de aplicación (16 caracteres, sin espacios) y el correo completo como usuario.",
            acc.usuario, e.0
        )
    })?;
    let mailbox = session.select("INBOX").map_err(|e| e.to_string())?;
    let exists = mailbox.exists;
    if exists == 0 {
        let _ = session.logout();
        return Ok(Vec::new());
    }
    let start = if exists as usize > limit {
        exists - limit as u32 + 1
    } else {
        1
    };
    let fetches = session
        .fetch(format!("{start}:*"), "(UID BODY.PEEK[])")
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for fetch in fetches.iter() {
        let Some(raw) = fetch.body() else { continue };
        let uid = fetch.uid.map(|u| u.to_string()).unwrap_or_default();
        out.push(parse_message(&uid, raw));
    }
    let _ = session.logout();
    Ok(out)
}

pub fn parse_message(uid: &str, raw: &[u8]) -> FetchedMail {
    let mut out = FetchedMail {
        uid: uid.to_string(),
        from: "Desconocido".to_string(),
        email: String::new(),
        subj: "(Sin asunto)".to_string(),
        body: String::new(),
        when: String::new(),
    };
    if let Some(msg) = MessageParser::default().parse(raw) {
        if let Some(from) = msg.from().and_then(|f| f.first()) {
            out.from = from.name().unwrap_or("Desconocido").to_string();
            out.email = from.address().unwrap_or("").to_string();
        }
        if let Some(subject) = msg.subject() {
            out.subj = subject.to_string();
        }
        out.body = msg
            .body_text(0)
            .map(|c| c.to_string())
            .or_else(|| msg.body_html(0).map(|c| strip_html_tags(&c)))
            .unwrap_or_default();
        if let Some(date) = msg.date() {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&date.to_rfc3339()) {
                out.when = dt
                    .with_timezone(&chrono::Local)
                    .format("%d/%m %H:%M")
                    .to_string();
            }
        }
    }
    if out.when.is_empty() {
        out.when = chrono::Local::now().format("%d/%m %H:%M").to_string();
    }
    out
}

fn strip_html_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

pub fn send_message(
    acc: &AccountNet,
    password: &str,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    if acc.smtp_host.trim().is_empty() {
        return Err("Falta el servidor SMTP de esta cuenta".to_string());
    }
    let from = Mailbox::new(
        Some(acc.name.clone()),
        acc.email.parse::<Address>().map_err(|e| e.to_string())?,
    );
    let to = Mailbox::new(None, to.parse::<Address>().map_err(|e| e.to_string())?);
    let email = Message::builder()
        .from(from)
        .to(to)
        .subject(subject)
        .body(body.to_string())
        .map_err(|e| e.to_string())?;
    let credentials = Credentials::new(acc.usuario.clone(), password.to_string());
    let builder = if acc.smtp_port == 465 {
        SmtpTransport::relay(&acc.smtp_host)
    } else {
        SmtpTransport::starttls_relay(&acc.smtp_host)
    }
    .map_err(|e| e.to_string())?;
    let mailer = builder.port(acc.smtp_port).credentials(credentials).build();
    mailer.send(&email).map_err(|e| e.to_string())?;
    Ok(())
}

fn color_for(email: &str) -> &'static str {
    const PALETTE: [&str; 6] = ["#f59e0b", "#60a5fa", "#4ade80", "#a78bfa", "#f472b6", "#22d3ee"];
    let hash = email
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    PALETTE[(hash as usize) % PALETTE.len()]
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn mail_account_save(
    state: State<'_, AppState>,
    id: Option<i64>,
    name: String,
    email: String,
    imap_host: String,
    imap_port: i64,
    smtp_host: String,
    smtp_port: i64,
    usuario: String,
    password: Option<String>,
) -> Result<crate::mail::MailState, String> {
    let result = crate::mail::save_account(
        &state.pool, id, &name, &email, &imap_host, imap_port, &smtp_host, smtp_port, &usuario,
    )
    .await?;
    let password = password
        .map(|p| p.split_whitespace().collect::<String>())
        .filter(|p| !p.is_empty());
    if let Some(password) = password {
        let account_id = match id {
            Some(id) => id,
            None => result
                .accounts
                .last()
                .and_then(|a| a["id"].as_i64())
                .ok_or_else(|| "No se pudo determinar la cuenta".to_string())?,
        };
        let p = password.clone();
        tauri::async_runtime::spawn_blocking(move || set_password(account_id, &p))
            .await
            .map_err(|e| e.to_string())??;
    }
    Ok(result)
}

#[tauri::command]
pub async fn mail_account_test(state: State<'_, AppState>, id: i64) -> Result<String, String> {
    let acc = account(&state.pool, id).await?;
    let password = get_password(id)?;
    let exists = tauri::async_runtime::spawn_blocking(move || test_imap(&acc, &password))
        .await
        .map_err(|e| e.to_string())??;
    Ok(format!("Conexión correcta. Bandeja de entrada: {exists} mensajes."))
}

#[tauri::command]
pub async fn mail_sync(
    state: State<'_, AppState>,
    id: i64,
    limit: Option<u32>,
) -> Result<crate::mail::MailState, String> {
    let acc = account(&state.pool, id).await?;
    let password = get_password(id)?;
    let limit = limit.unwrap_or(25) as usize;
    let fetched = tauri::async_runtime::spawn_blocking(move || fetch_inbox(&acc, &password, limit))
        .await
        .map_err(|e| e.to_string())??;

    for mail in fetched {
        let color = color_for(&mail.email);
        sqlx::query(
            "INSERT OR IGNORE INTO correo (id, cuenta_id, carpeta, remitente, correo, color, asunto, cuerpo, fecha, leido, favorito, orden, uid_externo) \
             VALUES ((SELECT COALESCE(MAX(id),0)+1 FROM correo), ?, 'recibidos', ?, ?, ?, ?, ?, ?, 0, 0, (SELECT COALESCE(MIN(orden),0)-1 FROM correo), ?)",
        )
        .bind(id)
        .bind(&mail.from)
        .bind(&mail.email)
        .bind(color)
        .bind(&mail.subj)
        .bind(&mail.body)
        .bind(&mail.when)
        .bind(&mail.uid)
        .execute(&state.pool)
        .await
        .map_err(|e| e.to_string())?;
    }
    crate::mail::load(&state.pool).await
}

#[tauri::command]
pub async fn mail_send(
    state: State<'_, AppState>,
    id: i64,
    to: String,
    subj: String,
    body: String,
) -> Result<crate::mail::MailState, String> {
    let acc = account(&state.pool, id).await?;
    let password = get_password(id)?;
    let from_name = acc.name.clone();
    let (to_send, subj_send, body_send) = (to.clone(), subj.clone(), body.clone());
    tauri::async_runtime::spawn_blocking(move || {
        send_message(&acc, &password, &to_send, &subj_send, &body_send)
    })
    .await
    .map_err(|e| e.to_string())??;

    crate::mail::save_mail(
        &state.pool,
        id,
        "enviados",
        &from_name,
        &format!("para: {to}"),
        &subj,
        &body,
        "Ahora",
    )
    .await
}

#[tauri::command]
pub async fn mail_summarize(state: State<'_, AppState>, id: i64) -> Result<String, String> {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT asunto, cuerpo FROM correo WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| e.to_string())?;
    let (subject, body) = row.ok_or_else(|| "Correo no encontrado".to_string())?;
    let prompt = format!(
        "Resume este correo en 2 o 3 frases claras, en español.\nAsunto: {subject}\n\n{body}"
    );
    let handle = state.ai.clone();
    let ai = tauri::async_runtime::spawn_blocking(move || {
        crate::ai::quick_reply(&handle, &prompt, 96)
    })
    .await
    .map_err(|e| e.to_string())?;
    match ai {
        Ok(text) if !text.trim().is_empty() => Ok(text.trim().to_string()),
        _ => Ok(simple_summary(&body)),
    }
}

pub fn simple_summary(body: &str) -> String {
    let clean = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = clean.chars().take(220).collect();
    if clean.chars().count() > 220 {
        out.push('…');
    }
    if out.is_empty() {
        "(Sin contenido)".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_raw_message() {
        let raw = b"From: Ana Perez <ana@ejemplo.com>\r\nSubject: Hola Troko\r\nDate: Tue, 08 Dec 2026 10:30:00 -0600\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHola, esto es una prueba.";
        let mail = parse_message("42", raw);
        assert_eq!(mail.uid, "42");
        assert_eq!(mail.from, "Ana Perez");
        assert_eq!(mail.email, "ana@ejemplo.com");
        assert_eq!(mail.subj, "Hola Troko");
        assert!(mail.body.contains("esto es una prueba"));
        assert!(mail.when.contains("08/12"));
        assert_eq!(color_for("ana@ejemplo.com"), color_for("ana@ejemplo.com"));
    }

    #[test]
    fn strips_html() {
        assert_eq!(strip_html_tags("<p>Hola <b>mundo</b></p>"), "Hola mundo");
    }

    #[test]
    fn fallback_summary_truncates() {
        let long = "palabra ".repeat(80);
        let summary = simple_summary(&long);
        assert!(summary.ends_with('…'));
        assert!(summary.chars().count() <= 221);
        assert_eq!(simple_summary("  "), "(Sin contenido)");
    }

    #[test]
    #[ignore]
    fn smoke_imap() {
        let acc = AccountNet {
            name: "Prueba".into(),
            email: std::env::var("TROKO_TEST_IMAP_USER").expect("define TROKO_TEST_IMAP_USER"),
            imap_host: std::env::var("TROKO_TEST_IMAP_HOST").unwrap_or_else(|_| "imap.gmail.com".into()),
            imap_port: 993,
            smtp_host: String::new(),
            smtp_port: 587,
            usuario: std::env::var("TROKO_TEST_IMAP_USER").unwrap(),
        };
        let password = std::env::var("TROKO_TEST_IMAP_PASS").expect("define TROKO_TEST_IMAP_PASS");
        let exists = test_imap(&acc, &password).expect("conectar a IMAP");
        println!("INBOX: {exists} mensajes");
        let mails = fetch_inbox(&acc, &password, 3).expect("leer correo");
        println!("Leídos {} correos", mails.len());
    }
}
