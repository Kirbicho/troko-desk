use std::collections::HashMap;

use serde_json::{json, Map, Value};
use sqlx::SqlitePool;

fn get_str(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn get_i64(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn get_bool(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn get_opt_i64(v: &Value, k: &str) -> Option<i64> {
    v.get(k).and_then(Value::as_i64)
}

fn get_opt_str(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn array<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn object<'a>(v: &'a Value, k: &str) -> Option<&'a Map<String, Value>> {
    v.get(k).and_then(Value::as_object)
}

fn to_json(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

fn cfg_json(cfg: &HashMap<String, String>, key: &str) -> Value {
    cfg.get(key).and_then(|raw| serde_json::from_str(raw).ok()).unwrap_or(Value::Null)
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

type MailRow = (i64, i64, String, String, String, String, String, String, String, i64, i64);
type HabitRow = (i64, String, String, String, i64, String, i64, Option<String>, Option<String>);

pub async fn load(pool: &SqlitePool) -> Result<Option<Value>, String> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT clave, valor FROM configuracion")
        .fetch_all(pool)
        .await
        .map_err(err)?;
    let cfg: HashMap<String, String> = rows.into_iter().collect();
    if !cfg.contains_key("snapshot_initialized") {
        return Ok(None);
    }

    let mut out = Map::new();
    out.insert("v".into(), json!(1));
    out.insert("uid".into(), cfg_json(&cfg, "uid"));
    out.insert("view".into(), cfg_json(&cfg, "view"));
    out.insert("model".into(), cfg_json(&cfg, "model"));
    out.insert("settings".into(), cfg_json(&cfg, "settings"));
    out.insert("taskFilter".into(), cfg_json(&cfg, "taskFilter"));
    out.insert("mailFolder".into(), cfg_json(&cfg, "mailFolder"));
    out.insert("mailOpen".into(), cfg_json(&cfg, "mailOpen"));
    out.insert("activeAccount".into(), cfg_json(&cfg, "activeAccount"));

    let tasks: Vec<(i64, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, titulo, descripcion, prioridad, etiqueta, estado FROM tarea ORDER BY orden, id",
    )
    .fetch_all(pool)
    .await
    .map_err(err)?;
    out.insert(
        "tasks".into(),
        Value::Array(
            tasks
                .into_iter()
                .map(|(id, title, desc, prio, tag, state)| {
                    json!({"id": id, "title": title, "desc": desc, "prio": prio, "tag": tag, "state": state})
                })
                .collect(),
        ),
    );

    let habit_rows: Vec<HabitRow> = sqlx::query_as(
        "SELECT id, nombre, hora_recordatorio, color, meta_diaria, unidad, intervalo_minutos, hora_inicio, hora_fin FROM habito ORDER BY orden, id",
    )
    .fetch_all(pool)
    .await
    .map_err(err)?;
    let regs: Vec<(i64, String, i64)> = sqlx::query_as(
        "SELECT habito_id, fecha, cantidad_registrada FROM registro_habito ORDER BY fecha",
    )
    .fetch_all(pool)
    .await
    .map_err(err)?;
    let mut days_by_habit: HashMap<i64, Map<String, Value>> = HashMap::new();
    for (habit_id, fecha, cantidad) in regs {
        days_by_habit
            .entry(habit_id)
            .or_default()
            .insert(fecha, json!(cantidad));
    }
    out.insert(
        "habits".into(),
        Value::Array(
            habit_rows
                .into_iter()
                .map(|(id, name, time, color, meta, unit, every, from, to)| {
                    let days = days_by_habit.remove(&id).unwrap_or_default();
                    json!({"id": id, "name": name, "time": time, "color": color, "days": days,
                           "meta": meta, "unit": unit, "every": every, "from": from, "to": to})
                })
                .collect(),
        ),
    );

    let sesiones: Vec<(i64, String, String, String, String)> = sqlx::query_as(
        "SELECT duracion_minutos, tipo, etiqueta, hora, fecha FROM sesion_enfoque ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .map_err(err)?;
    let sessions: Vec<Value> = sesiones
        .into_iter()
        .map(|(min, kind, label, when, day)| {
            json!({"day": day, "kind": kind, "min": min, "label": label, "when": when})
        })
        .collect();
    let focus_cfg = cfg_json(&cfg, "focus");
    out.insert(
        "focus".into(),
        json!({
            "total": focus_cfg.get("total").and_then(Value::as_i64).unwrap_or(25 * 60),
            "left": focus_cfg.get("left").and_then(Value::as_i64).unwrap_or(25 * 60),
            "running": false,
            "kind": focus_cfg.get("kind").and_then(Value::as_str).unwrap_or("enfoque"),
            "timer": null,
            "sessions": sessions
        }),
    );

    let active_conversation: i64 = cfg
        .get("active_conversation")
        .and_then(|raw| serde_json::from_str::<i64>(raw).ok())
        .unwrap_or(1);
    let mensajes: Vec<(String, String)> = sqlx::query_as(
        "SELECT rol, contenido FROM mensaje_chat WHERE conversacion_id = ? ORDER BY id",
    )
    .bind(active_conversation)
    .fetch_all(pool)
    .await
    .map_err(err)?;
    out.insert(
        "chat".into(),
        Value::Array(
            mensajes
                .into_iter()
                .map(|(rol, contenido)| {
                    let role = match rol.as_str() {
                        "USUARIO" => "me",
                        _ => "ai",
                    };
                    json!({"role": role, "text": contenido})
                })
                .collect(),
        ),
    );

    let cuentas: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, nombre, correo FROM correo_cuenta ORDER BY id")
            .fetch_all(pool)
            .await
            .map_err(err)?;
    out.insert(
        "accounts".into(),
        Value::Array(
            cuentas
                .into_iter()
                .map(|(id, name, email)| json!({"id": id, "name": name, "email": email}))
                .collect(),
        ),
    );

    let mails: Vec<MailRow> =
        sqlx::query_as(
            "SELECT id, cuenta_id, carpeta, remitente, correo, color, asunto, cuerpo, fecha, leido, favorito FROM correo ORDER BY orden, id",
        )
        .fetch_all(pool)
        .await
        .map_err(err)?;
    out.insert(
        "mails".into(),
        Value::Array(
            mails
                .into_iter()
                .map(|(id, account, folder, from, email, color, subj, body, when, read, star)| {
                    json!({
                        "id": id, "account": account, "folder": folder, "from": from, "email": email,
                        "color": color, "subj": subj, "body": body, "when": when,
                        "read": read != 0, "star": star != 0
                    })
                })
                .collect(),
        ),
    );

    Ok(Some(Value::Object(out)))
}

pub async fn seed(pool: &SqlitePool, p: &Value) -> Result<(), String> {
    let mut tx = pool.begin().await.map_err(err)?;

    let tables = [
        "mensaje_chat",
        "conversacion",
        "registro_habito",
        "habito",
        "sesion_enfoque",
        "tarea",
        "correo",
        "correo_cuenta",
        "configuracion",
    ];
    for table in tables {
        sqlx::query(&format!("DELETE FROM {table}"))
            .execute(&mut *tx)
            .await
            .map_err(err)?;
    }

    for (orden, t) in array(p, "tasks").iter().enumerate() {
        let state = get_str(t, "state");
        sqlx::query(
            "INSERT INTO tarea (id, titulo, descripcion, prioridad, etiqueta, estado, fecha_vencimiento, completada, creada_por_ia, orden) VALUES (?, ?, ?, ?, ?, ?, NULL, ?, 0, ?)",
        )
        .bind(get_i64(t, "id"))
        .bind(get_str(t, "title"))
        .bind(get_str(t, "desc"))
        .bind(get_str(t, "prio"))
        .bind(get_str(t, "tag"))
        .bind(state.as_str())
        .bind((state == "completada") as i64)
        .bind(orden as i64)
        .execute(&mut *tx)
        .await
        .map_err(err)?;
    }

    for (orden, h) in array(p, "habits").iter().enumerate() {
        let habit_id = get_i64(h, "id");
        sqlx::query(
            "INSERT INTO habito (id, nombre, meta_diaria, unidad, intervalo_minutos, hora_inicio, hora_fin, hora_recordatorio, color, activo, orden) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?)",
        )
        .bind(habit_id)
        .bind(get_str(h, "name"))
        .bind(h.get("meta").and_then(Value::as_i64).unwrap_or(1))
        .bind(get_str(h, "unit"))
        .bind(h.get("every").and_then(Value::as_i64).unwrap_or(0))
        .bind(get_opt_str(h, "from"))
        .bind(get_opt_str(h, "to"))
        .bind(get_str(h, "time"))
        .bind(get_str(h, "color"))
        .bind(orden as i64)
        .execute(&mut *tx)
        .await
        .map_err(err)?;

        if let Some(days) = object(h, "days") {
            for (fecha, val) in days {
                let cantidad = val.as_i64().unwrap_or(0);
                if cantidad <= 0 {
                    continue;
                }
                sqlx::query(
                    "INSERT INTO registro_habito (habito_id, fecha, cantidad_registrada) VALUES (?, ?, ?)",
                )
                .bind(habit_id)
                .bind(fecha.as_str())
                .bind(cantidad)
                .execute(&mut *tx)
                .await
                .map_err(err)?;
            }
        }
    }

    if let Some(focus) = p.get("focus") {
        for se in array(focus, "sessions") {
            sqlx::query(
                "INSERT INTO sesion_enfoque (duracion_minutos, estado, fecha, tipo, etiqueta, hora) VALUES (?, 'COMPLETADA', ?, ?, ?, ?)",
            )
            .bind(get_i64(se, "min"))
            .bind(get_str(se, "day"))
            .bind(get_str(se, "kind"))
            .bind(get_str(se, "label"))
            .bind(get_str(se, "when"))
            .execute(&mut *tx)
            .await
            .map_err(err)?;
        }
    }

    sqlx::query("INSERT INTO conversacion (id, titulo) VALUES (1, 'Principal')")
        .execute(&mut *tx)
        .await
        .map_err(err)?;
    for msg in array(p, "chat") {
        let rol = match get_str(msg, "role").as_str() {
            "me" => "USUARIO",
            "ai" => "TROKO",
            _ => "SISTEMA",
        };
        sqlx::query("INSERT INTO mensaje_chat (conversacion_id, rol, contenido) VALUES (1, ?, ?)")
            .bind(rol)
            .bind(get_str(msg, "text"))
            .execute(&mut *tx)
            .await
            .map_err(err)?;
    }

    let mut account_ids: Vec<i64> = Vec::new();
    for a in array(p, "accounts") {
        let id = get_i64(a, "id");
        account_ids.push(id);
        sqlx::query("INSERT INTO correo_cuenta (id, nombre, correo, imap_host, imap_port, smtp_host, smtp_port, usuario) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(id)
            .bind(get_str(a, "name"))
            .bind(get_str(a, "email"))
            .bind(get_str(a, "imapHost"))
            .bind(a.get("imapPort").and_then(Value::as_i64).unwrap_or(993))
            .bind(get_str(a, "smtpHost"))
            .bind(a.get("smtpPort").and_then(Value::as_i64).unwrap_or(587))
            .bind(get_str(a, "usuario"))
            .execute(&mut *tx)
            .await
            .map_err(err)?;
    }
    if account_ids.is_empty() {
        sqlx::query("INSERT INTO correo_cuenta (id, nombre, correo) VALUES (1, 'Local', '')")
            .execute(&mut *tx)
            .await
            .map_err(err)?;
        account_ids.push(1);
    }
    let first_account = account_ids[0];
    for (orden, m) in array(p, "mails").iter().enumerate() {
        let account = get_opt_i64(m, "account")
            .filter(|id| account_ids.contains(id))
            .unwrap_or(first_account);
        sqlx::query(
            "INSERT INTO correo (id, cuenta_id, carpeta, remitente, correo, color, asunto, cuerpo, fecha, leido, favorito, orden) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(get_i64(m, "id"))
        .bind(account)
        .bind(get_str(m, "folder"))
        .bind(get_str(m, "from"))
        .bind(get_str(m, "email"))
        .bind(get_str(m, "color"))
        .bind(get_str(m, "subj"))
        .bind(get_str(m, "body"))
        .bind(get_str(m, "when"))
        .bind(get_bool(m, "read") as i64)
        .bind(get_bool(m, "star") as i64)
        .bind(orden as i64)
        .execute(&mut *tx)
        .await
        .map_err(err)?;
    }

    let model = get_str(p, "model");
    if !model.is_empty() {
        sqlx::query("INSERT INTO modelo_ia (nombre_modelo, estado) SELECT ?, 'ACTIVO' WHERE NOT EXISTS (SELECT 1 FROM modelo_ia WHERE nombre_modelo = ?)")
            .bind(&model)
            .bind(&model)
            .execute(&mut *tx)
            .await
            .map_err(err)?;
        sqlx::query("UPDATE modelo_ia SET estado = CASE WHEN nombre_modelo = ? THEN 'ACTIVO' ELSE 'ELIMINADO' END")
            .bind(&model)
            .execute(&mut *tx)
            .await
            .map_err(err)?;
    }

    let focus_cfg = p
        .get("focus")
        .map(|f| json!({"total": get_i64(f, "total"), "left": get_i64(f, "left"), "kind": get_str(f, "kind")}))
        .unwrap_or(Value::Null);
    let cfg_rows: [(&str, Value); 10] = [
        ("snapshot_initialized", json!(true)),
        ("uid", json!(get_i64(p, "uid"))),
        ("view", json!(get_str(p, "view"))),
        ("model", json!(get_str(p, "model"))),
        ("settings", p.get("settings").cloned().unwrap_or(Value::Null)),
        ("taskFilter", json!(get_str(p, "taskFilter"))),
        ("mailFolder", json!(get_str(p, "mailFolder"))),
        ("mailOpen", p.get("mailOpen").cloned().unwrap_or(Value::Null)),
        ("activeAccount", json!(get_i64(p, "activeAccount"))),
        ("focus", focus_cfg),
    ];
    for (clave, valor) in cfg_rows {
        sqlx::query("INSERT INTO configuracion (clave, valor) VALUES (?, ?)")
            .bind(clave)
            .bind(to_json(&valor))
            .execute(&mut *tx)
            .await
            .map_err(err)?;
    }

    tx.commit().await.map_err(err)?;
    Ok(())
}

pub async fn save_ui(pool: &SqlitePool, p: &Value) -> Result<(), String> {
    let focus_cfg = p
        .get("focus")
        .map(|f| json!({"total": get_i64(f, "total"), "left": get_i64(f, "left"), "kind": get_str(f, "kind")}))
        .unwrap_or(Value::Null);
    let rows: [(&str, Value); 9] = [
        ("uid", json!(get_i64(p, "uid"))),
        ("view", json!(get_str(p, "view"))),
        ("model", json!(get_str(p, "model"))),
        ("settings", p.get("settings").cloned().unwrap_or(Value::Null)),
        ("taskFilter", json!(get_str(p, "taskFilter"))),
        ("mailFolder", json!(get_str(p, "mailFolder"))),
        ("mailOpen", p.get("mailOpen").cloned().unwrap_or(Value::Null)),
        ("activeAccount", json!(get_i64(p, "activeAccount"))),
        ("focus", focus_cfg),
    ];
    for (clave, valor) in rows {
        sqlx::query(
            "INSERT INTO configuracion (clave, valor) VALUES (?, ?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor, fecha_modificacion = datetime('now')",
        )
        .bind(clave)
        .bind(to_json(&valor))
        .execute(pool)
        .await
        .map_err(err)?;
    }
    Ok(())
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

    fn sample_snapshot() -> Value {
        json!({
            "v": 1,
            "uid": 105,
            "view": "tareas",
            "model": "Qwen2.5-3B-Instruct",
            "settings": {"light": true, "islandExpanded": false, "sound": true, "tts": false, "temp": 0.4},
            "taskFilter": "pendiente",
            "tasks": [
                {"id": 7, "title": "Comprar pan", "desc": "Integral", "prio": "alta", "tag": "Casa", "state": "pendiente"},
                {"id": 9, "title": "Estudiar", "desc": "", "prio": "media", "tag": "", "state": "completada"}
            ],
            "habits": [
                {"id": 3, "name": "Agua", "time": "08:00", "color": "blue", "meta": 8, "unit": "vaso", "every": 90, "days": {"2026-12-07": 2, "2026-12-08": 1}}
            ],
            "focus": {"total": 900, "left": 300, "running": false, "kind": "descanso", "timer": null,
                "sessions": [{"day": "2026-12-08", "kind": "enfoque", "min": 25, "label": "Estudiar", "when": "10:00"}]},
            "mailFolder": "recibidos",
            "mailOpen": 5,
            "accounts": [{"id": 1, "name": "Angel Lara", "email": "a@ejemplo.com"}],
            "activeAccount": 1,
            "mails": [
                {"id": 5, "folder": "recibidos", "from": "Prof", "email": "p@ejemplo.com", "color": "#fff",
                 "subj": "Hola", "body": "Cuerpo", "when": "Ayer", "read": false, "star": true}
            ],
            "chat": [
                {"role": "me", "text": "Hola"},
                {"role": "ai", "text": "¿En qué te ayudo?"}
            ]
        })
    }

    #[tokio::test]
    async fn snapshot_roundtrip() {
        let pool = memory_pool().await;
        assert!(load(&pool).await.unwrap().is_none());

        seed(&pool, &sample_snapshot()).await.unwrap();
        let back = load(&pool).await.unwrap().unwrap();

        assert_eq!(back["view"], "tareas");
        assert_eq!(back["model"], "Qwen2.5-3B-Instruct");
        assert_eq!(back["settings"]["light"].as_bool(), Some(true));
        assert_eq!(back["taskFilter"], "pendiente");
        assert_eq!(back["tasks"][0]["title"], "Comprar pan");
        assert_eq!(back["tasks"][1]["state"], "completada");
        assert_eq!(back["habits"][0]["days"]["2026-12-07"].as_i64(), Some(2));
        assert_eq!(back["habits"][0]["time"], "08:00");
        assert_eq!(back["habits"][0]["meta"].as_i64(), Some(8));
        assert_eq!(back["habits"][0]["every"].as_i64(), Some(90));
        assert_eq!(back["focus"]["kind"], "descanso");
        assert_eq!(back["focus"]["sessions"][0]["label"], "Estudiar");
        assert_eq!(back["chat"][0]["role"], "me");
        assert_eq!(back["chat"][1]["role"], "ai");
        assert_eq!(back["accounts"][0]["email"], "a@ejemplo.com");
        assert_eq!(back["mails"][0]["star"].as_bool(), Some(true));
        assert_eq!(back["mailOpen"].as_i64(), Some(5));

        seed(&pool, &sample_snapshot()).await.unwrap();
        let again = load(&pool).await.unwrap().unwrap();
        assert_eq!(again["tasks"].as_array().unwrap().len(), 2);
        let model_rows: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM modelo_ia")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(model_rows.0, 1);
    }

    #[tokio::test]
    async fn tasks_and_habits_share_sqlite_with_snapshot() {
        let pool = memory_pool().await;
        seed(&pool, &sample_snapshot()).await.unwrap();
        crate::tasks::create(&pool, "Nueva desde Rust", "", "alta", "Test")
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO habito (id, nombre, meta_diaria, unidad, intervalo_minutos, hora_recordatorio, color) VALUES (50, 'Agua', 8, 'vaso', 90, '08:00', 'lime')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let back = load(&pool).await.unwrap().unwrap();
        let titles: Vec<&str> = back["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["title"].as_str())
            .collect();
        assert!(titles.contains(&"Nueva desde Rust"));
        assert!(titles.contains(&"Comprar pan"));

        let habits = crate::scheduler::habit_list(&pool).await.unwrap();
        let agua = habits.iter().find(|h| h["name"] == "Agua").unwrap();
        assert_eq!(agua["meta"].as_i64(), Some(8));
        assert_eq!(agua["every"].as_i64(), Some(90));
    }
}
