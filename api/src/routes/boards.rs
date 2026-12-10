use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json as SqlJson;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{BOARD_COLS, board_for, log_activity, require_member};
use crate::{
    app::AppState,
    auth::CurrentUser,
    automations::{Automation, AutomationInput},
    error::{ApiError, ApiResult, bad},
    model::{Activity, Board, Column, ColumnType, Group, User},
};

pub(crate) const COLUMN_COLS: &str = "id, board_id, title, type, settings, position, width";

#[derive(Serialize, ToSchema)]
pub struct SubitemsInfo {
    pub board_id: Uuid,
    pub columns: Vec<Column>,
}

#[derive(Serialize, ToSchema)]
pub struct BoardMember {
    #[serde(flatten)]
    pub user: User,
    pub role: String,
}

#[derive(Serialize, ToSchema)]
pub struct BoardDetail {
    #[serde(flatten)]
    pub board: Board,
    pub groups: Vec<Group>,
    pub columns: Vec<Column>,
    pub subitems: Option<SubitemsInfo>,
    pub members: Vec<BoardMember>,
    pub automations: Vec<Automation>,
}

pub(crate) async fn columns_of(pool: &sqlx::PgPool, board_id: Uuid) -> ApiResult<Vec<Column>> {
    Ok(sqlx::query_as::<_, Column>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMN_COLS} FROM columns WHERE board_id = $1 AND NOT archived ORDER BY position"
    )))
    .bind(board_id)
    .fetch_all(pool)
    .await?)
}

/// Tablero completo: grupos, columnas, subelementos, miembros y automatizaciones.
#[utoipa::path(get, path = "/boards/{id}", tag = "boards", params(("id" = Uuid, Path)),
    responses((status = 200, body = BoardDetail), (status = 404)))]
pub async fn get(State(st): State<AppState>, user: CurrentUser, Path(id): Path<Uuid>) -> ApiResult<Json<BoardDetail>> {
    let board = board_for(&st.pool, &user, id).await?;
    let groups = sqlx::query_as::<_, Group>(
        "SELECT id, board_id, name, color, position FROM groups WHERE board_id = $1 AND NOT archived ORDER BY position",
    )
    .bind(id)
    .fetch_all(&st.pool)
    .await?;
    let columns = columns_of(&st.pool, id).await?;
    let sub_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM boards WHERE parent_board_id = $1 AND kind = 'subitems' LIMIT 1")
            .bind(id)
            .fetch_optional(&st.pool)
            .await?;
    let subitems = match sub_id {
        Some(sid) => Some(SubitemsInfo { board_id: sid, columns: columns_of(&st.pool, sid).await? }),
        None => None,
    };
    let members = sqlx::query_as::<_, (Uuid, String, String, String, Option<String>, bool, String)>(
        "SELECT u.id, u.email, u.name, u.kind, u.photo_url, u.active, m.role
         FROM board_members m JOIN users u ON u.id = m.user_id WHERE m.board_id = $1 ORDER BY u.name",
    )
    .bind(id)
    .fetch_all(&st.pool)
    .await?
    .into_iter()
    .map(|(id, email, name, kind, photo_url, active, role)| BoardMember {
        user: User { id, email, name, kind, photo_url, active },
        role,
    })
    .collect();
    let automations = crate::automations::list(&st.pool, id).await?;
    Ok(Json(BoardDetail { board, groups, columns, subitems, members, automations }))
}

#[derive(Deserialize, ToSchema)]
pub struct NewBoard {
    pub workspace_id: Uuid,
    pub folder_id: Option<Uuid>,
    pub name: String,
    pub description: Option<String>,
    /// `blank` (por defecto) o `tickets`
    pub template: Option<String>,
}

#[utoipa::path(post, path = "/boards", tag = "boards", request_body = NewBoard,
    responses((status = 200, body = Board)))]
