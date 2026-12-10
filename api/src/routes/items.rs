use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as SqlJson};
use std::collections::HashMap;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{board_for, log_activity};
use crate::{
    app::AppState,
    auth::CurrentUser,
    automations::{self, Event},
    error::{ApiError, ApiResult, bad},
    model::{Board, Column, Item, ItemRow, Update, validate_value},
};

const ITEM_COLS: &str = "id, board_id, group_id, parent_item_id, name, position, seq, created_by, created_at, updated_at";

/// Carga elementos y sus valores en dos consultas.
pub(crate) async fn load_items(pool: &PgPool, rows: Vec<ItemRow>) -> ApiResult<Vec<Item>> {
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let vals = sqlx::query_as::<_, (Uuid, Uuid, SqlJson<Value>)>(
        "SELECT v.item_id, v.column_id, v.value FROM item_values v
         JOIN columns c ON c.id = v.column_id AND NOT c.archived
         WHERE v.item_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(pool)
    .await?;
    let mut by_item: HashMap<Uuid, HashMap<Uuid, Value>> = HashMap::new();
    for (item, col, v) in vals {
        by_item.entry(item).or_default().insert(col, v.0);
    }
    Ok(rows
        .into_iter()
        .map(|row| {
            let values = by_item.remove(&row.id).unwrap_or_default();
            Item { row, values }
        })
        .collect())
}

pub(crate) async fn item_row(pool: &PgPool, id: Uuid) -> ApiResult<ItemRow> {
    sqlx::query_as::<_, ItemRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLS} FROM items WHERE id = $1 AND NOT archived"
    )))
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError::NotFound("elemento"))
}

/// ¿Puede el usuario cambiar elementos de este tablero? (los invitados "viewer" sólo leen)
async fn ensure_can_edit(pool: &PgPool, user: &CurrentUser, board: &Board) -> ApiResult<()> {
    if !user.is_guest() {
        return Ok(());
    }
    let check = board.parent_board_id.unwrap_or(board.id);
    let role: Option<String> = sqlx::query_scalar("SELECT role FROM board_members WHERE board_id = $1 AND user_id = $2")
        .bind(check)
        .bind(user.id())
        .fetch_optional(pool)
        .await?;
    match role.as_deref() {
        Some("owner") | Some("editor") => Ok(()),
        _ => Err(ApiError::Forbidden),
    }
}

#[derive(Serialize, ToSchema)]
pub struct ItemsPage {
    pub items: Vec<Item>,
    /// Subelementos de los elementos del tablero (viven en el tablero de subelementos).
    pub subitems: Vec<Item>,
}

#[derive(Deserialize, IntoParams)]
pub struct ItemsQuery {
    /// Busca en el nombre del elemento y en los valores de texto.
    pub q: Option<String>,
    pub group_id: Option<Uuid>,
}

#[utoipa::path(get, path = "/boards/{id}/items", tag = "items", params(("id" = Uuid, Path), ItemsQuery),
    responses((status = 200, body = ItemsPage)))]
pub async fn list(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(q): Query<ItemsQuery>,
) -> ApiResult<Json<ItemsPage>> {
    board_for(&st.pool, &user, id).await?;
    let search = q.q.filter(|s| !s.trim().is_empty()).map(|s| format!("%{}%", s.trim()));
    let rows = sqlx::query_as::<_, ItemRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLS} FROM items i
         WHERE board_id = $1 AND NOT archived AND parent_item_id IS NULL
           AND ($2::uuid IS NULL OR group_id = $2)
           AND ($3::text IS NULL OR name ILIKE $3 OR EXISTS (
                SELECT 1 FROM item_values v WHERE v.item_id = i.id AND v.value->>'text' ILIKE $3))
         ORDER BY position, created_at"
    )))
    .bind(id)
    .bind(q.group_id)
    .bind(&search)
    .fetch_all(&st.pool)
    .await?;
    let parent_ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let items = load_items(&st.pool, rows).await?;
    let sub_rows = sqlx::query_as::<_, ItemRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLS} FROM items WHERE parent_item_id = ANY($1) AND NOT archived ORDER BY position, created_at"
    )))
    .bind(&parent_ids)
    .fetch_all(&st.pool)
    .await?;
    let subitems = load_items(&st.pool, sub_rows).await?;
    Ok(Json(ItemsPage { items, subitems }))
}

