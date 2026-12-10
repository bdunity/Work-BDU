//! Importador desde monday.com (sólo lectura del lado de monday).
//!
//! Lee un espacio de trabajo completo (carpetas, tableros, grupos, columnas,
//! elementos, subelementos, actualizaciones y personas) y lo escribe en la base
//! de BDU. Es repetible: cada objeto queda ligado a su id de monday en
//! `external_refs`, así que volver a correrlo actualiza en lugar de duplicar.
//!
//! Fuentes:
//! - API de monday con un token (`MondayApi`).
//! - Un directorio con respuestas JSON ya descargadas (`load_snapshot_dir`),
//!   útil para pruebas y para importar sin tocar la API.

use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use sqlx::{PgPool, Postgres, Transaction, types::Json as SqlJson};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::automations::{Action, Trigger};

const SOURCE: &str = "monday";

/// Datos crudos de monday con la misma forma que devuelve su API GraphQL.
#[derive(Default, Debug)]
pub struct Snapshot {
    pub workspaces: Vec<Value>,
    pub folders: Vec<Value>,
    pub users: Vec<Value>,
    pub boards: Vec<Value>,
}

impl Snapshot {
    pub fn merge(&mut self, mut v: Value) {
        if let Some(d) = v.get_mut("data") {
            v = d.take();
        }
        for (key, target) in [
            ("workspaces", &mut self.workspaces),
            ("folders", &mut self.folders),
            ("users", &mut self.users),
            ("boards", &mut self.boards),
        ] {
            if let Some(Value::Array(a)) = v.get_mut(key) {
                target.append(a);
            }
        }
    }
}

pub fn load_snapshot_dir(dir: &std::path::Path) -> Result<Snapshot> {
    let mut snap = Snapshot::default();
    let mut paths: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    for p in paths {
        let text = std::fs::read_to_string(&p).with_context(|| format!("leyendo {}", p.display()))?;
        snap.merge(serde_json::from_str(&text).with_context(|| format!("JSON inválido en {}", p.display()))?);
    }
    Ok(snap)
}

// ---------------- Cliente de la API de monday ----------------

pub struct MondayApi {
    http: reqwest::Client,
    token: String,
}

const ITEM_FIELDS: &str = "id name state created_at updated_at creator_id group{id} column_values{id type value text} \
     updates(limit:100){id text_body created_at creator_id creator{name email}} assets{id name file_size file_extension}";

impl MondayApi {
    pub fn new(token: String) -> Self {
        Self { http: reqwest::Client::new(), token }
    }

    async fn query(&self, q: &str, vars: Value) -> Result<Value> {
        for attempt in 0..5 {
            let res = self
                .http
                .post("https://api.monday.com/v2")
                .header("Authorization", &self.token)
                .header("API-Version", "2025-04")
                .json(&json!({"query": q, "variables": vars}))
                .send()
                .await?;
            let status = res.status();
            let body: Value = res.json().await?;
            // Límite de complejidad / tasa: esperar y reintentar.
            let limited = status.as_u16() == 429
                || body.to_string().contains("ComplexityException")
                || body.to_string().contains("RATE_LIMIT");
            if limited {
                let wait = 10 * (attempt + 1);
                tracing::warn!("monday pidió esperar; reintento en {wait}s");
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                continue;
            }
            if let Some(errs) = body.get("errors") {
                return Err(anyhow!("monday devolvió errores: {errs}"));
            }
            return body.get("data").cloned().ok_or_else(|| anyhow!("respuesta sin data: {body}"));
        }
        Err(anyhow!("monday siguió limitando las consultas tras varios intentos"))
    }