pub async fn create(State(st): State<AppState>, user: CurrentUser, Json(b): Json<NewBoard>) -> ApiResult<Json<Board>> {
    require_member(&user)?;
    if b.name.trim().is_empty() {
        return Err(bad("el nombre es obligatorio"));
    }
    let mut tx = st.pool.begin().await?;
    let board = sqlx::query_as::<_, Board>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO boards (id, workspace_id, folder_id, name, description, position)
         VALUES ($1, $2, $3, $4, $5, COALESCE((SELECT max(position) + 1 FROM boards WHERE workspace_id = $2), 0))
         RETURNING {BOARD_COLS}"
    )))
    .bind(Uuid::new_v4())
    .bind(b.workspace_id)
    .bind(b.folder_id)
    .bind(b.name.trim())
    .bind(b.description)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO board_members (board_id, user_id, role) VALUES ($1, $2, 'owner')")
        .bind(board.id)
        .bind(user.id())
        .execute(&mut *tx)
        .await?;

    let (groups, columns): (Vec<(&str, &str)>, Vec<(&str, ColumnType)>) = match b.template.as_deref() {
        Some("tickets") => (
            vec![("Abiertos", "#4f7cff"), ("En proceso", "#8b5cf6"), ("Cerrados", "#2fb67c")],
            vec![
                ("Descripción", ColumnType::LongText),
                ("Asignado", ColumnType::People),
                ("Estado", ColumnType::Status),
                ("Prioridad", ColumnType::Status),
                ("Solicitante", ColumnType::Text),
                ("Creación", ColumnType::CreationLog),
            ],
        ),
        _ => (
            vec![("Pendientes", "#4f7cff"), ("Terminados", "#2fb67c")],
            vec![
                ("Responsable", ColumnType::People),
                ("Estado", ColumnType::Status),
                ("Fecha", ColumnType::Date),
            ],
        ),
    };
    for (i, (name, color)) in groups.iter().enumerate() {
        sqlx::query("INSERT INTO groups (id, board_id, name, color, position) VALUES ($1, $2, $3, $4, $5)")
            .bind(Uuid::new_v4())
            .bind(board.id)
            .bind(name)
            .bind(color)
            .bind(i as f64)
            .execute(&mut *tx)
            .await?;
    }
    for (i, (title, t)) in columns.iter().enumerate() {
        sqlx::query("INSERT INTO columns (id, board_id, title, type, settings, position) VALUES ($1, $2, $3, $4, $5, $6)")
            .bind(Uuid::new_v4())
            .bind(board.id)
            .bind(title)
            .bind(serde_json::to_value(t).unwrap().as_str().unwrap())
            .bind(SqlJson(t.default_settings()))
            .bind(i as f64)
            .execute(&mut *tx)
            .await?;
    }
    log_activity(&mut *tx, board.id, None, Some(user.id()), "board_created", json!({"name": board.name})).await?;
    tx.commit().await?;
    Ok(Json(board))
}

#[derive(Deserialize, ToSchema)]
pub struct BoardPatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub folder_id: Option<Uuid>,
    pub visibility: Option<String>,
    pub archived: Option<bool>,
}

#[utoipa::path(patch, path = "/boards/{id}", tag = "boards", request_body = BoardPatch,
    params(("id" = Uuid, Path)), responses((status = 200, body = Board)))]
pub async fn patch(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(p): Json<BoardPatch>,
) -> ApiResult<Json<Board>> {
    require_member(&user)?;
    board_for(&st.pool, &user, id).await?;
    if let Some(v) = &p.visibility {
        if v != "everyone" && v != "private" {
            return Err(bad("visibilidad debe ser everyone o private"));
        }
    }
    let board = sqlx::query_as::<_, Board>(sqlx::AssertSqlSafe(format!(
        "UPDATE boards SET name = COALESCE($2, name), description = COALESCE($3, description),
            folder_id = COALESCE($4, folder_id), visibility = COALESCE($5, visibility),
            archived = COALESCE($6, archived), updated_at = now()
         WHERE id = $1 RETURNING {BOARD_COLS}"
    )))
    .bind(id)
    .bind(p.name)
    .bind(p.description)
    .bind(p.folder_id)
    .bind(p.visibility)
    .bind(p.archived)
    .fetch_one(&st.pool)
    .await?;
    Ok(Json(board))
}

// ---------- Grupos ----------

#[derive(Deserialize, ToSchema)]
pub struct GroupInput {
    pub name: Option<String>,
    pub color: Option<String>,
    pub position: Option<f64>,
}

#[utoipa::path(post, path = "/boards/{id}/groups", tag = "boards", request_body = GroupInput,
    params(("id" = Uuid, Path)), responses((status = 200, body = Group)))]
pub async fn create_group(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(g): Json<GroupInput>,
) -> ApiResult<Json<Group>> {
    require_member(&user)?;
    board_for(&st.pool, &user, id).await?;
    let group = sqlx::query_as::<_, Group>(
        "INSERT INTO groups (id, board_id, name, color, position)
         VALUES ($1, $2, $3, COALESCE($4, '#4f7cff'),
                 COALESCE($5, (SELECT min(position) - 1 FROM groups WHERE board_id = $2), 0))
         RETURNING id, board_id, name, color, position",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(g.name.unwrap_or_else(|| "Nuevo grupo".into()))
    .bind(g.color)
    .bind(g.position)
    .fetch_one(&st.pool)
    .await?;
    Ok(Json(group))
}

#[utoipa::path(patch, path = "/groups/{id}", tag = "boards", request_body = GroupInput,
    params(("id" = Uuid, Path)), responses((status = 200, body = Group)))]
