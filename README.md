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
