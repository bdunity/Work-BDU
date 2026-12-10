pub mod admin;
pub mod boards;
pub mod items;
pub mod users;
pub mod workspaces;

use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::CurrentUser,
    error::{ApiError, ApiResult},
    model::Board,
};

pub(crate) const BOARD_COLS: &str = "id, workspace_id, folder_id, name, description, kind, parent_board_id, visibility, position, archived, created_at, updated_at";

/// Carga un tablero y verifica que el usuario lo pueda ver.
/// Invitados: sólo tableros donde están dados de alta. Privados: sólo miembros del tablero.
pub async fn board_for(pool: &PgPool, user: &CurrentUser, board_id: Uuid) -> ApiResult<Board> {
    let board = sqlx::query_as::<_, Board>(sqlx::AssertSqlSafe(format!("SELECT {BOARD_COLS} FROM boards WHERE id = $1")))
        .bind(board_id)
        .fetch_optional(pool)
        .await?
        .ok_or(ApiError::NotFound("tablero"))?;
    // Un tablero de subelementos hereda los permisos de su tablero principal.
    let check_id = board.parent_board_id.unwrap_or(board.id);
    let check_visibility = if board.parent_board_id.is_some() {
        sqlx::query_scalar::<_, String>("SELECT visibility FROM boards WHERE id = $1")
            .bind(check_id)
            .fetch_one(pool)
            .await?
    } else {
        board.visibility.clone()
    };
    if user.is_guest() || check_visibility == "private" {
        let member: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM board_members WHERE board_id = $1 AND user_id = $2)",
        )
        .bind(check_id)
        .bind(user.id())
        .fetch_one(pool)
        .await?;
        if !member {
            // No revelamos que el tablero existe.
            return Err(ApiError::NotFound("tablero"));
        }
    }
    Ok(board)
}

/// Los invitados sólo pueden leer y comentar, no cambiar la estructura del tablero.
pub fn require_member(user: &CurrentUser) -> ApiResult<()> {
    if user.is_guest() { Err(ApiError::Forbidden) } else { Ok(()) }
}

pub async fn log_activity(
    exec: impl sqlx::PgExecutor<'_>,
    board_id: Uuid,
    item_id: Option<Uuid>,
    actor: Option<Uuid>,
    action: &str,
    data: serde_json::Value,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO activity_log (board_id, item_id, actor_id, action, data) VALUES ($1, $2, $3, $4, $5)")
        .bind(board_id)
        .bind(item_id)
        .bind(actor)
        .bind(action)
        .bind(sqlx::types::Json(data))
        .execute(exec)
        .await?;
    Ok(())
}