pub async fn patch_group(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(g): Json<GroupInput>,
) -> ApiResult<Json<Group>> {
    require_member(&user)?;
    let board_id: Uuid = sqlx::query_scalar("SELECT board_id FROM groups WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.pool)
        .await?
        .ok_or(ApiError::NotFound("grupo"))?;
    board_for(&st.pool, &user, board_id).await?;
    let group = sqlx::query_as::<_, Group>(
        "UPDATE groups SET name = COALESCE($2, name), color = COALESCE($3, color), position = COALESCE($4, position)
         WHERE id = $1 RETURNING id, board_id, name, color, position",
    )
    .bind(id)
    .bind(g.name)
    .bind(g.color)
    .bind(g.position)
    .fetch_one(&st.pool)
    .await?;
    Ok(Json(group))
}

/// Archiva el grupo y sus elementos (se pueden recuperar desde la base de datos).
#[utoipa::path(delete, path = "/groups/{id}", tag = "boards", params(("id" = Uuid, Path)),
    responses((status = 204)))]
pub async fn delete_group(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::http::StatusCode> {
    require_member(&user)?;
    let board_id: Uuid = sqlx::query_scalar("SELECT board_id FROM groups WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.pool)
        .await?
        .ok_or(ApiError::NotFound("grupo"))?;
    board_for(&st.pool, &user, board_id).await?;
    let mut tx = st.pool.begin().await?;
    sqlx::query("UPDATE groups SET archived = true WHERE id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("UPDATE items SET archived = true WHERE group_id = $1").bind(id).execute(&mut *tx).await?;
    log_activity(&mut *tx, board_id, None, Some(user.id()), "group_archived", json!({"group_id": id})).await?;
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

// ---------- Columnas ----------

#[derive(Deserialize, ToSchema)]
pub struct NewColumn {
    pub title: String,
    #[serde(rename = "type")]
    pub column_type: ColumnType,
    #[schema(value_type = Option<serde_json::Value>)]
    pub settings: Option<Value>,
    pub position: Option<f64>,
}

#[utoipa::path(post, path = "/boards/{id}/columns", tag = "boards", request_body = NewColumn,
    params(("id" = Uuid, Path)), responses((status = 200, body = Column)))]
pub async fn create_column(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(c): Json<NewColumn>,
) -> ApiResult<Json<Column>> {
    require_member(&user)?;
    board_for(&st.pool, &user, id).await?;
    if c.column_type == ColumnType::Unsupported {
        return Err(bad("tipo de columna no permitido"));
    }
    let settings = c.settings.unwrap_or_else(|| c.column_type.default_settings());
    let col = sqlx::query_as::<_, Column>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO columns (id, board_id, title, type, settings, position)
         VALUES ($1, $2, $3, $4, $5, COALESCE($6, (SELECT max(position) + 1 FROM columns WHERE board_id = $2), 0))
         RETURNING {COLUMN_COLS}"
    )))
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(c.title.trim())
    .bind(serde_json::to_value(c.column_type).unwrap().as_str().unwrap())
    .bind(SqlJson(settings))
    .bind(c.position)
    .fetch_one(&st.pool)
    .await?;
    Ok(Json(col))
}

#[derive(Deserialize, ToSchema)]
pub struct ColumnPatch {
    pub title: Option<String>,
    #[schema(value_type = Option<serde_json::Value>)]
    pub settings: Option<Value>,
    pub position: Option<f64>,
    pub width: Option<i32>,
}

#[utoipa::path(patch, path = "/columns/{id}", tag = "boards", request_body = ColumnPatch,
    params(("id" = Uuid, Path)), responses((status = 200, body = Column)))]
pub async fn patch_column(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(p): Json<ColumnPatch>,
) -> ApiResult<Json<Column>> {
    require_member(&user)?;
    let board_id: Uuid = sqlx::query_scalar("SELECT board_id FROM columns WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.pool)
        .await?
        .ok_or(ApiError::NotFound("columna"))?;
    board_for(&st.pool, &user, board_id).await?;
    let col = sqlx::query_as::<_, Column>(sqlx::AssertSqlSafe(format!(
        "UPDATE columns SET title = COALESCE($2, title), settings = COALESCE($3, settings),
            position = COALESCE($4, position), width = COALESCE($5, width)
         WHERE id = $1 RETURNING {COLUMN_COLS}"
    )))
    .bind(id)
    .bind(p.title)
    .bind(p.settings.map(SqlJson))
    .bind(p.position)
    .bind(p.width)
    .fetch_one(&st.pool)
    .await?;
    Ok(Json(col))
}

#[utoipa::path(delete, path = "/columns/{id}", tag = "boards", params(("id" = Uuid, Path)),
    responses((status = 204)))]