#[derive(Deserialize, ToSchema)]
pub struct NewItem {
    pub name: String,
    pub group_id: Option<Uuid>,
    /// Para crear un subelemento: el elemento padre (el tablero debe ser el de subelementos).
    pub parent_item_id: Option<Uuid>,
    /// Valores iniciales por id de columna.
    #[schema(value_type = Option<HashMap<String, serde_json::Value>>)]
    pub values: Option<HashMap<Uuid, Value>>,
}

#[utoipa::path(post, path = "/boards/{id}/items", tag = "items", request_body = NewItem,
    params(("id" = Uuid, Path)), responses((status = 200, body = Item)))]
pub async fn create(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(n): Json<NewItem>,
) -> ApiResult<Json<Item>> {
    let board = board_for(&st.pool, &user, id).await?;
    ensure_can_edit(&st.pool, &user, &board).await?;
    let name = n.name.trim();
    if name.is_empty() {
        return Err(bad("el nombre es obligatorio"));
    }
    if let Some(p) = n.parent_item_id {
        let parent = item_row(&st.pool, p).await?;
        if board.parent_board_id != Some(parent.board_id) {
            return Err(bad("los subelementos se crean en el tablero de subelementos del padre"));
        }
    }
    let group_id = match (n.group_id, n.parent_item_id) {
        (Some(g), _) => Some(g),
        (None, None) => sqlx::query_scalar(
            "SELECT id FROM groups WHERE board_id = $1 AND NOT archived ORDER BY position LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&st.pool)
        .await?,
        (None, Some(_)) => None,
    };
    let columns = super::boards::columns_of(&st.pool, id).await?;
    let mut tx = st.pool.begin().await?;
    let item_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO items (id, board_id, group_id, parent_item_id, name, position, seq, created_by)
         VALUES ($1, $2, $3, $4, $5,
                 COALESCE((SELECT min(position) - 1 FROM items WHERE board_id = $2 AND group_id IS NOT DISTINCT FROM $3), 0),
                 COALESCE((SELECT max(seq) + 1 FROM items WHERE board_id = $2), 1), $6)",
    )
    .bind(item_id)
    .bind(id)
    .bind(group_id)
    .bind(n.parent_item_id)
    .bind(name)
    .bind(user.id())
    .execute(&mut *tx)
    .await?;
    for (col_id, v) in n.values.unwrap_or_default() {
        let col = columns.iter().find(|c| c.id == col_id).ok_or_else(|| bad("columna inexistente"))?;
        let v = validate_value(col, &v)?;
        if !v.is_null() {
            write_value(&mut tx, item_id, col_id, v, user.id()).await?;
        }
    }
    log_activity(&mut *tx, id, Some(item_id), Some(user.id()), "item_created", json!({"name": name})).await?;
    automations::fire(&mut tx, id, item_id, Event::ItemCreated, Some(user.id()), 0).await?;
    tx.commit().await?;
    let row = item_row(&st.pool, item_id).await?;
    Ok(Json(load_items(&st.pool, vec![row]).await?.remove(0)))
}

pub(crate) async fn write_value(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    item_id: Uuid,
    column_id: Uuid,
    value: Value,
    actor: Uuid,
) -> ApiResult<()> {
    if value.is_null() {
        sqlx::query("DELETE FROM item_values WHERE item_id = $1 AND column_id = $2")
            .bind(item_id)
            .bind(column_id)
            .execute(&mut **tx)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO item_values (item_id, column_id, value, updated_by) VALUES ($1, $2, $3, $4)
             ON CONFLICT (item_id, column_id) DO UPDATE SET value = EXCLUDED.value, updated_at = now(), updated_by = EXCLUDED.updated_by",
        )
        .bind(item_id)
        .bind(column_id)
        .bind(SqlJson(value))
        .bind(actor)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query("UPDATE items SET updated_at = now() WHERE id = $1").bind(item_id).execute(&mut **tx).await?;
    Ok(())
}

