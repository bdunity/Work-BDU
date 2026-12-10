use bdu_api::app::{AppState, router};
use clap::Parser;

#[derive(Parser)]
#[command(about = "Servidor de la API de BDU")]
struct Args {
    #[arg(long, env = "DATABASE_URL")]
    database_url: String,
    #[arg(long, env = "AUTH_MODE", default_value = "cognito")]
    auth_mode: String,
    #[arg(long, env = "PORT", default_value_t = 8080)]
    port: u16,
    /// Sólo imprime el contrato OpenAPI y termina
    #[arg(long)]
    print_openapi: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn".into()))
        .init();
    if std::env::args().any(|a| a == "--print-openapi") {
        use utoipa::OpenApi;
        println!("{}", bdu_api::openapi::ApiDoc::openapi().to_pretty_json()?);
        return Ok(());
    }
    let args = Args::parse();
    let pool = bdu_api::connect(&args.database_url).await?;
    let app = router(AppState { pool, auth_mode: args.auth_mode });

    #[cfg(feature = "lambda")]
    if std::env::var("AWS_LAMBDA_RUNTIME_API").is_ok() {
        return lambda_http::run(app).await.map_err(|e| anyhow::anyhow!(e));
    }

    let addr = std::net::SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("API escuchando en http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
