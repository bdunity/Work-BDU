-- Modelo base de la plataforma BDU: espacios de trabajo, carpetas, tableros,
-- grupos, columnas, elementos, valores, actualizaciones y bitácora.

CREATE TABLE users (
    id          UUID PRIMARY KEY,
    email       TEXT NOT NULL UNIQUE,
    name        TEXT NOT NULL,
    -- member = empleado de BDU; guest = cliente o externo (sin costo por licencia)
    kind        TEXT NOT NULL DEFAULT 'member' CHECK (kind IN ('member', 'guest')),
    photo_url   TEXT,
    active      BOOLEAN NOT NULL DEFAULT TRUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE workspaces (
    id          UUID PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT,
    icon        TEXT,
    position    DOUBLE PRECISION NOT NULL DEFAULT 0,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE folders (
    id           UUID PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    position     DOUBLE PRECISION NOT NULL DEFAULT 0
);

CREATE TABLE boards (
    id              UUID PRIMARY KEY,
    workspace_id    UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    folder_id       UUID REFERENCES folders(id) ON DELETE SET NULL,
    name            TEXT NOT NULL,
    description     TEXT,
    -- main = tablero normal; subitems = tablero que guarda las columnas de subelementos
    kind            TEXT NOT NULL DEFAULT 'main' CHECK (kind IN ('main', 'subitems')),
    parent_board_id UUID REFERENCES boards(id) ON DELETE CASCADE,
    -- everyone = todo el equipo; private = sólo suscriptores
    visibility      TEXT NOT NULL DEFAULT 'everyone' CHECK (visibility IN ('everyone', 'private')),
    position        DOUBLE PRECISION NOT NULL DEFAULT 0,
    archived        BOOLEAN NOT NULL DEFAULT FALSE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX boards_workspace_idx ON boards(workspace_id);

CREATE TABLE board_members (
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    user_id  UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role     TEXT NOT NULL DEFAULT 'editor' CHECK (role IN ('owner', 'editor', 'viewer')),
    PRIMARY KEY (board_id, user_id)
);

CREATE TABLE groups (
    id        UUID PRIMARY KEY,
    board_id  UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    name      TEXT NOT NULL,
    color     TEXT NOT NULL DEFAULT '#4f7cff',
    position  DOUBLE PRECISION NOT NULL DEFAULT 0,
    archived  BOOLEAN NOT NULL DEFAULT FALSE
);
CREATE INDEX groups_board_idx ON groups(board_id);

CREATE TABLE columns (
    id        UUID PRIMARY KEY,
    board_id  UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    title     TEXT NOT NULL,
    -- ver src/model.rs ColumnType para la lista de tipos
    type      TEXT NOT NULL,
    settings  JSONB NOT NULL DEFAULT '{}'::jsonb,
    position  DOUBLE PRECISION NOT NULL DEFAULT 0,
    width     INTEGER,
    archived  BOOLEAN NOT NULL DEFAULT FALSE
);
CREATE INDEX columns_board_idx ON columns(board_id);

CREATE TABLE items (
    id             UUID PRIMARY KEY,
    board_id       UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    group_id       UUID REFERENCES groups(id) ON DELETE SET NULL,
    parent_item_id UUID REFERENCES items(id) ON DELETE CASCADE,
    name           TEXT NOT NULL,
    position       DOUBLE PRECISION NOT NULL DEFAULT 0,
    -- número corto y legible por tablero (p. ej. folio de ticket)
    seq            BIGINT,
    created_by     UUID REFERENCES users(id),
    archived       BOOLEAN NOT NULL DEFAULT FALSE,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX items_board_idx ON items(board_id, group_id, position);
CREATE INDEX items_parent_idx ON items(parent_item_id);

CREATE TABLE item_values (
    item_id    UUID NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    column_id  UUID NOT NULL REFERENCES columns(id) ON DELETE CASCADE,
    value      JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by UUID REFERENCES users(id),
    PRIMARY KEY (item_id, column_id)
);
CREATE INDEX item_values_value_idx ON item_values USING GIN (value jsonb_path_ops);

-- Conversación dentro de un elemento (las "actualizaciones")
CREATE TABLE updates (
    id         UUID PRIMARY KEY,
    item_id    UUID NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    parent_id  UUID REFERENCES updates(id) ON DELETE CASCADE,
    author_id  UUID REFERENCES users(id),
    author_name TEXT,
    body       TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX updates_item_idx ON updates(item_id, created_at);

-- Archivos: el contenido vive en S3 (y se sincroniza con SharePoint); aquí sólo metadatos
CREATE TABLE files (
    id          UUID PRIMARY KEY,
    item_id     UUID REFERENCES items(id) ON DELETE CASCADE,
    column_id   UUID REFERENCES columns(id) ON DELETE SET NULL,
    name        TEXT NOT NULL,
    size_bytes  BIGINT,
    mime        TEXT,
    storage_key TEXT,
    source_url  TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE activity_log (
    id         BIGSERIAL PRIMARY KEY,
    board_id   UUID REFERENCES boards(id) ON DELETE CASCADE,
    item_id    UUID REFERENCES items(id) ON DELETE CASCADE,
    actor_id   UUID REFERENCES users(id),
    action     TEXT NOT NULL,
    data       JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX activity_board_idx ON activity_log(board_id, created_at DESC);

-- Reglas "cuando pase X, haz Y" por tablero
CREATE TABLE automations (
    id         UUID PRIMARY KEY,
    board_id   UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    trigger    JSONB NOT NULL,
    actions    JSONB NOT NULL,
    active     BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX automations_board_idx ON automations(board_id);

CREATE TABLE notifications (
    id         UUID PRIMARY KEY,
    user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    item_id    UUID REFERENCES items(id) ON DELETE CASCADE,
    message    TEXT NOT NULL,
    read       BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX notifications_user_idx ON notifications(user_id, read, created_at DESC);

-- Vínculo con el sistema de origen para que la importación sea repetible
CREATE TABLE external_refs (
    source      TEXT NOT NULL,
    entity      TEXT NOT NULL,
    external_id TEXT NOT NULL,
    local_id    UUID NOT NULL,
    PRIMARY KEY (source, entity, external_id)
);
CREATE INDEX external_refs_local_idx ON external_refs(local_id);
