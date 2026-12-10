//! Automatizaciones por tablero: "cuando pase X, haz Y".
//!
//! Se ejecutan dentro de la misma transacción que el cambio que las dispara,
//! así que si algo falla no queda nada a medias. Una automatización puede
//! disparar otra (p. ej. cambiar un estado mueve el elemento de grupo); para
//! evitar ciclos la cadena se corta a los `MAX_DEPTH` niveles.
//!
//! Las automatizaciones programadas (`schedule`) se guardan pero las ejecuta
//! el programador (EventBridge) que llegará en la siguiente entrega.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction, types::Json as SqlJson};
use std::collections::HashMap;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    error::{ApiResult, bad},
    model::{Column, display_text, validate_value},
    routes::{items::write_value, log_activity},
};

const MAX_DEPTH: u8 = 3;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Condition {
    pub column_id: Uuid,
    /// Id de etiqueta de estado que debe tener el elemento
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    /// Al crear un elemento (opcionalmente sólo si un estado tiene cierta etiqueta)
    ItemCreated {
        #[serde(default)]
        when: Option<Condition>,
    },
    /// Al cambiar un estado (opcionalmente a una etiqueta concreta)
    StatusChanged { column_id: Uuid, to: Option<String> },
    /// Al pulsar una columna de botón
    ButtonPressed { column_id: Uuid },
    /// Programada. `every`: daily | weekly | monthly
    Schedule {
        every: String,
        day: Option<u32>,
        hour: Option<f32>,
        timezone: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Fija el valor de una columna (mismo formato que `PUT /items/{id}/values/{column_id}`)
    SetValue {
        column_id: Uuid,
        #[schema(value_type = serde_json::Value)]
        value: Value,
    },
    MoveToGroup { group_id: Uuid },
    /// Asigna personas en una columna de personas
    Assign {
        column_id: Uuid,
        users: Vec<Uuid>,
        #[serde(default)]
        replace: bool,
    },
    StartTimer { column_id: Uuid },
    StopTimer { column_id: Uuid },
    /// Notifica a usuarios concretos y/o a las personas de una columna.
    /// En el mensaje, `{nombre}` es el nombre del elemento y `{Título de columna}` su valor.
    Notify {
        #[serde(default)]
        users: Vec<Uuid>,
        people_column_id: Option<Uuid>,
        message: String,
    },
    /// Crea un elemento nuevo en el mismo tablero (útil con `schedule`)
    CreateItem {
        group_id: Option<Uuid>,
        name: String,
        #[serde(default)]
        #[schema(value_type = HashMap<String, serde_json::Value>)]
        values: HashMap<Uuid, Value>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Automation {
    pub id: Uuid,
    pub board_id: Uuid,
    pub name: String,
    pub trigger: Trigger,
    pub actions: Vec<Action>,
    pub active: bool,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AutomationInput {
    pub name: String,
    pub trigger: Trigger,
    pub actions: Vec<Action>,
    pub active: Option<bool>,
}

#[derive(Debug, Clone)]
pub enum Event {
    ItemCreated,
    StatusChanged { column_id: Uuid, label: String },
    ButtonPressed { column_id: Uuid },
}

type Row = (Uuid, Uuid, String, SqlJson<Trigger>, SqlJson<Vec<Action>>, bool);

fn from_row((id, board_id, name, t, a, active): Row) -> Automation {
    Automation { id, board_id, name, trigger: t.0, actions: a.0, active }
}

pub async fn list(pool: &PgPool, board_id: Uuid) -> ApiResult<Vec<Automation>> {
    Ok(sqlx::query_as::<_, Row>(
        "SELECT id, board_id, name, trigger, actions, active FROM automations WHERE board_id = $1 ORDER BY created_at",
    )
    .bind(board_id)
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(from_row)
    .collect())
}

pub async fn create(exec: impl sqlx::PgExecutor<'_>, board_id: Uuid, a: AutomationInput) -> ApiResult<Automation> {
    if a.actions.is_empty() {
        return Err(bad("la automatización necesita al menos una acción"));
    }
    let row = sqlx::query_as::<_, Row>(
        "INSERT INTO automations (id, board_id, name, trigger, actions, active) VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, board_id, name, trigger, actions, active",
    )
    .bind(Uuid::new_v4())
    .bind(board_id)
    .bind(a.name)
    .bind(SqlJson(a.trigger))
    .bind(SqlJson(a.actions))
    .bind(a.active.unwrap_or(true))
    .fetch_one(exec)
    .await?;
    Ok(from_row(row))
}

async fn current_value(tx: &mut Transaction<'_, Postgres>, item: Uuid, col: Uuid) -> ApiResult<Option<Value>> {
    Ok(sqlx::query_scalar::<_, SqlJson<Value>>("SELECT value FROM item_values WHERE item_id = $1 AND column_id = $2")
        .bind(item)
        .bind(col)
        .fetch_optional(&mut **tx)
        .await?
        .map(|v| v.0))
}

async fn matches(tx: &mut Transaction<'_, Postgres>, item: Uuid, t: &Trigger, ev: &Event) -> ApiResult<bool> {
    Ok(match (t, ev) {
        (Trigger::ItemCreated { when: None }, Event::ItemCreated) => true,
        (Trigger::ItemCreated { when: Some(c) }, Event::ItemCreated) => {
            current_value(tx, item, c.column_id).await?.and_then(|v| v.get("label").cloned())
                == Some(Value::String(c.label.clone()))
        }
        (Trigger::StatusChanged { column_id, to }, Event::StatusChanged { column_id: c, label }) => {
            column_id == c && to.as_ref().is_none_or(|t| t == label)
        }
        (Trigger::ButtonPressed { column_id }, Event::ButtonPressed { column_id: c }) => column_id == c,
        _ => false,
    })
}

/// Ejecuta las automatizaciones del tablero que correspondan al evento.
pub async fn fire(
    tx: &mut Transaction<'_, Postgres>,
    board_id: Uuid,
    item_id: Uuid,
    event: Event,
    actor: Option<Uuid>,
    depth: u8,
) -> ApiResult<()> {
    if depth >= MAX_DEPTH {
        tracing::warn!(%board_id, %item_id, "cadena de automatizaciones demasiado larga; se detiene");
        return Ok(());
    }
    let autos: Vec<Automation> = sqlx::query_as::<_, Row>(
        "SELECT id, board_id, name, trigger, actions, active FROM automations
         WHERE board_id = $1 AND active ORDER BY created_at",
    )
    .bind(board_id)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .map(from_row)
    .collect();

    for a in autos {
        if !matches(tx, item_id, &a.trigger, &event).await? {
            continue;
        }
        for action in &a.actions {
            run_action(tx, board_id, item_id, action, actor, depth).await?;
        }
        log_activity(&mut **tx, board_id, Some(item_id), None, "automation_ran", json!({"automation": a.name, "id": a.id}))
            .await?;
    }
    Ok(())
}

async fn column(tx: &mut Transaction<'_, Postgres>, board_id: Uuid, col: Uuid) -> ApiResult<Column> {
    sqlx::query_as::<_, Column>(
        "SELECT id, board_id, title, type, settings, position, width FROM columns WHERE id = $1 AND board_id = $2",
    )
    .bind(col)
    .bind(board_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| bad("una automatización apunta a una columna que ya no existe"))
}

// Las automatizaciones se ejecutan como "sistema": el autor del cambio queda registrado
// en la bitácora, pero los valores se escriben a nombre de quien disparó la regla.
async fn run_action(
    tx: &mut Transaction<'_, Postgres>,
    board_id: Uuid,
    item_id: Uuid,
    action: &Action,
    actor: Option<Uuid>,
    depth: u8,
) -> ApiResult<()> {
    let writer = match actor {
        Some(a) => a,
        None => system_user(tx).await?,
    };
    match action {
        Action::SetValue { column_id, value } => {
            let col = column(tx, board_id, *column_id).await?;
            let v = validate_value(&col, value)?;
            write_value(tx, item_id, *column_id, v.clone(), writer).await?;
            if col.column_type == "status" {
                if let Some(label) = v.get("label").and_then(Value::as_str) {
                    let ev = Event::StatusChanged { column_id: *column_id, label: label.into() };
                    Box::pin(fire(tx, board_id, item_id, ev, actor, depth + 1)).await?;
                }
            }
        }
        Action::MoveToGroup { group_id } => {
            sqlx::query("UPDATE items SET group_id = $2, updated_at = now() WHERE id = $1 AND board_id = $3")
                .bind(item_id)
                .bind(group_id)
                .bind(board_id)
                .execute(&mut **tx)
                .await?;
        }
        Action::Assign { column_id, users, replace } => {
            let mut list: Vec<Uuid> = if *replace {
                vec![]
            } else {
                current_value(tx, item_id, *column_id)
                    .await?
                    .and_then(|v| v.get("users").cloned())
                    .and_then(|u| serde_json::from_value(u).ok())
                    .unwrap_or_default()
            };
            for u in users {
                if !list.contains(u) {
                    list.push(*u);
                }
            }
            write_value(tx, item_id, *column_id, json!({"users": list}), writer).await?;
        }
        Action::StartTimer { column_id } | Action::StopTimer { column_id } => {
            let start = matches!(action, Action::StartTimer { .. });
            let now = Utc::now().timestamp();
            let cur = current_value(tx, item_id, *column_id).await?.unwrap_or(json!({}));
            let running = cur.get("running").and_then(Value::as_bool).unwrap_or(false);
            let mut seconds = cur.get("seconds").and_then(Value::as_i64).unwrap_or(0);
            let started = cur.get("started_at").and_then(Value::as_i64);
            let next = match (start, running) {
                (true, false) => json!({"running": true, "seconds": seconds, "started_at": now}),
                (false, true) => {
                    seconds += (now - started.unwrap_or(now)).max(0);
                    json!({"running": false, "seconds": seconds, "started_at": null})
                }
                _ => return Ok(()),
            };
            write_value(tx, item_id, *column_id, next, writer).await?;
        }
        Action::Notify { users, people_column_id, message } => {
            let mut to: Vec<Uuid> = users.clone();
            if let Some(pc) = people_column_id {
                if let Some(v) = current_value(tx, item_id, *pc).await? {
                    let extra: Vec<Uuid> =
                        v.get("users").cloned().and_then(|u| serde_json::from_value(u).ok()).unwrap_or_default();
                    to.extend(extra);
                }
            }
            to.sort();
            to.dedup();
            let text = render(tx, board_id, item_id, message).await?;
            for u in to {
                sqlx::query("INSERT INTO notifications (id, user_id, item_id, message) VALUES ($1, $2, $3, $4)")
                    .bind(Uuid::new_v4())
                    .bind(u)
                    .bind(item_id)
                    .bind(&text)
                    .execute(&mut **tx)
                    .await?;
            }
        }
        Action::CreateItem { group_id, name, values } => {
            let new_id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO items (id, board_id, group_id, name, position, seq)
                 VALUES ($1, $2, COALESCE($3, (SELECT id FROM groups WHERE board_id = $2 AND NOT archived ORDER BY position LIMIT 1)),
                         $4, COALESCE((SELECT min(position) - 1 FROM items WHERE board_id = $2), 0),
                         COALESCE((SELECT max(seq) + 1 FROM items WHERE board_id = $2), 1))",
            )
            .bind(new_id)
            .bind(board_id)
            .bind(group_id)
            .bind(name)
            .execute(&mut **tx)
            .await?;
            for (c, v) in values {
                let col = column(tx, board_id, *c).await?;
                let v = validate_value(&col, v)?;
                write_value(tx, new_id, *c, v, writer).await?;
            }
            Box::pin(fire(tx, board_id, new_id, Event::ItemCreated, actor, depth + 1)).await?;
        }
    }
    Ok(())
}

async fn system_user(tx: &mut Transaction<'_, Postgres>) -> ApiResult<Uuid> {
    Ok(sqlx::query_scalar(
        "INSERT INTO users (id, email, name, kind) VALUES ($1, 'automatizaciones@bdu.local', 'Automatizaciones', 'member')
         ON CONFLICT (email) DO UPDATE SET email = EXCLUDED.email RETURNING id",
    )
    .bind(Uuid::new_v4())
    .fetch_one(&mut **tx)
    .await?)
}

/// Sustituye `{nombre}` y `{Título de columna}` en el mensaje.
async fn render(tx: &mut Transaction<'_, Postgres>, board_id: Uuid, item_id: Uuid, msg: &str) -> ApiResult<String> {
    let name: String = sqlx::query_scalar("SELECT name FROM items WHERE id = $1")
        .bind(item_id)
        .fetch_one(&mut **tx)
        .await?;
    let cols = sqlx::query_as::<_, Column>(
        "SELECT id, board_id, title, type, settings, position, width FROM columns WHERE board_id = $1 AND NOT archived",
    )
    .bind(board_id)
    .fetch_all(&mut **tx)
    .await?;
    let users: HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>("SELECT id, name FROM users")
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect();
    let mut out = msg.replace("{nombre}", &name);
    for c in cols {
        let key = format!("{{{}}}", c.title);
        if out.contains(&key) {
            let v = current_value(tx, item_id, c.id).await?.unwrap_or(Value::Null);
            out = out.replace(&key, &display_text(&c, &v, &users));
        }
    }
    Ok(out)
}
