use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use uuid::Uuid;

use crate::{
    app::AppState,
    auth::CurrentUser,
    error::ApiResult,
    model::{Notification, User},
};

#[utoipa::path(get, path = "/me", tag = "users", responses((status = 200, body = User)))]
pub async fn me(user: CurrentUser) -> Json<User> {
    Json(user.0)
}

/// Personas que el usuario puede asignar. Los invitados sólo ven a quienes comparten tablero con ellos.
#[utoipa::path(get, path = "/users", tag = "users", responses((status = 200, body = Vec<User>)))]
pub async fn list(State(st): State<AppState>, user: CurrentUser) -> ApiResult<Json<Vec<User>>> {
    let users = if user.is_guest() {
        sqlx::query_as::<_, User>(
            "SELECT DISTINCT u.id, u.email, u.name, u.kind, u.photo_url, u.active FROM users u
             JOIN board_members m ON m.user_id = u.id
             WHERE m.board_id IN (SELECT board_id FROM board_members WHERE user_id = $1)
             ORDER BY u.name",
        )
        .bind(user.id())
        .fetch_all(&st.pool)
        .await?
    } else {
        sqlx::query_as::<_, User>(
            "SELECT id, email, name, kind, photo_url, active FROM users WHERE active ORDER BY kind DESC, name",
        )
        .fetch_all(&st.pool)
        .await?
    };
    Ok(Json(users))
}

#[utoipa::path(get, path = "/notifications", tag = "users", responses((status = 200, body = Vec<Notification>)))]
pub async fn notifications(State(st): State<AppState>, user: CurrentUser) -> ApiResult<Json<Vec<Notification>>> {
    Ok(Json(
        sqlx::query_as::<_, Notification>(
            "SELECT id, user_id, item_id, message, read, created_at FROM notifications
             WHERE user_id = $1 ORDER BY created_at DESC LIMIT 100",
        )
        .bind(user.id())
        .fetch_all(&st.pool)
        .await?,
    ))
}

#[utoipa::path(post, path = "/notifications/{id}/read", tag = "users", params(("id" = Uuid, Path)),
    responses((status = 204)))]
pub async fn mark_read(State(st): State<AppState>, user: CurrentUser, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    sqlx::query("UPDATE notifications SET read = true WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user.id())
        .execute(&st.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