#[derive(Serialize, ToSchema)]
pub struct ItemDetail {
    #[serde(flatten)]
    pub item: Item,
    pub subitems: Vec<Item>,
    pub updates: Vec<Update>,
}

#[utoipa::path(get, path = "/items/{id}", tag = "items", params(("id" = Uuid, Path)),
    responses((status = 200, body = ItemDetail)))]
pub async fn get(State(st): State<AppState>, user: CurrentUser, Path(id): Path<Uuid>) -> ApiResult<Json<ItemDetail>> {
    let row = item_row(&st.pool, id).await?;
    board_for(&st.pool, &user, row.board_id).await?;
    let item = load_items(&st.pool, vec![row]).await?.remove(0);
    let sub_rows = sqlx::query_as::<_, ItemRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLS} FROM items WHERE parent_item_id = $1 AND NOT archived ORDER BY position, created_at"
    )))
    .bind(id)
    .fetch_all(&st.pool)
    .await?;
    let subitems = load_items(&st.pool, sub_rows).await?;
    let updates = sqlx::query_as::<_, Update>(
        "SELECT id, item_id, parent_id, author_id, author_name, body, created_at FROM updates
         WHERE item_id = $1 ORDER BY created_at DESC",
    )
    .bind(id)
    .fetch_all(&st.pool)
    .await?;
    Ok(Json(ItemDetail { item, subitems, updates }))
}

#[derive(Deserialize, ToSchema)]
pub struct ItemPatch {
    pub name: Option<String>,
    pub group_id: Option<Uuid>,
    pub position: Option<f64>,
    pub archived: Option<bool>,
}

#[utoipa::path(patch, path = "/items/{id}", tag = "items", request_body = ItemPatch,
    params(("id" = Uuid, Path)), responses((status = 200, body = Item)))]
pub async fn patch(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(p): Json<ItemPatch>,
) -> ApiResult<Json<Item>> {
    let row = item_row(&st.pool, id).await?;
    let board = board_for(&st.pool, &user, row.board_id).await?;
    ensure_can_edit(&st.pool, &user, &board).await?;
    if let Some(g) = p.group_id {
        let ok: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM groups WHERE id = $1 AND board_id = $2)")
            .bind(g)
            .bind(row.board_id)
            .fetch_one(&st.pool)
            .await?;
        if !ok {
            return Err(bad("el grupo no pertenece a este tablero"));
        }
    }
    let mut tx = st.pool.begin().await?;
    sqlx::query(
        "UPDATE items SET name = COALESCE($2, name), group_id = COALESCE($3, group_id),
            position = COALESCE($4, position), archived = COALESCE($5, archived), updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(p.name.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(p.group_id)
    .bind(p.position)
    .bind(p.archived)
    .execute(&mut *tx)
    .await?;
    log_activity(
        &mut *tx,
        row.board_id,
        Some(id),
        Some(user.id()),
        "item_updated",
        json!({"name": p.name, "group_id": p.group_id, "archived": p.archived}),
    )
    .await?;
    tx.commit().await?;
    if p.archived == Some(true) {
        return Ok(Json(Item { row, values: HashMap::new() }));
    }
    let row = item_row(&st.pool, id).await?;
    Ok(Json(load_items(&st.pool, vec![row]).await?.remove(0)))
}

#[derive(Deserialize, ToSchema)]
pub struct ValueInput {
    /// Nuevo valor (formato según el tipo de columna) o `null` para vaciar.
    #[schema(value_type = serde_json::Value)]
    pub value: Value,
}

#[utoipa::path(put, path = "/items/{id}/values/{column_id}", tag = "items", request_body = ValueInput,
    params(("id" = Uuid, Path), ("column_id" = Uuid, Path)), responses((status = 200, body = Item)))]
