use axum::{
    Json, Router,
    routing::{get, patch, post, put},
};
use sqlx::PgPool;
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use utoipa::OpenApi;

use crate::{openapi::ApiDoc, routes::*};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    /// `dev` (local) o `cognito` (producción)
    pub auth_mode: String,
    pub cognito: Option<std::sync::Arc<crate::auth::Cognito>>,
}

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/me", get(users::me))
        .route("/users", get(users::list))
        .route("/notifications", get(users::notifications))
        .route("/notifications/{id}/read", post(users::mark_read))
        .route("/workspaces", get(workspaces::list).post(workspaces::create))
        .route("/workspaces/{id}/folders", post(workspaces::create_folder))
        .route("/boards", post(boards::create))
        .route("/boards/{id}", get(boards::get).patch(boards::patch))
        .route("/boards/{id}/groups", post(boards::create_group))
        .route("/boards/{id}/columns", post(boards::create_column))
        .route("/boards/{id}/members", post(boards::add_member))
        .route("/boards/{id}/activity", get(boards::activity))
        .route("/boards/{id}/automations", post(boards::create_automation))
        .route("/boards/{id}/items", get(items::list).post(items::create))
        .route("/groups/{id}", patch(boards::patch_group).delete(boards::delete_group))
        .route("/columns/{id}", patch(boards::patch_column).delete(boards::delete_column))
        .route("/automations/{id}", patch(boards::patch_automation))
        .route("/items/{id}", get(items::get).patch(items::patch))
        .route("/items/{id}/values/{column_id}", put(items::set_value))
        .route("/items/{id}/buttons/{column_id}", post(items::press_button))
        .route("/items/{id}/updates", post(items::add_update))
        .route("/admin/import", post(admin::import_workspace));

    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/config", get(config))
        .route("/openapi.json", get(|| async { Json(ApiDoc::openapi()) }))
        .nest("/v1", api)
        .layer(TraceLayer::new_for_http())
        .layer(cors())
        .with_state(state)
}

fn cors() -> CorsLayer {
    use axum::http::{HeaderValue, Method, header};
    let origins: Vec<HeaderValue> = std::env::var("CORS_ORIGINS")
        .unwrap_or_else(|_| "http://localhost:5173".into())
        .split(',')
        .filter_map(|o| o.trim().parse().ok())
        .collect();
    CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION, "x-user-email".parse().unwrap()])
}

/// Datos públicos que la web necesita para iniciar sesión (no son secretos).
async fn config(axum::extract::State(st): axum::extract::State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "auth_mode": st.auth_mode,
        "cognito": {
            "user_pool_id": std::env::var("COGNITO_USER_POOL_ID").ok(),
            "client_id": std::env::var("COGNITO_CLIENT_ID").ok(),
            "domain": std::env::var("COGNITO_DOMAIN").ok(),
        }
    }))
}
