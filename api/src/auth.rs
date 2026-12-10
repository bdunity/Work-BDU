//! Identidad del usuario que hace la petición.
//!
//! - `AUTH_MODE=dev` (sólo local): el usuario sale del encabezado `x-user-email`
//!   o de `DEV_USER_EMAIL`. Nunca usar en producción.
//! - `AUTH_MODE=cognito`: pendiente para la siguiente entrega (validar el JWT de
//!   Amazon Cognito contra su JWKS). Mientras no esté, ese modo rechaza todo.

use axum::{extract::FromRequestParts, http::request::Parts};
use uuid::Uuid;

use crate::{app::AppState, error::ApiError, model::User};

#[derive(Debug, Clone)]
pub struct CurrentUser(pub User);

impl CurrentUser {
    pub fn id(&self) -> Uuid {
        self.0.id
    }
    pub fn is_guest(&self) -> bool {
        self.0.kind == "guest"
    }
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        match state.auth_mode.as_str() {
            "dev" => {
                let email = parts
                    .headers
                    .get("x-user-email")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string)
                    .or_else(|| std::env::var("DEV_USER_EMAIL").ok())
                    .ok_or(ApiError::Unauthorized)?
                    .to_lowercase();
                let user = sqlx::query_as::<_, User>(
                    "SELECT id, email, name, kind, photo_url, active FROM users WHERE lower(email) = $1",
                )
                .bind(&email)
                .fetch_optional(&state.pool)
                .await?;
                let user = match user {
                    Some(u) => u,
                    None => {
                        let name = email.split('@').next().unwrap_or("usuario").to_string();
                        sqlx::query_as::<_, User>(
                            "INSERT INTO users (id, email, name, kind) VALUES ($1, $2, $3, $4)
                             RETURNING id, email, name, kind, photo_url, active",
                        )
                        .bind(Uuid::new_v4())
                        .bind(&email)
                        .bind(name)
                        .bind(kind_for(&email))
                        .fetch_one(&state.pool)
                        .await?
                    }
                };
                if !user.active {
                    return Err(ApiError::Forbidden);
                }
                Ok(CurrentUser(user))
            }
            _ => Err(ApiError::Unauthorized),
        }
    }
}

/// Quien entra por primera vez es empleado si su correo es del dominio de BDU
/// (`MEMBER_DOMAINS`, por defecto bdunity.com); cualquier otro entra como invitado.
pub fn kind_for(email: &str) -> &'static str {
    let domains = std::env::var("MEMBER_DOMAINS").unwrap_or_else(|_| "bdunity.com".into());
    let domain = email.rsplit('@').next().unwrap_or_default();
    if domains.split(',').any(|d| d.trim().eq_ignore_ascii_case(domain)) { "member" } else { "guest" }
}
