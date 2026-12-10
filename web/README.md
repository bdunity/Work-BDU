# bdu-web

Interfaz web de la plataforma de trabajo de BDU. React + TypeScript + Vite.
Consume la API de `api/`; los tipos se generan del contrato OpenAPI (`openapi.json`).

## Correr en local

```bash
npm install
npm run dev        # http://localhost:5173 — redirige /v1 a la API en localhost:8080
```

En local la pantalla de entrada sólo pide un correo (la API corre con `AUTH_MODE=dev`).
En producción se reemplaza por el inicio de sesión de Amazon Cognito.

## Qué incluye

- Barra lateral con espacios de trabajo, carpetas y tableros.
- Vista de tabla por grupos: edición en línea de texto, números, estados, listas, personas,
  fechas, periodos, casillas, ligas, correos, teléfonos; cronómetros en vivo; botones que disparan
  automatizaciones; fila resumen por grupo.
- Vista kanban por cualquier columna de estado (arrastrar para cambiar).
- Detalle del elemento: todos los campos, subelementos, conversación y bitácora.
- Panel de automatizaciones con descripción en español y activar/pausar.
- Avisos (campana).

## Actualizar tipos de la API

```bash
npm run gen:api    # después de copiar openapi.json desde api/
```
