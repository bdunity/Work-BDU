# bdu-api

API de la plataforma de trabajo de BDU (reemplazo de monday.com). Rust + axum + PostgreSQL.
El frontend vive en la carpeta `web/` y consume el contrato OpenAPI que publica esta API.

## Qué incluye esta primera entrega

- **Modelo**: espacios de trabajo → carpetas → tableros → grupos → elementos (con subelementos),
  columnas tipadas y valores en JSON validados por tipo (`src/model.rs`).
- **API REST** bajo `/v1` (ver `GET /openapi.json`): tableros, grupos, columnas, elementos,
  valores, botones, conversación, bitácora, miembros, avisos y automatizaciones.
- **Permisos**: el equipo ve los tableros abiertos; los invitados (clientes) sólo los tableros
  donde están dados de alta, y sólo pueden editar si su rol es `editor`.
- **Automatizaciones** (`src/automations.rs`): al crear, al cambiar un estado o al pulsar un botón →
  fijar valores, mover de grupo, asignar, iniciar/detener cronómetros, avisar, crear elementos.
  Las programadas se guardan y las ejecutará el programador (pendiente).
- **Importador desde monday** (`src/import.rs`, binario `bdu-import`): sólo lee de monday y es
  repetible (no duplica). Las automatizaciones de IT están traducidas en `seeds/it-automations.json`.

## Correr en local

```bash
docker compose up -d                       # PostgreSQL
cp .env.example .env && set -a && . ./.env && set +a
cargo run --bin bdu-api                    # http://localhost:8080 (aplica migraciones solo)
```

Importar el espacio de IT de monday (necesita un token personal de monday con permiso de lectura):

```bash
cargo run --bin bdu-import -- --workspace-id 310506 \
  --automations seeds/it-automations.json --save-to ./snapshot-it
# Repetir sin llamar a monday:
cargo run --bin bdu-import -- --from-dir ./snapshot-it --automations seeds/it-automations.json
```

`snapshot*/` está en `.gitignore`: contiene datos reales de BDU y sus clientes.

## Pruebas

```bash
cargo test
```

## Contrato con el frontend

```bash
cargo run --bin bdu-api -- --print-openapi > ../web/openapi.json
cd ../web && npm run gen:api
```

## Pendiente (siguientes entregas)

- Inicio de sesión con Amazon Cognito (`AUTH_MODE=cognito`) y despliegue en Lambda (`--features lambda`).
- Programador de automatizaciones (EventBridge) y envío de avisos por correo con Resend.
- Copia de archivos de monday a S3 / SharePoint (hoy se guardan nombre y liga).
- Formularios públicos para levantar tickets, servidor MCP para Claude/ChatGPT.
