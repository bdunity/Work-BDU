use bdu_api::app::{AppState, router};
use clap::Parser;

#[derive(Parser)]
#[command(about = "Servidor de la API de BDU")]
struct Args {
    #[arg(long, env = "DATABASE_URL")]
    database_url: Option<String>,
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
    if args.auth_mode == "dev" && std::env::var("AWS_LAMBDA_RUNTIME_API").is_ok() {
        anyhow::bail!("AUTH_MODE=dev no se permite en AWS");
    }

    // En Lambda la extensión de secretos sólo responde después de la fase de arranque,
    // así que la conexión a la base se arma con la primera petición y se reutiliza.
    #[cfg(feature = "lambda")]
    if std::env::var("AWS_LAMBDA_RUNTIME_API").is_ok() {
        use std::sync::Arc;
        use tower::ServiceExt;
        let args = Arc::new(args);
        let cell = Arc::new(tokio::sync::OnceCell::<axum::Router>::new());
        let svc = lambda_http::service_fn(move |req: lambda_http::Request| {
            let (args, cell) = (args.clone(), cell.clone());
            async move {
                let app = cell.get_or_try_init(|| build_app(&args)).await.map_err(|e| {
                    tracing::error!("no se pudo iniciar la API: {e:#}");
                    lambda_http::Error::from(format!("{e:#}"))
                })?;
                let resp = app.clone().oneshot(req.map(axum::body::Body::new)).await?;
                Ok::<_, lambda_http::Error>(resp)
            }
        });
        return lambda_http::run(svc).await.map_err(|e| anyhow::anyhow!(e));
    }

    let app = build_app(&args).await?;
    let addr = std::net::SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("API escuchando en http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn build_app(args: &Args) -> anyhow::Result<axum::Router> {
    let url = match &args.database_url {
        Some(u) => u.clone(),
        None => bdu_api::secrets::database_url_from_secret().await?,
    };
    let pool = bdu_api::connect(&url).await?;
    let cognito = bdu_api::auth::Cognito::from_env();
    if args.auth_mode == "cognito" && cognito.is_none() {
        anyhow::bail!("AUTH_MODE=cognito requiere COGNITO_USER_POOL_ID y COGNITO_CLIENT_ID");
    }
    Ok(router(AppState { pool, auth_mode: args.auth_mode.clone(), cognito }))
}