    /// Descarga un espacio de trabajo completo. No modifica nada en monday.
    pub async fn fetch_workspace(&self, workspace_id: &str) -> Result<Snapshot> {
        let mut snap = Snapshot::default();
        snap.merge(
            self.query(
                "query($w:[ID!]) { workspaces(ids:$w){id name description} folders(workspace_ids:$w){id name children{id}} }",
                json!({"w": [workspace_id]}),
            )
            .await?,
        );
        // El esquema de usuarios cambia entre versiones de la API; probamos ambos.
        let users = match self.query("{ users(limit:1000){id name email kind status is_deleted} }", json!({})).await {
            Ok(v) => v,
            Err(_) => self.query("{ users(limit:1000){id name email is_guest enabled} }", json!({})).await?,
        };
        snap.merge(users);

        let mut board_ids = vec![];
        for page in 1.. {
            let d = self
                .query(
                    "query($w:[ID!],$p:Int) { boards(workspace_ids:$w, limit:100, page:$p, state:active){id} }",
                    json!({"w": [workspace_id], "p": page}),
                )
                .await?;
            let ids: Vec<String> = d["boards"]
                .as_array()
                .map(|a| a.iter().filter_map(|b| b["id"].as_str().map(String::from)).collect())
                .unwrap_or_default();
            if ids.is_empty() {
                break;
            }
            board_ids.extend(ids);
        }
        for id in board_ids {
            let q = format!(
                "fragment I on Item {{ {ITEM_FIELDS} }}
                 query($b:[ID!]) {{ boards(ids:$b){{ id name description board_kind board_folder_id workspace_id state
                   owners{{id}} subscribers{{id}} groups{{id title color position archived}}
                   columns{{id title type settings_str archived width}}
                   items_page(limit:100){{ cursor items{{ ...I subitems{{ ...I board{{id}} }} }} }} }} }}"
            );
            let mut d = self.query(&q, json!({"b": [id]})).await?;
            let mut board = d["boards"][0].take();
            let mut cursor = board["items_page"]["cursor"].as_str().map(String::from);
            while let Some(c) = cursor {
                let q = format!(
                    "fragment I on Item {{ {ITEM_FIELDS} }}
                     query($c:String!) {{ next_items_page(limit:100, cursor:$c){{ cursor items{{ ...I subitems{{ ...I board{{id}} }} }} }} }}"
                );
                let mut page = self.query(&q, json!({"c": c})).await?;
                cursor = page["next_items_page"]["cursor"].as_str().map(String::from);
                if let (Some(Value::Array(dst)), Value::Array(src)) = (
                    board["items_page"].get_mut("items"),
                    page["next_items_page"]["items"].take(),
                ) {
                    dst.extend(src);
                }
            }
            tracing::info!("descargado tablero {}", board["name"]);
            snap.boards.push(board);
        }
        Ok(snap)
    }
}

// ---------------- Escritura en la base de BDU ----------------

#[derive(Debug, Default)]
pub struct Report {
    pub boards: usize,
    pub groups: usize,
    pub columns: usize,
    pub items: usize,
    pub subitems: usize,
    pub values: usize,
    pub updates: usize,
    pub users: usize,
    pub automations: usize,
    pub warnings: Vec<String>,
}

async fn ref_id(tx: &mut Transaction<'_, Postgres>, entity: &str, ext: &str) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar("SELECT local_id FROM external_refs WHERE source = $1 AND entity = $2 AND external_id = $3")
        .bind(SOURCE)
        .bind(entity)
        .bind(ext)
        .fetch_optional(&mut **tx)
        .await?)
}

/// Devuelve el id local ligado al id de monday, creándolo si no existe.
async fn ensure_ref(tx: &mut Transaction<'_, Postgres>, entity: &str, ext: &str) -> Result<(Uuid, bool)> {
    if let Some(id) = ref_id(tx, entity, ext).await? {
        return Ok((id, false));
    }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO external_refs (source, entity, external_id, local_id) VALUES ($1, $2, $3, $4)")
        .bind(SOURCE)
        .bind(entity)
        .bind(ext)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok((id, true))
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn ts(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|d| d.with_timezone(&Utc))
}

/// Mapea el tipo de columna de monday al nuestro.
pub fn map_column_type(t: &str) -> &'static str {
    match t {
        "text" => "text",
        "long_text" => "long_text",
        "numbers" | "numeric" => "numbers",
        "status" | "color" => "status",
        "dropdown" => "dropdown",
        "people" | "multiple-person" => "people",
        "date" => "date",
        "timeline" | "timerange" => "timeline",
        "checkbox" | "boolean" => "checkbox",
        "file" => "file",
        "link" => "link",
        "email" => "email",
        "phone" => "phone",
        "time_tracking" | "duration" => "time_tracking",
        "button" => "button",
        "creation_log" | "pulse-log" => "creation_log",
        "last_updated" | "pulse-updated" => "last_updated",
        "item_id" | "pulse-id" => "item_id",
        "progress" => "progress",
        _ => "unsupported",
    }
}

