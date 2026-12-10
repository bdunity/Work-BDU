//! Importa un espacio de trabajo de monday.com a la base de BDU.
//!
//! Ejemplos:
//!   bdu-import --workspace-id 310506                         # usa MONDAY_TOKEN
//!   bdu-import --from-dir ./snapshot-it --automations seeds/it-automations.json
use clap::Parser;

#[derive(Parser)]
#[command(about = "Importa un espacio de trabajo de monday.com (sólo lectura en monday)")]
struct Args {
    #[arg(long, env = "DATABASE_URL")]
    database_url: String,
    /// Token personal de la API de monday (sólo se usa para leer)
    #[arg(long, env = "MONDAY_TOKEN")]
    monday_token: Option<String>,
    /// Id del espacio de trabajo de monday (IT = 310506)
    #[arg(long)]
    workspace_id: Option<String>,
    /// Importar desde respuestas JSON ya descargadas en lugar de llamar a la API
    #[arg(long)]
    from_dir: Option<std::path::PathBuf>,
    /// Guardar lo descargado de la API en este directorio (para repetir sin llamar a monday)
    #[arg(long)]
    save_to: Option<std::path::PathBuf>,
    /// Archivo con las automatizaciones traducidas
    #[arg(long)]
    automations: Option<std::path::PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info,sqlx=warn").init();
    let a = Args::parse();
    let snap = match (&a.from_dir, &a.monday_token, &a.workspace_id) {
        (Some(dir), _, _) => bdu_api::import::load_snapshot_dir(dir)?,
        (None, Some(token), Some(ws)) => {
            let snap = bdu_api::import::MondayApi::new(token.clone()).fetch_workspace(ws).await?;
            if let Some(out) = &a.save_to {
                std::fs::create_dir_all(out)?;
                let v = serde_json::json!({"workspaces": snap.workspaces, "folders": snap.folders,
                    "users": snap.users, "boards": snap.boards});
                std::fs::write(out.join(format!("workspace-{ws}.json")), serde_json::to_vec(&v)?)?;
            }
            snap
        }
        _ => anyhow::bail!("indica --from-dir, o --workspace-id con MONDAY_TOKEN"),
    };
    let seed = match &a.automations {
        Some(p) => Some(serde_json::from_str(&std::fs::read_to_string(p)?)?),
        None => None,
    };
    let pool = bdu_api::connect(&a.database_url).await?;
    let rep = bdu_api::import::import(&pool, &snap, seed.as_ref()).await?;
    println!(
        "Importado: {} tableros, {} grupos, {} columnas, {} elementos, {} subelementos, {} valores, {} actualizaciones, {} personas, {} automatizaciones",
        rep.boards, rep.groups, rep.columns, rep.items, rep.subitems, rep.values, rep.updates, rep.users, rep.automations
    );
    for w in &rep.warnings {
        println!("  aviso: {w}");
    }
    Ok(())
}
