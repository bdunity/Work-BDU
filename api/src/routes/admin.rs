//! Tareas de administración (sólo correos en `ADMIN_EMAILS`).

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{app::AppState, auth::CurrentUser, error::{ApiError, ApiResult}, import};

static IT_AUTOMATIONS: &str = include_str!("../../seeds/it-automations.json");

#[derive(Deserialize, ToSchema)]
pub struct ImportRequest {
    /// Id del espacio de trabajo en monday (IT = 310506)
    pub workspace_id: String,
}

#[derive(Serialize, ToSchema)]
pub struct ImportResult {
    pub summary: String,
    pub warnings: Vec<String>,
}

/// Importa (o actualiza) un espacio de trabajo de monday. Sólo lee de monday.
#[utoipa::path(post, path = "/admin/import", tag = "admin", request_body = ImportRequest,
    responses((status = 200, body = ImportResult)))]
pub async fn import_workspace(
    State(st): State<AppState>,
    user: CurrentUser,
    Json(r): Json<ImportRequest>,
) -> ApiResult<Json<ImportResult>> {
    if !user.is_admin() {
        return Err(ApiError::Forbidden);
    }
    let token = match std::env::var("MONDAY_TOKEN") {
        Ok(t) if !t.is_empty() => t,
        _ => match std::env::var("MONDAY_SECRET_ARN") {
            Ok(arn) => crate::secrets::get_secret_json(&arn).await?["token"]
                .as_str()
                .map(String::from)
                .ok_or_else(|| crate::error::bad("el secreto de monday no tiene el campo token"))?,
            Err(_) => return Err(crate::error::bad("no hay token de monday configurado")),
        },
    };
    let snap = import::MondayApi::new(token).fetch_workspace(&r.workspace_id).await?;
    let seed: serde_json::Value = serde_json::from_str(IT_AUTOMATIONS).map_err(anyhow::Error::from)?;
    let rep = import::import(&st.pool, &snap, Some(&seed)).await?;
    Ok(Json(ImportResult {
        summary: format!(
            "{} tableros, {} elementos, {} subelementos, {} actualizaciones, {} personas, {} automatizaciones",
            rep.boards, rep.items, rep.subitems, rep.updates, rep.users, rep.automations
        ),
        warnings: rep.warnings,
    }))
}
