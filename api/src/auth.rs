//! Identidad del usuario que hace la petición.
//!
//! - `AUTH_MODE=dev` (sólo local): el usuario sale del encabezado `x-user-email`
//!   o de `DEV_USER_EMAIL`. Nunca usar en producción.
//! - `AUTH_MODE=cognito`: la web manda el ID token de Amazon Cognito en
//!   `Authorization: Bearer …`; se valida firma (JWKS del user pool), emisor,
//!   audiencia (app client) y vigencia.
//!
//! En ambos casos, la primera vez que alguien entra se crea su usuario: es del
//! equipo si su correo es de un dominio de `MEMBER_DOMAINS`, y si no, invitado.

use axum::{extract::FromRequestParts, http::request::Parts};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use serde::Deserialize;
use std::{sync::Arc, time::{Duration, Instant}};
use tokio::sync::RwLock;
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
    /// Administradores de la plataforma (`ADMIN_EMAILS`, separados por comas).
    pub fn is_admin(&self) -> bool {
        std::env::var("ADMIN_EMAILS")
            .unwrap_or_default()
            .split(',')
            .any(|e| e.trim().eq_ignore_ascii_case(&self.0.email))
    }
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let (email, name) = match state.auth_mode.as_str() {
            "dev" => {
                let email = parts
                    .headers
                    .get("x-user-email")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string)
                    .or_else(|| std::env::var("DEV_USER_EMAIL").ok())
                    .ok_or(ApiError::Unauthorized)?;
                (email, None)
            }
            "cognito" => {
                let cognito = state.cognito.as_ref().ok_or(ApiError::Unauthorized)?;
                let token = parts
                    .headers
                    .get(axum::http::header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("Bearer "))
                    .ok_or(ApiError::Unauthorized)?;
                let claims = cognito.verify(token).await?;
                if claims.email_verified == Some(false) {
                    return Err(ApiError::Unauthorized);
                }
                (claims.email, claims.name)
            }
            _ => return Err(ApiError::Unauthorized),
        };
        // En producción sólo entran: el equipo (dominio de BDU) y los invitados que alguien dio de alta.
        let invited_only = state.auth_mode == "cognito";
        let user = find_or_create(&state.pool, &email.to_lowercase(), name, invited_only).await?;
        if !user.active {
            return Err(ApiError::Forbidden);
        }
        Ok(CurrentUser(user))
    }
}

async fn find_or_create(
    pool: &sqlx::PgPool,
    email: &str,
    name: Option<String>,
    invited_only: bool,
) -> Result<User, ApiError> {
    if let Some(u) = sqlx::query_as::<_, User>(
        "SELECT id, email, name, kind, photo_url, active FROM users WHERE lower(email) = $1",
    )
    .bind(email)
    .fetch_optional(pool)
    .await?
    {
        return Ok(u);
    }
    if invited_only && kind_for(email) == "guest" {
        return Err(ApiError::Forbidden);
    }
    let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| email.split('@').next().unwrap_or("usuario").to_string());
    Ok(sqlx::query_as::<_, User>(
        "INSERT INTO users (id, email, name, kind) VALUES ($1, $2, $3, $4)
         ON CONFLICT (email) DO UPDATE SET email = EXCLUDED.email
         RETURNING id, email, name, kind, photo_url, active",
    )
    .bind(Uuid::new_v4())
    .bind(email)
    .bind(name)
    .bind(kind_for(email))
    .fetch_one(pool)
    .await?)
}

#[derive(Debug, Deserialize)]
pub struct IdClaims {
    pub email: String,
    pub email_verified: Option<bool>,
    pub name: Option<String>,
    pub token_use: String,
}

/// Verificador de tokens de un user pool de Cognito, con caché de llaves públicas.
pub struct Cognito {
    issuer: String,
    client_id: String,
    http: reqwest::Client,
    jwks: RwLock<Option<(JwkSet, Instant)>>,
}

impl Cognito {
    pub fn new(region: &str, user_pool_id: &str, client_id: &str) -> Arc<Self> {
        Arc::new(Self {
            issuer: format!("https://cognito-idp.{region}.amazonaws.com/{user_pool_id}"),
            client_id: client_id.to_string(),
            http: reqwest::Client::new(),
            jwks: RwLock::new(None),
        })
    }

    pub fn from_env() -> Option<Arc<Self>> {
        let pool = std::env::var("COGNITO_USER_POOL_ID").ok()?;
        let client = std::env::var("COGNITO_CLIENT_ID").ok()?;
        let region = std::env::var("COGNITO_REGION")
            .ok()
            .or_else(|| pool.split('_').next().map(String::from))?;
        Some(Self::new(&region, &pool, &client))
    }

    async fn keys(&self, force: bool) -> Result<JwkSet, ApiError> {
        if !force {
            if let Some((set, at)) = self.jwks.read().await.as_ref() {
                if at.elapsed() < Duration::from_secs(3600) {
                    return Ok(set.clone());
                }
            }
        }
        let url = format!("{}/.well-known/jwks.json", self.issuer);
        let set: JwkSet = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| ApiError::Internal(e.into()))?
            .json()
            .await
            .map_err(|e| ApiError::Internal(e.into()))?;
        *self.jwks.write().await = Some((set.clone(), Instant::now()));
        Ok(set)
    }

    pub async fn verify(&self, token: &str) -> Result<IdClaims, ApiError> {
        let header = decode_header(token).map_err(|_| ApiError::Unauthorized)?;
        let kid = header.kid.ok_or(ApiError::Unauthorized)?;
        let mut set = self.keys(false).await?;
        if set.find(&kid).is_none() {
            // Cognito rotó sus llaves: refrescar una vez.
            set = self.keys(true).await?;
        }
        let jwk = set.find(&kid).ok_or(ApiError::Unauthorized)?;
        let key = DecodingKey::from_jwk(jwk).map_err(|_| ApiError::Unauthorized)?;
        let mut v = Validation::new(Algorithm::RS256);
        v.set_issuer(&[&self.issuer]);
        v.set_audience(&[&self.client_id]);
        let data = decode::<IdClaims>(token, &key, &v).map_err(|_| ApiError::Unauthorized)?;
        if data.claims.token_use != "id" {
            return Err(ApiError::Unauthorized);
        }
        Ok(data.claims)
    }
}

/// Quien entra por primera vez es empleado si su correo es del dominio de BDU
/// (`MEMBER_DOMAINS`, por defecto bdunity.com); cualquier otro entra como invitado.
pub fn kind_for(email: &str) -> &'static str {
    let domains = std::env::var("MEMBER_DOMAINS").unwrap_or_else(|_| "bdunity.com".into());
    let domain = email.rsplit('@').next().unwrap_or_default();
    if domains.split(',').any(|d| d.trim().eq_ignore_ascii_case(domain)) { "member" } else { "guest" }
}
