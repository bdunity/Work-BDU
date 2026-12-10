# Work BDU

Plataforma de trabajo de BDU que reemplaza a monday.com.

El frontend y el backend están separados en dos carpetas, cada una con su propia compilación y despliegue:

| Carpeta | Qué es | Tecnología |
|---|---|---|
| [`api/`](api/) | API, base de datos, automatizaciones e importador desde monday | Rust (axum), PostgreSQL |
| [`web/`](web/) | Interfaz web | React + TypeScript (Vite) |

Se comunican sólo por el contrato OpenAPI (`api` lo publica en `/openapi.json`; `web/openapi.json` es la copia de la que se generan los tipos).

## Arranque rápido en local

```bash
cd api && docker compose up -d && cp .env.example .env && set -a && . ./.env && set +a
cargo run --bin bdu-api            # http://localhost:8080
# en otra terminal
cd web && npm install && npm run dev   # http://localhost:5173
```

Para importar el espacio de IT desde monday, ver [`api/README.md`](api/README.md).

## Publicación en AWS

`infra/` describe todo lo que vive en AWS (Cognito, PostgreSQL en RDS, la API en Lambda y la web en Amplify Hosting) con AWS CDK.
GitHub Actions (`.github/workflows/deploy.yml`) prueba y publica cada cambio que llega a `main`, sin llaves de AWS guardadas:

1. Una sola vez, en la consola de AWS → CloudFormation → *Crear pila*, sube `infra/bootstrap/github-deploy-role.yaml`.
2. Copia la salida `RoleArn` y guárdala en GitHub → Settings → Secrets and variables → Actions → *Variables* como `AWS_ROLE_ARN`.
   Opcional: `ADMIN_EMAILS` (correos con permisos de administración) y `AWS_REGION` (por defecto `us-east-2`, Ohio: la organización de AWS de BDU solo permite esa región).
3. A partir de ahí, cada cambio en `main` se publica solo. La dirección de la web aparece en el resumen de cada ejecución.