/// Convierte la configuración de una columna de monday a la nuestra.
pub fn map_settings(t: &str, raw: &Value, col_ids: &HashMap<String, Uuid>) -> Value {
    match t {
        "status" => {
            let labels = raw.get("labels").and_then(Value::as_object).cloned().unwrap_or_default();
            let colors = raw.get("labels_colors").and_then(Value::as_object).cloned().unwrap_or_default();
            let pos = raw.get("labels_positions_v2").and_then(Value::as_object).cloned().unwrap_or_default();
            let done: HashSet<String> = raw
                .get("done_colors")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(s).collect())
                .unwrap_or_default();
            let mut out: Vec<(i64, Value)> = labels
                .iter()
                .filter(|(_, name)| !s(name).trim().is_empty())
                .map(|(idx, name)| {
                    let color = colors.get(idx).and_then(|c| c.get("color")).map(s).unwrap_or("#8a94a6".into());
                    let p = pos.get(idx).and_then(Value::as_i64).unwrap_or(idx.parse().unwrap_or(0));
                    (p, json!({"id": idx, "name": s(name), "color": color, "done": done.contains(idx)}))
                })
                .collect();
            out.sort_by_key(|(p, _)| *p);
            json!({"labels": out.into_iter().map(|(_, l)| l).collect::<Vec<_>>()})
        }
        "dropdown" => {
            let opts: Vec<Value> = raw
                .get("labels")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(|l| json!({"id": s(&l["id"]), "name": s(&l["name"])})).collect())
                .unwrap_or_default();
            json!({"options": opts})
        }
        "numbers" => {
            let unit = raw.pointer("/unit/symbol").map(s).unwrap_or_default();
            let unit = if unit == "custom" { raw.pointer("/unit/custom_unit").map(s).unwrap_or_default() } else { unit };
            json!({"unit": unit, "unit_position": raw.pointer("/unit/direction").map(s).unwrap_or("left".into())})
        }
        "button" => json!({
            "label": raw.get("buttonText").map(s).unwrap_or("Ejecutar".into()),
            "color": raw.get("color").map(s).filter(|c| !c.is_empty()).unwrap_or("#4f7cff".into()),
        }),
        "progress" => {
            let cols: Vec<Uuid> = raw
                .pointer("/related_columns/columns")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter(|(_, v)| v.get("isSelected") == Some(&Value::Bool(true)))
                        .filter_map(|(k, _)| col_ids.get(k).copied())
                        .collect()
                })
                .unwrap_or_default();
            json!({"status_columns": cols})
        }
        "date" => json!({}),
        _ => json!({}),
    }
}

/// Convierte el valor crudo de monday al nuestro. `None` = celda vacía.
pub fn map_value(our_type: &str, cv: &Value, settings: &Value, users: &HashMap<String, Uuid>) -> Option<Value> {
    let text = cv.get("text").map(s).unwrap_or_default();
    let raw: Value = cv.get("value").and_then(Value::as_str).and_then(|v| serde_json::from_str(v).ok())?;
    let out = match our_type {
        "text" => {
            let t = raw.as_str().map(String::from).unwrap_or(text);
            (!t.is_empty()).then(|| json!({"text": t}))
        }
        "long_text" => {
            let t = raw.get("text").map(s).unwrap_or(text);
            (!t.is_empty()).then(|| json!({"text": t}))
        }
        "numbers" => s(&raw).parse::<f64>().ok().map(|n| json!({"number": n})),
        "status" => {
            let idx = raw.get("index").map(s)?;
            let exists = settings["labels"].as_array().is_some_and(|ls| ls.iter().any(|l| l["id"] == json!(idx)));
            exists.then(|| json!({"label": idx}))
        }
        "dropdown" => {
            let ids: Vec<String> = raw.get("ids").and_then(Value::as_array)?.iter().map(s).collect();
            (!ids.is_empty()).then(|| json!({"options": ids}))
        }
        "people" => {
            let ids: Vec<Uuid> = raw
                .get("personsAndTeams")
                .and_then(Value::as_array)?
                .iter()
                .filter(|p| p.get("kind").map(s).as_deref() == Some("person"))
                .filter_map(|p| users.get(&s(&p["id"])).copied())
                .collect();
            (!ids.is_empty()).then(|| json!({"users": ids}))
        }
        "date" => {
            let d = raw.get("date").map(s).filter(|d| !d.is_empty())?;
            let mut v = json!({"date": d});
            if let Some(t) = raw.get("time").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                v["time"] = json!(t.get(..5).unwrap_or(t));
            }
            Some(v)
        }
        "timeline" => {
            let (f, t) = (raw.get("from").map(s)?, raw.get("to").map(s)?);
            (!f.is_empty() && !t.is_empty()).then(|| json!({"from": f, "to": t}))
        }
        "checkbox" => Some(json!({"checked": s(&raw["checked"]) == "true" || raw["checked"] == json!(true)})),
        "file" => {
            let urls: Vec<&str> = text.split(", ").collect();
            let files: Vec<Value> = raw
                .get("files")
                .and_then(Value::as_array)?
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    json!({
                        "name": s(&f["name"]),
                        "monday_asset_id": s(&f["assetId"]),
                        "kind": s(&f["fileType"]),
                        "url": f.get("linkToFile").map(s).filter(|u| !u.is_empty())
                            .or_else(|| urls.get(i).map(|u| u.to_string()).filter(|u| !u.is_empty())),
                    })
                })
                .collect();
            (!files.is_empty()).then(|| json!({"files": files}))
        }
        "link" => {
            let url = raw.get("url").map(s).filter(|u| !u.is_empty())?;
            Some(json!({"url": url, "text": raw.get("text").map(s).filter(|t| !t.is_empty()).unwrap_or(url.clone())}))
        }
        "email" => {
            let e = raw.get("email").map(s).filter(|u| !u.is_empty())?;
            Some(json!({"email": e, "text": raw.get("text").map(s).filter(|t| !t.is_empty()).unwrap_or(e.clone())}))
        }
        "phone" => raw.get("phone").map(s).filter(|p| !p.is_empty()).map(|p| json!({"phone": p})),
        "time_tracking" => {
            let running = s(&raw["running"]) == "true" || raw["running"] == json!(true);
            let secs = raw.get("duration").and_then(Value::as_i64).unwrap_or(0);
            let start = raw.get("startDate").and_then(Value::as_i64);
            (running || secs > 0).then(|| json!({"running": running, "seconds": secs, "started_at": if running { start } else { None }}))
        }
        "unsupported" => (!text.is_empty()).then(|| json!({"text": text, "raw": raw})),
        _ => None,
    };
    out
}

