use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::require_member;
use crate::{
    app::AppState,
    auth::CurrentUser,
    error::{ApiResult, bad},
    model::{Folder, Workspace},
};

#[derive(Serialize, ToSchema)]
pub struct BoardSummary {
    pub id: Uuid,
    pub folder_id: Option<Uuid>,
    pub name: String,
    pub item_count: i64,
}

#[derive(Serialize, ToSchema)]
pub struct WorkspaceTree {
    #[serde(flatten)]
    pub workspace: Workspace,
    pub folders: Vec<Folder>,
    pub boards: Vec<BoardSummary>,
}

#[derive(sqlx::FromRow)]
struct BoardSummaryRow {
    id: Uuid,
    workspace_id: Uuid,
    folder_id: Option<Uuid>,
    name: String,
    item_count: i64,
}

/// Espacios de trabajo con sus carpetas y los tableros que el usuario puede ver.
#[utoipa::path(get, path = "/workspaces", tag = "workspaces",
    responses((status = 200, body = Vec<WorkspaceTree>)))]
pub async fn list(State(st): State<AppState>, user: CurrentUser) -> ApiResult<Json<Vec<WorkspaceTree>>> {
    let boards = sqlx::query_as::<_, BoardSummaryRow>(
        "SELECT b.id, b.workspace_id, b.folder_id, b.name,
                (SELECT count(*) FROM items i WHERE i.board_id = b.id AND NOT i.archived AND i.parent_item_id IS NULL) AS item_count
         FROM boards b
         WHERE b.kind = 'main' AND NOT b.archived
           AND (($2 = false AND b.visibility = 'everyone')
                OR EXISTS (SELECT 1 FROM board_members m WHERE m.board_id = b.id AND m.user_id = $1))
         ORDER BY b.position, b.name",
    )
    .bind(user.id())
    .bind(user.is_guest())
    .fetch_all(&st.pool)
    .await?;

    let workspaces = sqlx::query_as::<_, Workspace>(
        "SELECT id, name, description, icon, position FROM workspaces ORDER BY position, name",
    )
    .fetch_all(&st.pool)
    .await?;
    let folders = sqlx::query_as::<_, Folder>(
        "SELECT id, workspace_id, name, position FROM folders ORDER BY position, name",
    )
    .fetch_all(&st.pool)
    .await?;

    let mut out = vec![];
    for ws in workspaces {
        let ws_boards: Vec<BoardSummary> = boards
            .iter()
            .filter(|b| b.workspace_id == ws.id)
            .map(|b| BoardSummary { id: b.id, folder_id: b.folder_id, name: b.name.clone(), item_count: b.item_count })
            .collect();
        // Los invitados sólo ven espacios donde tienen algún tablero.
        if user.is_guest() && ws_boards.is_empty() {
            continue;
        }
        out.push(WorkspaceTree {
            folders: folders.iter().filter(|f| f.workspace_id == ws.id).cloned().collect(),
            boards: ws_boards,
            workspace: ws,
        });
    }
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
pub struct NewWorkspace {
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
}

#[utoipa::path(post, path = "/workspaces", tag = "workspaces", request_body = NewWorkspace,
    responses((status = 200, body = Workspace)))]
pub async fn create(
    State(st): State<AppState>,
    user: CurrentUser,
    Json(body): Json<NewWorkspace>,
) -> ApiResult<Json<Workspace>> {
    require_member(&user)?;
    if body.name.trim().is_empty() {
        return Err(bad("el nombre es obligatorio"));
    }
    let ws = sqlx::query_as::<_, Workspace>(
        "INSERT INTO workspaces (id, name, description, icon, position)
         VALUES ($1, $2, $3, $4, COALESCE((SELECT max(position) + 1 FROM workspaces), 0))
         RETURNING id, name, description, icon, position",
    )
    .bind(Uuid::new_v4())
    .bind(body.name.trim())
    .bind(body.description)
    .bind(body.icon)
    .fetch_one(&st.pool)
    .await?;
    Ok(Json(ws))
}

#[derive(Deserialize, ToSchema)]
pub struct NewFolder {
    pub name: String,
}

#[utoipa::path(post, path = "/workspaces/{id}/folders", tag = "workspaces", request_body = NewFolder,
    params(("id" = Uuid, Path)), responses((status = 200, body = Folder)))]
pub async fn create_folder(
    State(st): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewFolder>,
) -> ApiResult<Json<Folder>> {
    require_member(&user)?;
    let f = sqlx::query_as::<_, Folder>(
        "INSERT INTO folders (id, workspace_id, name, position)
         VALUES ($1, $2, $3, COALESCE((SELECT max(position) + 1 FROM folders WHERE workspace_id = $2), 0))
         RETURNING id, workspace_id, name, position",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(body.name.trim())
    .fetch_one(&st.pool)
    .await?;
    Ok(Json(f))
}
