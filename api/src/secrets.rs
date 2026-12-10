//! Lectura de secretos en AWS Lambda mediante la extensión "Parameters and Secrets"
//! (escucha en localhost:2773 y guarda en caché). Así la contraseña de la base de
//! datos no aparece en las variables de entorno de la función.

use anyhow::{Context, Result, anyhow};
use serde_json::Value;

pub async fn get_secret_json(secret_id: &str) -> Result<Value> {
    let port = std::env::var("PARAMETERS_SECRETS_EXTENSION_HTTP_PORT").unwrap_or_else(|_| "2773".into());
    let token = std::env::var("AWS_SESSION_TOKEN").context("falta AWS_SESSION_TOKEN")?;
    let url = format!("http://localhost:{port}/secretsmanager/get?secretId={}", urlencode(secret_id));
    // La extensión tarda unos milisegundos en arrancar junto con la función.
    let mut last = None;
    for _ in 0..20 {
        match reqwest::Client::new().get(&url).header("X-Aws-Parameters-Secrets-Token", &token).send().await {
            Ok(r) if r.status().is_success() => {
                let body: Value = r.json().await?;
                let s = body["SecretString"].as_str().ok_or_else(|| anyhow!("secreto sin SecretString"))?;
                return Ok(serde_json::from_str(s)?);
            }
            Ok(r) => last = Some(anyhow!("la extensión respondió {}", r.status())),
            Err(e) => last = Some(e.into()),
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Err(last.unwrap_or_else(|| anyhow!("no se pudo leer el secreto")))
}

/// Arma DATABASE_URL a partir del secreto que crea RDS (`DB_SECRET_ARN`).
pub async fn database_url_from_secret() -> Result<String> {
    let arn = std::env::var("DB_SECRET_ARN").context("falta DATABASE_URL o DB_SECRET_ARN")?;
    let s = get_secret_json(&arn).await?;
    let f = |k: &str| s[k].as_str().map(String::from).or_else(|| s[k].as_u64().map(|n| n.to_string()));
    Ok(format!(
        "postgres://{}:{}@{}:{}/{}?sslmode=require",
        urlencode(&f("username").context("username")?),
        urlencode(&f("password").context("password")?),
        f("host").context("host")?,
        f("port").unwrap_or_else(|| "5432".into()),
        f("dbname").unwrap_or_else(|| "bdu".into()),
    ))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}
