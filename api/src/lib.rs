pub mod app;
pub mod auth;
pub mod automations;
pub mod error;
pub mod import;
pub mod model;
pub mod openapi;
pub mod routes;
pub mod secrets;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub async fn connect(url: &str) -> anyhow::Result<sqlx::PgPool> {
    let pool = sqlx::postgres::PgPoolOptions::new().max_connections(10).connect(url).await?;
    MIGRATOR.run(&pool).await?;
    Ok(pool)
}