pub async fn delete_column(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::http::StatusCode> {
    require_member(&user)?;
    let board_id: Uuid = sqlx::query_scalar("SELECT board_id FROM columns WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.pool)
        .await?
        .ok_or(ApiError::NotFound("columna"))?;
    board_for(&st.pool, &user, board_id).await?;
    sqlx::query("UPDATE columns SET archived = true WHERE id = $1").bind(id).execute(&st.pool).await?;
    log_activity(&st.pool, board_id, None, Some(user.id()), "column_archived", json!({"column_id": id})).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

// ---------- Miembros ----------

#[derive(Deserialize, ToSchema)]
pub struct MemberInput {
    pub email: String,
    /// `owner`, `editor` o `viewer`
    pub role: Option<String>,
}

/// Da acceso a un tablero. Si el correo no existe se crea como invitado (sin costo de licencia).
#[utoipa::path(post, path = "/boards/{id}/members", tag = "boards", request_body = MemberInput,
    params(("id" = Uuid, Path)), responses((status = 204)))]
pub async fn add_member(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(m): Json<MemberInput>,
) -> ApiResult<axum::http::StatusCode> {
    require_member(&user)?;
    board_for(&st.pool, &user, id).await?;
    let email = m.email.trim().to_lowercase();
    if !email.contains('@') {
        return Err(bad("correo inválido"));
    }
    let role = m.role.unwrap_or_else(|| "editor".into());
    let uid: Uuid = sqlx::query_scalar(
        "INSERT INTO users (id, email, name, kind) VALUES ($1, $2, $3, 'guest')
         ON CONFLICT (email) DO UPDATE SET email = EXCLUDED.email RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(&email)
    .bind(email.split('@').next().unwrap_or_default())
    .fetch_one(&st.pool)
    .await?;
    sqlx::query(
        "INSERT INTO board_members (board_id, user_id, role) VALUES ($1, $2, $3)
         ON CONFLICT (board_id, user_id) DO UPDATE SET role = EXCLUDED.role",
    )
    .bind(id)
    .bind(uid)
    .bind(role)
    .execute(&st.pool)
    .await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

// ---------- Bitácora ----------

#[derive(Deserialize, IntoParams)]
pub struct ActivityQuery {
    pub limit: Option<i64>,
    pub item_id: Option<Uuid>,
}

#[utoipa::path(get, path = "/boards/{id}/activity", tag = "boards", params(("id" = Uuid, Path), ActivityQuery),
    responses((status = 200, body = Vec<Activity>)))]
pub async fn activity(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(q): Query<ActivityQuery>,
) -> ApiResult<Json<Vec<Activity>>> {
    board_for(&st.pool, &user, id).await?;
    let rows = sqlx::query_as::<_, Activity>(
        "SELECT id, board_id, item_id, actor_id, action, data, created_at FROM activity_log
         WHERE board_id = $1 AND ($2::uuid IS NULL OR item_id = $2)
         ORDER BY created_at DESC, id DESC LIMIT $3",
    )
    .bind(id)
    .bind(q.item_id)
    .bind(q.limit.unwrap_or(100).clamp(1, 500))
    .fetch_all(&st.pool)
    .await?;
    Ok(Json(rows))
}

// ---------- Automatizaciones ----------

#[utoipa::path(post, path = "/boards/{id}/automations", tag = "automations", request_body = AutomationInput,
    params(("id" = Uuid, Path)), responses((status = 200, body = Automation)))]
pub async fn create_automation(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(a): Json<AutomationInput>,
) -> ApiResult<Json<Automation>> {
    require_member(&user)?;
    board_for(&st.pool, &user, id).await?;
    Ok(Json(crate::automations::create(&st.pool, id, a).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct AutomationPatch {
    pub active: Option<bool>,
    pub name: Option<String>,
}

#[utoipa::path(patch, path = "/automations/{id}", tag = "automations", request_body = AutomationPatch,
    params(("id" = Uuid, Path)), responses((status = 204)))]
pub async fn patch_automation(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(p): Json<AutomationPatch>,
) -> ApiResult<axum::http::StatusCode> {
    require_member(&user)?;
    let board_id: Uuid = sqlx::query_scalar("SELECT board_id FROM automations WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.pool)
        .await?
        .ok_or(ApiError::NotFound("automatización"))?;
    board_for(&st.pool, &user, board_id).await?;
    sqlx::query("UPDATE automations SET active = COALESCE($2, active), name = COALESCE($3, name) WHERE id = $1")
        .bind(id)
        .bind(p.active)
        .bind(p.name)
        .execute(&st.pool)
        .await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}