pub async fn set_value(
    State(st): State<AppState>,
    user: CurrentUser,
    Path((id, column_id)): Path<(Uuid, Uuid)>,
    Json(input): Json<ValueInput>,
) -> ApiResult<Json<Item>> {
    let row = item_row(&st.pool, id).await?;
    let board = board_for(&st.pool, &user, row.board_id).await?;
    ensure_can_edit(&st.pool, &user, &board).await?;
    let col = sqlx::query_as::<_, Column>(
        "SELECT id, board_id, title, type, settings, position, width FROM columns
         WHERE id = $1 AND board_id = $2 AND NOT archived",
    )
    .bind(column_id)
    .bind(row.board_id)
    .fetch_optional(&st.pool)
    .await?
    .ok_or(ApiError::NotFound("columna"))?;
    let value = validate_value(&col, &input.value)?;
    let mut tx = st.pool.begin().await?;
    write_value(&mut tx, id, column_id, value.clone(), user.id()).await?;
    log_activity(
        &mut *tx,
        row.board_id,
        Some(id),
        Some(user.id()),
        "value_changed",
        json!({"column_id": column_id, "column": col.title, "value": value}),
    )
    .await?;
    if col.column_type == "status" {
        if let Some(label) = value.get("label").and_then(Value::as_str) {
            let ev = Event::StatusChanged { column_id, label: label.to_string() };
            automations::fire(&mut tx, row.board_id, id, ev, Some(user.id()), 0).await?;
        }
    }
    tx.commit().await?;
    let row = item_row(&st.pool, id).await?;
    Ok(Json(load_items(&st.pool, vec![row]).await?.remove(0)))
}

/// Pulsar un botón: ejecuta las automatizaciones ligadas a esa columna.
#[utoipa::path(post, path = "/items/{id}/buttons/{column_id}", tag = "items",
    params(("id" = Uuid, Path), ("column_id" = Uuid, Path)), responses((status = 200, body = Item)))]
pub async fn press_button(
    State(st): State<AppState>,
    user: CurrentUser,
    Path((id, column_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Item>> {
    let row = item_row(&st.pool, id).await?;
    let board = board_for(&st.pool, &user, row.board_id).await?;
    ensure_can_edit(&st.pool, &user, &board).await?;
    let is_button: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM columns WHERE id = $1 AND board_id = $2 AND type = 'button')",
    )
    .bind(column_id)
    .bind(row.board_id)
    .fetch_one(&st.pool)
    .await?;
    if !is_button {
        return Err(bad("la columna no es un botón"));
    }
    let mut tx = st.pool.begin().await?;
    log_activity(&mut *tx, row.board_id, Some(id), Some(user.id()), "button_pressed", json!({"column_id": column_id}))
        .await?;
    automations::fire(&mut tx, row.board_id, id, Event::ButtonPressed { column_id }, Some(user.id()), 0).await?;
    tx.commit().await?;
    let row = item_row(&st.pool, id).await?;
    Ok(Json(load_items(&st.pool, vec![row]).await?.remove(0)))
}

#[derive(Deserialize, ToSchema)]
pub struct NewUpdate {
    pub body: String,
    pub parent_id: Option<Uuid>,
}

#[utoipa::path(post, path = "/items/{id}/updates", tag = "items", request_body = NewUpdate,
    params(("id" = Uuid, Path)), responses((status = 200, body = Update)))]
pub async fn add_update(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(n): Json<NewUpdate>,
) -> ApiResult<Json<Update>> {
    let row = item_row(&st.pool, id).await?;
    // Cualquiera que vea el tablero puede comentar, incluidos invitados de sólo lectura.
    board_for(&st.pool, &user, row.board_id).await?;
    if n.body.trim().is_empty() {
        return Err(bad("el comentario está vacío"));
    }
    let up = sqlx::query_as::<_, Update>(
        "INSERT INTO updates (id, item_id, parent_id, author_id, author_name, body) VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, item_id, parent_id, author_id, author_name, body, created_at",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(n.parent_id)
    .bind(user.id())
    .bind(&user.0.name)
    .bind(n.body.trim())
    .fetch_one(&st.pool)
    .await?;
    log_activity(&st.pool, row.board_id, Some(id), Some(user.id()), "update_posted", json!({})).await?;
    Ok(Json(up))
}
