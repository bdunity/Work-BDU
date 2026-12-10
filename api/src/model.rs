//! Tipos del dominio: espacios de trabajo, tableros, grupos, columnas y elementos.
//!
//! Los valores de cada celda se guardan como JSON. El formato de cada tipo de
//! columna está documentado en `ColumnType` y se valida en `validate_value`.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::error::{ApiError, bad};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct User {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    /// `member` (empleado) o `guest` (cliente/externo)
    pub kind: String,
    pub photo_url: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct Workspace {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub position: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct Folder {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub position: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct Board {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub folder_id: Option<Uuid>,
    pub name: String,
    pub description: Option<String>,
    /// `main` o `subitems`
    pub kind: String,
    pub parent_board_id: Option<Uuid>,
    /// `everyone` o `private`
    pub visibility: String,
    pub position: f64,
    pub archived: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct Group {
    pub id: Uuid,
    pub board_id: Uuid,
    pub name: String,
    pub color: String,
    pub position: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct Column {
    pub id: Uuid,
    pub board_id: Uuid,
    pub title: String,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub column_type: String,
    #[schema(value_type = serde_json::Value)]
    pub settings: sqlx::types::Json<Value>,
    pub position: f64,
    pub width: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct ItemRow {
    pub id: Uuid,
    pub board_id: Uuid,
    pub group_id: Option<Uuid>,
    pub parent_item_id: Option<Uuid>,
    pub name: String,
    pub position: f64,
    pub seq: Option<i64>,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Un elemento (fila) con sus valores por columna.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Item {
    #[serde(flatten)]
    pub row: ItemRow,
    /// Valores por id de columna. El formato depende del tipo de columna.
    #[schema(value_type = HashMap<String, serde_json::Value>)]
    pub values: HashMap<Uuid, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct Update {
    pub id: Uuid,
    pub item_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub author_id: Option<Uuid>,
    pub author_name: Option<String>,
    pub body: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct Notification {
    pub id: Uuid,
    pub user_id: Uuid,
    pub item_id: Option<Uuid>,
    pub message: String,
    pub read: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
pub struct Activity {
    pub id: i64,
    pub board_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub actor_id: Option<Uuid>,
    pub action: String,
    #[schema(value_type = serde_json::Value)]
    pub data: sqlx::types::Json<Value>,
    pub created_at: DateTime<Utc>,
}

/// Tipos de columna soportados y el formato JSON de su valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ColumnType {
    /// `{"text": "..."}`
    Text,
    /// `{"text": "..."}`
    LongText,
    /// `{"number": 12.5}`; settings `{"unit": "$", "unit_position": "left"}`
    Numbers,
    /// `{"label": "<id de etiqueta>"}`; settings `{"labels": [{"id","name","color","done"}]}`
    Status,
    /// `{"options": ["<id>", ...]}`; settings `{"options": [{"id","name"}]}`
    Dropdown,
    /// `{"users": ["<uuid>", ...]}`
    People,
    /// `{"date": "2026-12-10", "time": "13:00"}` (time opcional)
    Date,
    /// `{"from": "2026-12-01", "to": "2026-12-15"}`
    Timeline,
    /// `{"checked": true}`
    Checkbox,
    /// `{"files": [{"id","name","url","size"}]}`
    File,
    /// `{"url": "...", "text": "..."}`
    Link,
    /// `{"email": "...", "text": "..."}`
    Email,
    /// `{"phone": "..."}`
    Phone,
    /// `{"running": bool, "started_at": epoch_s | null, "seconds": n}`
    TimeTracking,
    /// Sin valor: al pulsarlo dispara automatizaciones. settings `{"label","color"}`
    Button,
    /// Calculadas, sin valor guardado
    CreationLog,
    LastUpdated,
    ItemId,
    Progress,
    /// Columna de origen que aún no soportamos; guarda `{"text": "...", "raw": ...}`
    Unsupported,
}

impl ColumnType {
    pub fn parse(s: &str) -> Result<Self, ApiError> {
        serde_json::from_value(Value::String(s.to_string()))
            .map_err(|_| bad(format!("tipo de columna desconocido: {s}")))
    }

    pub fn is_computed(self) -> bool {
        matches!(
            self,
            ColumnType::CreationLog
                | ColumnType::LastUpdated
                | ColumnType::ItemId
                | ColumnType::Progress
                | ColumnType::Button
        )
    }

    pub fn default_settings(self) -> Value {
        match self {
            ColumnType::Status => json!({"labels": [
                {"id": "new", "name": "Nuevo", "color": "#4f7cff", "done": false},
                {"id": "working", "name": "En proceso", "color": "#f2a93b", "done": false},
                {"id": "stuck", "name": "Detenido", "color": "#e5484d", "done": false},
                {"id": "done", "name": "Listo", "color": "#2fb67c", "done": true}
            ]}),
            ColumnType::Dropdown => json!({"options": []}),
            ColumnType::Button => json!({"label": "Ejecutar", "color": "#4f7cff"}),
            _ => json!({}),
        }
    }
}

fn str_field<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

/// Valida (y normaliza) el valor de una celda según el tipo y la configuración de la columna.
/// `Value::Null` significa "vaciar la celda" y siempre es válido.
pub fn validate_value(col: &Column, value: &Value) -> Result<Value, ApiError> {
    if value.is_null() {
        return Ok(Value::Null);
    }
    let t = ColumnType::parse(&col.column_type)?;
    let settings = &col.settings.0;
    let err = |m: &str| bad(format!("valor inválido para la columna «{}»: {m}", col.title));
    match t {
        ColumnType::Text | ColumnType::LongText => {
            let text = str_field(value, "text").ok_or_else(|| err("se esperaba {\"text\"}"))?;
            Ok(json!({"text": text}))
        }
        ColumnType::Numbers => {
            let n = value
                .get("number")
                .and_then(Value::as_f64)
                .ok_or_else(|| err("se esperaba {\"number\"}"))?;
            Ok(json!({"number": n}))
        }
        ColumnType::Status => {
            let label = str_field(value, "label").ok_or_else(|| err("se esperaba {\"label\"}"))?;
            let exists = settings
                .get("labels")
                .and_then(Value::as_array)
                .is_some_and(|ls| ls.iter().any(|l| str_field(l, "id") == Some(label)));
            if !exists {
                return Err(err("la etiqueta no existe"));
            }
            Ok(json!({"label": label}))
        }
        ColumnType::Dropdown => {
            let opts = value
                .get("options")
                .and_then(Value::as_array)
                .ok_or_else(|| err("se esperaba {\"options\": []}"))?;
            let valid: Vec<&str> = settings
                .get("options")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|o| str_field(o, "id")).collect())
                .unwrap_or_default();
            let mut out = vec![];
            for o in opts {
                let id = o.as_str().ok_or_else(|| err("opción inválida"))?;
                if !valid.contains(&id) {
                    return Err(err("la opción no existe"));
                }
                out.push(id.to_string());
            }
            Ok(json!({"options": out}))
        }
        ColumnType::People => {
            let users = value
                .get("users")
                .and_then(Value::as_array)
                .ok_or_else(|| err("se esperaba {\"users\": []}"))?;
            let mut out = vec![];
            for u in users {
                let id: Uuid = u
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| err("id de usuario inválido"))?;
                out.push(id);
            }
            Ok(json!({"users": out}))
        }
        ColumnType::Date => {
            let d = str_field(value, "date").ok_or_else(|| err("se esperaba {\"date\"}"))?;
            NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| err("fecha inválida (AAAA-MM-DD)"))?;
            let mut out = json!({"date": d});
            if let Some(t) = str_field(value, "time") {
                out["time"] = json!(t);
            }
            Ok(out)
        }
        ColumnType::Timeline => {
            let from = str_field(value, "from").ok_or_else(|| err("se esperaba {\"from\",\"to\"}"))?;
            let to = str_field(value, "to").ok_or_else(|| err("se esperaba {\"from\",\"to\"}"))?;
            let f = NaiveDate::parse_from_str(from, "%Y-%m-%d").map_err(|_| err("fecha inválida"))?;
            let t = NaiveDate::parse_from_str(to, "%Y-%m-%d").map_err(|_| err("fecha inválida"))?;
            if t < f {
                return Err(err("la fecha final es anterior a la inicial"));
            }
            Ok(json!({"from": from, "to": to}))
        }
        ColumnType::Checkbox => {
            let c = value
                .get("checked")
                .and_then(Value::as_bool)
                .ok_or_else(|| err("se esperaba {\"checked\"}"))?;
            Ok(json!({"checked": c}))
        }
        ColumnType::File => {
            value
                .get("files")
                .and_then(Value::as_array)
                .ok_or_else(|| err("se esperaba {\"files\": []}"))?;
            Ok(value.clone())
        }
        ColumnType::Link => {
            let url = str_field(value, "url").ok_or_else(|| err("se esperaba {\"url\"}"))?;
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err(err("la liga debe empezar con http:// o https://"));
            }
            Ok(json!({"url": url, "text": str_field(value, "text").unwrap_or(url)}))
        }
        ColumnType::Email => {
            let email = str_field(value, "email").ok_or_else(|| err("se esperaba {\"email\"}"))?;
            if !email.contains('@') {
                return Err(err("correo inválido"));
            }
            Ok(json!({"email": email, "text": str_field(value, "text").unwrap_or(email)}))
        }
        ColumnType::Phone => {
            let p = str_field(value, "phone").ok_or_else(|| err("se esperaba {\"phone\"}"))?;
            Ok(json!({"phone": p}))
        }
        ColumnType::TimeTracking => {
            let running = value.get("running").and_then(Value::as_bool).unwrap_or(false);
            let seconds = value.get("seconds").and_then(Value::as_i64).unwrap_or(0).max(0);
            let started_at = value.get("started_at").and_then(Value::as_i64);
            Ok(json!({"running": running, "seconds": seconds, "started_at": started_at}))
        }
        ColumnType::Unsupported => Ok(value.clone()),
        ColumnType::Button
        | ColumnType::CreationLog
        | ColumnType::LastUpdated
        | ColumnType::ItemId
        | ColumnType::Progress => Err(err("esta columna es calculada y no acepta valores")),
    }
}

/// Texto legible de un valor (para notificaciones, búsqueda y exportaciones).
pub fn display_text(col: &Column, value: &Value, users: &HashMap<Uuid, String>) -> String {
    let settings = &col.settings.0;
    match col.column_type.as_str() {
        "status" => {
            let id = str_field(value, "label").unwrap_or_default();
            settings
                .get("labels")
                .and_then(Value::as_array)
                .and_then(|ls| ls.iter().find(|l| str_field(l, "id") == Some(id)))
                .and_then(|l| str_field(l, "name"))
                .unwrap_or_default()
                .to_string()
        }
        "dropdown" => {
            let opts = settings.get("options").and_then(Value::as_array);
            value
                .get("options")
                .and_then(Value::as_array)
                .map(|ids| {
                    ids.iter()
                        .filter_map(|id| {
                            opts.and_then(|o| o.iter().find(|x| x.get("id") == Some(id)))
                                .and_then(|x| str_field(x, "name"))
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default()
        }
        "people" => value
            .get("users")
            .and_then(Value::as_array)
            .map(|us| {
                us.iter()
                    .filter_map(|u| u.as_str().and_then(|s| s.parse::<Uuid>().ok()))
                    .filter_map(|u| users.get(&u).cloned())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default(),
        "numbers" => value.get("number").map(|n| n.to_string()).unwrap_or_default(),
        "date" => str_field(value, "date").unwrap_or_default().to_string(),
        "timeline" => format!(
            "{} – {}",
            str_field(value, "from").unwrap_or_default(),
            str_field(value, "to").unwrap_or_default()
        ),
        "checkbox" => if value.get("checked") == Some(&Value::Bool(true)) { "Sí" } else { "No" }.into(),
        "link" | "email" | "text" | "long_text" | "unsupported" => {
            str_field(value, "text").unwrap_or_default().to_string()
        }
        "phone" => str_field(value, "phone").unwrap_or_default().to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(t: &str, settings: Value) -> Column {
        Column {
            id: Uuid::new_v4(),
            board_id: Uuid::new_v4(),
            title: "Prueba".into(),
            column_type: t.into(),
            settings: sqlx::types::Json(settings),
            position: 0.0,
            width: None,
        }
    }

    #[test]
    fn status_requires_existing_label() {
        let c = col("status", ColumnType::Status.default_settings());
        assert!(validate_value(&c, &json!({"label": "done"})).is_ok());
        assert!(validate_value(&c, &json!({"label": "nope"})).is_err());
    }

    #[test]
    fn timeline_order() {
        let c = col("timeline", json!({}));
        assert!(validate_value(&c, &json!({"from": "2026-01-01", "to": "2026-01-05"})).is_ok());
        assert!(validate_value(&c, &json!({"from": "2026-01-05", "to": "2026-01-01"})).is_err());
    }

    #[test]
    fn computed_columns_reject_values() {
        let c = col("creation_log", json!({}));
        assert!(validate_value(&c, &json!({"x": 1})).is_err());
        assert!(validate_value(&c, &Value::Null).is_ok());
    }

    #[test]
    fn display_status_name() {
        let c = col("status", ColumnType::Status.default_settings());
        assert_eq!(display_text(&c, &json!({"label": "done"}), &HashMap::new()), "Listo");
    }
}