/// Importa una instantánea completa. Cada tablero va en su propia transacción.
pub async fn import(pool: &PgPool, snap: &Snapshot, automations_seed: Option<&Value>) -> Result<Report> {
    let mut rep = Report::default();
    let mut tx = pool.begin().await?;

    // Espacios de trabajo y carpetas
    let mut ws_ids: HashMap<String, Uuid> = HashMap::new();
    for ws in &snap.workspaces {
        let (id, _) = ensure_ref(&mut tx, "workspace", &s(&ws["id"])).await?;
        sqlx::query(
            "INSERT INTO workspaces (id, name, description) VALUES ($1, $2, $3)
             ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, description = EXCLUDED.description",
        )
        .bind(id)
        .bind(s(&ws["name"]))
        .bind(ws["description"].as_str())
        .execute(&mut *tx)
        .await?;
        ws_ids.insert(s(&ws["id"]), id);
    }
    let default_ws = *ws_ids.values().next().ok_or_else(|| anyhow!("la instantánea no trae espacio de trabajo"))?;
    let mut folder_of_board: HashMap<String, Uuid> = HashMap::new();
    for (i, f) in snap.folders.iter().enumerate() {
        let (id, _) = ensure_ref(&mut tx, "folder", &s(&f["id"])).await?;
        sqlx::query(
            "INSERT INTO folders (id, workspace_id, name, position) VALUES ($1, $2, $3, $4)
             ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name",
        )
        .bind(id)
        .bind(default_ws)
        .bind(s(&f["name"]))
        .bind(i as f64)
        .execute(&mut *tx)
        .await?;
        for c in f["children"].as_array().into_iter().flatten() {
            folder_of_board.insert(s(&c["id"]), id);
        }
    }

    // Personas: sólo las que aparecen en los tableros importados.
    let mut referenced: HashSet<String> = HashSet::new();
    for b in &snap.boards {
        for k in ["owners", "subscribers"] {
            for u in b[k].as_array().into_iter().flatten() {
                referenced.insert(s(&u["id"]));
            }
        }
        for it in all_items(b) {
            referenced.insert(s(&it["creator_id"]));
            for up in it["updates"].as_array().into_iter().flatten() {
                referenced.insert(s(&up["creator_id"]));
            }
            for cv in it["column_values"].as_array().into_iter().flatten() {
                if cv["type"] == "people" {
                    if let Some(raw) = cv["value"].as_str().and_then(|v| serde_json::from_str::<Value>(v).ok()) {
                        for p in raw["personsAndTeams"].as_array().into_iter().flatten() {
                            referenced.insert(s(&p["id"]));
                        }
                    }
                }
            }
        }
    }
    if let Some(seed) = automations_seed {
        collect_seed_users(seed, &mut referenced);
    }
    let mut user_ids: HashMap<String, Uuid> = HashMap::new();
    for u in &snap.users {
        let mid = s(&u["id"]);
        if !referenced.contains(&mid) {
            continue;
        }
        let email = s(&u["email"]).to_lowercase();
        if email.is_empty() {
            continue;
        }
        let guest = u["kind"] == "guest" || u["is_guest"] == json!(true);
        let active = u["is_deleted"] != json!(true) && u["enabled"] != json!(false);
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (id, email, name, kind, active) VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (email) DO UPDATE SET name = EXCLUDED.name RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(&email)
        .bind(s(&u["name"]))
        .bind(if guest { "guest" } else { "member" })
        .bind(active)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO external_refs (source, entity, external_id, local_id) VALUES ($1, 'user', $2, $3)
             ON CONFLICT (source, entity, external_id) DO UPDATE SET local_id = EXCLUDED.local_id",
        )
        .bind(SOURCE)
        .bind(&mid)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        user_ids.insert(mid, id);
        rep.users += 1;
    }
    tx.commit().await?;

    // Tableros de subelementos: se detectan por la columna "subtasks" del tablero padre.
    let mut parent_of_sub: HashMap<String, String> = HashMap::new();
    for b in &snap.boards {
        for c in b["columns"].as_array().into_iter().flatten() {
            if c["type"] == "subtasks" {
                let st: Value = c["settings_str"].as_str().and_then(|x| serde_json::from_str(x).ok()).unwrap_or_default();
                for sid in st["boardIds"].as_array().into_iter().flatten() {
                    parent_of_sub.insert(s(sid), s(&b["id"]));
                }
            }
        }
    }
    // Primero los principales, luego los de subelementos (necesitan al padre).
    let mut ordered: Vec<&Value> = snap.boards.iter().filter(|b| !parent_of_sub.contains_key(&s(&b["id"]))).collect();
    ordered.extend(snap.boards.iter().filter(|b| parent_of_sub.contains_key(&s(&b["id"]))));
    // Tableros "Subelementos de …" huérfanos (su padre ya no existe) no se importan.
    let mut item_parent: HashMap<String, String> = HashMap::new();
    for b in &snap.boards {
        for it in b["items_page"]["items"].as_array().into_iter().flatten() {
            for sub in it["subitems"].as_array().into_iter().flatten() {
                item_parent.insert(s(&sub["id"]), s(&it["id"]));
            }
        }
    }

    for (bi, b) in ordered.into_iter().enumerate() {
        let mid = s(&b["id"]);
        let parent = parent_of_sub.get(&mid);
        let is_orphan_sub = parent.is_none() && b["board_kind"] != "private" && s(&b["name"]).starts_with("Subelementos de ")
            && b["items_page"]["items"].as_array().is_none_or(|a| a.is_empty());
        if is_orphan_sub {
            rep.warnings.push(format!("se omitió «{}»: tablero de subelementos sin tablero padre", s(&b["name"])));
            continue;
        }
        let mut tx = pool.begin().await?;
        import_board(&mut tx, b, bi, &ws_ids, default_ws, &folder_of_board, parent, &user_ids, &item_parent, &mut rep).await
            .with_context(|| format!("importando tablero {}", s(&b["name"])))?;
        tx.commit().await?;
    }

    if let Some(seed) = automations_seed {
        let mut tx = pool.begin().await?;
        import_automations(&mut tx, seed, &user_ids, &mut rep).await?;
        tx.commit().await?;
    }
    Ok(rep)
}

fn all_items(b: &Value) -> Vec<&Value> {
    let mut out = vec![];
    for it in b["items_page"]["items"].as_array().into_iter().flatten() {
        out.push(it);
        for sub in it["subitems"].as_array().into_iter().flatten() {
            out.push(sub);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
async fn import_board(
    tx: &mut Transaction<'_, Postgres>,
    b: &Value,
    position: usize,
    ws_ids: &HashMap<String, Uuid>,
    default_ws: Uuid,
    folder_of_board: &HashMap<String, Uuid>,
    parent_mid: Option<&String>,
    users: &HashMap<String, Uuid>,
    item_parent: &HashMap<String, String>,
    rep: &mut Report,
) -> Result<()> {
    let mid = s(&b["id"]);
    let (board_id, _) = ensure_ref(tx, "board", &mid).await?;
    let ws = ws_ids.get(&s(&b["workspace_id"])).copied().unwrap_or(default_ws);
    let parent_id = match parent_mid {
        Some(p) => ref_id(tx, "board", p).await?,
        None => None,
    };
    let kind = if parent_id.is_some() { "subitems" } else { "main" };
    let visibility = if b["board_kind"] == "private" { "private" } else { "everyone" };
    sqlx::query(
        "INSERT INTO boards (id, workspace_id, folder_id, name, description, kind, parent_board_id, visibility, position)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, description = EXCLUDED.description,
            folder_id = EXCLUDED.folder_id, visibility = EXCLUDED.visibility, updated_at = now()",
    )
    .bind(board_id)
    .bind(ws)
    .bind(if parent_id.is_some() { None } else { folder_of_board.get(&mid).copied() })
    .bind(s(&b["name"]))
    .bind(b["description"].as_str().filter(|d| !d.is_empty()))
    .bind(kind)
    .bind(parent_id)
    .bind(visibility)
    .bind(position as f64)
    .execute(&mut **tx)
    .await?;
    rep.boards += 1;

    // Miembros
    let owners: HashSet<String> = b["owners"].as_array().into_iter().flatten().map(|u| s(&u["id"])).collect();
    for u in b["subscribers"].as_array().into_iter().flatten().chain(b["owners"].as_array().into_iter().flatten()) {
        if let Some(uid) = users.get(&s(&u["id"])) {
            let role = if owners.contains(&s(&u["id"])) { "owner" } else { "editor" };
            sqlx::query(
                "INSERT INTO board_members (board_id, user_id, role) VALUES ($1, $2, $3)
                 ON CONFLICT (board_id, user_id) DO UPDATE SET role = EXCLUDED.role",
            )
            .bind(board_id)
            .bind(uid)
            .bind(role)
            .execute(&mut **tx)
            .await?;
        }
    }

    // Grupos (sus ids sólo son únicos dentro del tablero)
    let mut group_ids: HashMap<String, Uuid> = HashMap::new();
    for g in b["groups"].as_array().into_iter().flatten() {
        let (gid, _) = ensure_ref(tx, "group", &format!("{mid}:{}", s(&g["id"]))).await?;
        let pos: f64 = s(&g["position"]).parse().unwrap_or(0.0);
        sqlx::query(
            "INSERT INTO groups (id, board_id, name, color, position, archived) VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, color = EXCLUDED.color,
                position = EXCLUDED.position, archived = EXCLUDED.archived",
        )
        .bind(gid)
        .bind(board_id)
        .bind(s(&g["title"]))
        .bind(g["color"].as_str().unwrap_or("#4f7cff"))
        .bind(pos)
        .bind(g["archived"] == json!(true))
        .execute(&mut **tx)
        .await?;
        group_ids.insert(s(&g["id"]), gid);
        rep.groups += 1;
    }

    // Columnas: primero se reservan ids (la de progreso referencia a otras).
    let cols: Vec<&Value> = b["columns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["type"] != "name" && c["type"] != "subtasks")
        .collect();
    let mut col_ids: HashMap<String, Uuid> = HashMap::new();
    for c in &cols {
        let (cid, _) = ensure_ref(tx, "column", &format!("{mid}:{}", s(&c["id"]))).await?;
        col_ids.insert(s(&c["id"]), cid);
    }
    let mut col_meta: HashMap<String, (Uuid, &'static str, Value)> = HashMap::new();
    for (i, c) in cols.iter().enumerate() {
        let t = map_column_type(c["type"].as_str().unwrap_or_default());
        if t == "unsupported" {
            rep.warnings.push(format!("«{}» / «{}»: tipo {} se guardó como texto", s(&b["name"]), s(&c["title"]), s(&c["type"])));
        }
        let raw: Value = c["settings_str"].as_str().and_then(|x| serde_json::from_str(x).ok()).unwrap_or_default();
        let settings = map_settings(t, &raw, &col_ids);
        let cid = col_ids[&s(&c["id"])];
        sqlx::query(
            "INSERT INTO columns (id, board_id, title, type, settings, position, width, archived)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (id) DO UPDATE SET title = EXCLUDED.title, type = EXCLUDED.type,
                settings = EXCLUDED.settings, position = EXCLUDED.position, archived = EXCLUDED.archived",
        )
        .bind(cid)
        .bind(board_id)
        .bind(s(&c["title"]))
        .bind(t)
        .bind(SqlJson(&settings))
        .bind(i as f64)
        .bind(c["width"].as_i64().map(|w| w as i32))
        .bind(c["archived"] == json!(true))
        .execute(&mut **tx)
        .await?;
        col_meta.insert(s(&c["id"]), (cid, t, settings));
        rep.columns += 1;
    }

    // Elementos, ordenados por fecha de creación para asignar folios.
    let mut items: Vec<&Value> = b["items_page"]["items"].as_array().into_iter().flatten().collect();
    items.sort_by_key(|it| ts(&it["created_at"]));
    for (seq, it) in items.iter().enumerate() {
        let imid = s(&it["id"]);
        let (iid, _) = ensure_ref(tx, "item", &imid).await?;
        let parent_item = match item_parent.get(&imid) {
            Some(p) => ref_id(tx, "item", p).await?,
            None => None,
        };
        let group = if parent_item.is_some() { None } else { group_ids.get(&s(&it["group"]["id"])).copied() };
        sqlx::query(
            "INSERT INTO items (id, board_id, group_id, parent_item_id, name, position, seq, created_by, archived, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, group_id = EXCLUDED.group_id,
                parent_item_id = EXCLUDED.parent_item_id, archived = EXCLUDED.archived, updated_at = EXCLUDED.updated_at",
        )
        .bind(iid)
        .bind(board_id)
        .bind(group)
        .bind(parent_item)
        .bind(s(&it["name"]))
        .bind(seq as f64)
        .bind(seq as i64 + 1)
        .bind(users.get(&s(&it["creator_id"])).copied())
        .bind(it["state"].as_str().is_some_and(|st| st != "active"))
        .bind(ts(&it["created_at"]).unwrap_or_else(Utc::now))
        .bind(ts(&it["updated_at"]).unwrap_or_else(Utc::now))
        .execute(&mut **tx)
        .await?;
        if parent_item.is_some() { rep.subitems += 1 } else { rep.items += 1 }

        for cv in it["column_values"].as_array().into_iter().flatten() {
            let Some((cid, t, settings)) = col_meta.get(&s(&cv["id"])) else { continue };
            match map_value(t, cv, settings, users) {
                Some(v) => {
                    sqlx::query(
                        "INSERT INTO item_values (item_id, column_id, value) VALUES ($1, $2, $3)
                         ON CONFLICT (item_id, column_id) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
                    )
                    .bind(iid)
                    .bind(cid)
                    .bind(SqlJson(v))
                    .execute(&mut **tx)
                    .await?;
                    rep.values += 1;
                }
                None => {
                    sqlx::query("DELETE FROM item_values WHERE item_id = $1 AND column_id = $2")
                        .bind(iid)
                        .bind(cid)
                        .execute(&mut **tx)
                        .await?;
                }
            }
        }

        for up in it["updates"].as_array().into_iter().flatten() {
            let (uid, _) = ensure_ref(tx, "update", &s(&up["id"])).await?;
            sqlx::query(
                "INSERT INTO updates (id, item_id, author_id, author_name, body, created_at) VALUES ($1, $2, $3, $4, $5, $6)
                 ON CONFLICT (id) DO UPDATE SET body = EXCLUDED.body",
            )
            .bind(uid)
            .bind(iid)
            .bind(users.get(&s(&up["creator_id"])).copied())
            .bind(up["creator"]["name"].as_str())
            .bind(s(&up["text_body"]))
            .bind(ts(&up["created_at"]).unwrap_or_else(Utc::now))
            .execute(&mut **tx)
            .await?;
            rep.updates += 1;
        }
    }
    Ok(())
}

fn collect_seed_users(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::String(x) => {
            if let Some(id) = x.strip_prefix("@user:") {
                out.insert(id.to_string());
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect_seed_users(x, out)),
        Value::Object(o) => o.values().for_each(|x| collect_seed_users(x, out)),
        _ => {}
    }
}

/// Sustituye referencias `@column:<id>`, `@group:<id>` y `@user:<id>` (ids de monday) por ids locales.
fn resolve<'a>(
    v: &'a Value,
    board_mid: &'a str,
    refs: &'a HashMap<(String, String), Uuid>,
    users: &'a HashMap<String, Uuid>,
) -> Result<Value> {
    Ok(match v {
        Value::String(x) => {
            let lookup = |entity: &str, id: &str| {
                refs.get(&(entity.to_string(), format!("{board_mid}:{id}")))
                    .map(|u| Value::String(u.to_string()))
                    .ok_or_else(|| anyhow!("referencia {x} no encontrada"))
            };
            if let Some(id) = x.strip_prefix("@column:") {
                lookup("column", id)?
            } else if let Some(id) = x.strip_prefix("@group:") {
                lookup("group", id)?
            } else if let Some(id) = x.strip_prefix("@user:") {
                users.get(id).map(|u| Value::String(u.to_string())).ok_or_else(|| anyhow!("usuario {id} no encontrado"))?
            } else {
                v.clone()
            }
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| resolve(x, board_mid, refs, users)).collect::<Result<_>>()?),
        Value::Object(o) => {
            let mut m = Map::new();
            for (k, x) in o {
                // Las claves también pueden ser referencias (valores iniciales por columna)
                let key = match resolve(&Value::String(k.clone()), board_mid, refs, users)? {
                    Value::String(s) => s,
                    _ => k.clone(),
                };
                m.insert(key, resolve(x, board_mid, refs, users)?);
            }
            Value::Object(m)
        }
        _ => v.clone(),
    })
}

/// Crea las automatizaciones descritas en el archivo semilla (ver `seeds/it-automations.json`).
async fn import_automations(
    tx: &mut Transaction<'_, Postgres>,
    seed: &Value,
    users: &HashMap<String, Uuid>,
    rep: &mut Report,
) -> Result<()> {
    let refs: HashMap<(String, String), Uuid> = sqlx::query_as::<_, (String, String, Uuid)>(
        "SELECT entity, external_id, local_id FROM external_refs WHERE source = $1 AND entity IN ('column', 'group')",
    )
    .bind(SOURCE)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .map(|(e, x, l)| ((e, x), l))
    .collect();
    for a in seed["automations"].as_array().into_iter().flatten() {
        let board_mid = s(&a["board"]);
        let Some(board_id) = ref_id(tx, "board", &board_mid).await? else {
            rep.warnings.push(format!("automatización «{}»: tablero {board_mid} no importado", s(&a["name"])));
            continue;
        };
        let trigger: Trigger = serde_json::from_value(resolve(&a["trigger"], &board_mid, &refs, users)?)
            .with_context(|| format!("disparador inválido en «{}»", s(&a["name"])))?;
        let actions: Vec<Action> = serde_json::from_value(resolve(&a["actions"], &board_mid, &refs, users)?)
            .with_context(|| format!("acciones inválidas en «{}»", s(&a["name"])))?;
        let (aid, _) = ensure_ref(tx, "automation", &format!("{board_mid}:{}", s(&a["name"]))).await?;
        sqlx::query(
            "INSERT INTO automations (id, board_id, name, trigger, actions, active) VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (id) DO UPDATE SET trigger = EXCLUDED.trigger, actions = EXCLUDED.actions",
        )
        .bind(aid)
        .bind(board_id)
        .bind(s(&a["name"]))
        .bind(SqlJson(trigger))
        .bind(SqlJson(actions))
        .bind(a["active"] != json!(false))
        .execute(&mut **tx)
        .await?;
        rep.automations += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_settings_keep_order_and_skip_blank() {
        let raw = json!({"labels": {"0": "Trabajando", "1": "Cerrado", "5": ""},
            "labels_colors": {"0": {"color": "#9d50dd"}, "1": {"color": "#00c875"}},
            "labels_positions_v2": {"0": 1, "1": 0}, "done_colors": [1]});
        let st = map_settings("status", &raw, &HashMap::new());
        let labels = st["labels"].as_array().unwrap();
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0]["name"], "Cerrado");
        assert_eq!(labels[0]["done"], true);
    }

    #[test]
    fn values_convert() {
        let users = HashMap::from([("90285589".to_string(), Uuid::nil())]);
        let st = json!({"labels": [{"id": "6", "name": "Nuevo"}]});
        let cv = |v: &str| json!({"value": v, "text": ""});
        assert_eq!(map_value("status", &cv(r#"{"index":6}"#), &st, &users), Some(json!({"label": "6"})));
        assert_eq!(map_value("status", &cv(r#"{"index":9}"#), &st, &users), None);
        assert_eq!(map_value("text", &cv(r#""hola""#), &st, &users), Some(json!({"text": "hola"})));
        assert_eq!(
            map_value("people", &cv(r#"{"personsAndTeams":[{"id":90285589,"kind":"person"}]}"#), &st, &users),
            Some(json!({"users": [Uuid::nil()]}))
        );
        assert_eq!(
            map_value("time_tracking", &cv(r#"{"running":"true","duration":30,"startDate":100}"#), &st, &users),
            Some(json!({"running": true, "seconds": 30, "started_at": 100}))
        );
        assert_eq!(map_value("text", &json!({"value": null, "text": ""}), &st, &users), None);
    }
}
