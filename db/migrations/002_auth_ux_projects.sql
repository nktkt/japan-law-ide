-- Japan Law IDE Viewer — Wave 5 Migration: Auth, 2FA/WebAuthn, Persistent AI, Activity Logs, Preferences & Upgraded Projects
-- Safe to re-run (idempotent DDL).

-- ---------------------------------------------------------------------------
-- 1. Authentication, Setup Keys, Sessions, TOTP 2FA & WebAuthn / FIDO2
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS users (
    id                 TEXT PRIMARY KEY,
    username           TEXT UNIQUE,
    display_name       TEXT NOT NULL DEFAULT '管理者',
    password_hash      TEXT,
    role               TEXT NOT NULL DEFAULT 'admin',
    totp_enabled       BOOLEAN NOT NULL DEFAULT FALSE,
    totp_secret_enc    TEXT,
    totp_backup_hashes TEXT[] NOT NULL DEFAULT '{}',
    setup_completed    BOOLEAN NOT NULL DEFAULT FALSE,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS auth_setup_keys (
    id         TEXT PRIMARY KEY,
    key_hash   TEXT NOT NULL UNIQUE,
    key_hint   TEXT NOT NULL,
    used_at    TIMESTAMPTZ,
    user_id    TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_auth_setup_keys_unused
    ON auth_setup_keys (created_at DESC) WHERE used_at IS NULL;

CREATE TABLE IF NOT EXISTS auth_sessions (
    id           TEXT PRIMARY KEY,
    token_hash   TEXT NOT NULL UNIQUE,
    user_id      TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    user_agent   TEXT NOT NULL DEFAULT '',
    ip_addr      TEXT NOT NULL DEFAULT '',
    expires_at   TIMESTAMPTZ NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_auth_sessions_user_id
    ON auth_sessions (user_id);

CREATE INDEX IF NOT EXISTS idx_auth_sessions_expires_at
    ON auth_sessions (expires_at);

CREATE TABLE IF NOT EXISTS auth_pending_2fa (
    id         TEXT PRIMARY KEY,
    token_hash TEXT NOT NULL UNIQUE,
    user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_auth_pending_2fa_user_id
    ON auth_pending_2fa (user_id);

CREATE INDEX IF NOT EXISTS idx_auth_pending_2fa_expires_at
    ON auth_pending_2fa (expires_at);

CREATE TABLE IF NOT EXISTS user_webauthn_credentials (
    id            TEXT PRIMARY KEY,
    user_id       TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    credential_id TEXT NOT NULL UNIQUE,
    label         TEXT NOT NULL DEFAULT 'セキュリティキー',
    passkey_json  JSONB NOT NULL,
    transports    TEXT[] NOT NULL DEFAULT '{}',
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at  TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_user_webauthn_credentials_user_id
    ON user_webauthn_credentials (user_id);

CREATE TABLE IF NOT EXISTS webauthn_challenges (
    id         TEXT PRIMARY KEY,
    user_id    TEXT,
    flow       TEXT NOT NULL,
    state_json JSONB NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_webauthn_challenges_expires_at
    ON webauthn_challenges (expires_at);

-- ---------------------------------------------------------------------------
-- 2. Persistent AI Provider Config & Chat History
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS ai_provider_configs (
    id              TEXT PRIMARY KEY,
    user_id         TEXT,
    active_provider TEXT NOT NULL DEFAULT 'local',
    active_model    TEXT NOT NULL DEFAULT 'grounded-rag-v1',
    base_url        TEXT NOT NULL DEFAULT '',
    temperature     DOUBLE PRECISION NOT NULL DEFAULT 0.2,
    thinking_mode   TEXT NOT NULL DEFAULT 'balanced',
    api_keys_enc    JSONB NOT NULL DEFAULT '{}',
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_ai_provider_configs_user_id
    ON ai_provider_configs (user_id);

CREATE TABLE IF NOT EXISTS ai_chat_sessions (
    id          TEXT PRIMARY KEY,
    user_id     TEXT,
    project_id  TEXT,
    title       TEXT NOT NULL,
    target_kind TEXT NOT NULL DEFAULT 'article',
    law_path    TEXT,
    file        TEXT,
    case_id     TEXT,
    archived    BOOLEAN NOT NULL DEFAULT FALSE,
    pinned      BOOLEAN NOT NULL DEFAULT FALSE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_ai_chat_sessions_user_updated
    ON ai_chat_sessions (user_id, pinned DESC, updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_ai_chat_sessions_project_id
    ON ai_chat_sessions (project_id);

CREATE TABLE IF NOT EXISTS ai_chat_messages (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL REFERENCES ai_chat_sessions(id) ON DELETE CASCADE,
    role            TEXT NOT NULL,
    action          TEXT,
    content         TEXT NOT NULL,
    thinking_text   TEXT,
    thinking_steps  JSONB NOT NULL DEFAULT '[]',
    citations       JSONB NOT NULL DEFAULT '[]',
    provider_used   TEXT,
    model_used      TEXT,
    fallback_notice TEXT,
    latency_ms      INT NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_ai_chat_messages_session_created
    ON ai_chat_messages (session_id, created_at ASC);

-- ---------------------------------------------------------------------------
-- 3. Search & Operation Activity History
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS user_activity_logs (
    id          BIGSERIAL PRIMARY KEY,
    user_id     TEXT,
    kind        TEXT NOT NULL,
    action      TEXT NOT NULL,
    title       TEXT NOT NULL DEFAULT '',
    query_text  TEXT,
    target_kind TEXT,
    law_path    TEXT,
    file        TEXT,
    case_id     TEXT,
    metadata    JSONB NOT NULL DEFAULT '{}',
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_user_activity_logs_created_at
    ON user_activity_logs (created_at DESC);

CREATE INDEX IF NOT EXISTS idx_user_activity_logs_kind_created_at
    ON user_activity_logs (kind, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_user_activity_logs_user_created_at
    ON user_activity_logs (user_id, created_at DESC);

-- ---------------------------------------------------------------------------
-- 4. User Reading / UX Preferences
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS user_preferences (
    user_id    TEXT PRIMARY KEY,
    prefs      JSONB NOT NULL DEFAULT '{}',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- ---------------------------------------------------------------------------
-- 5. Upgraded Project Management Columns
-- ---------------------------------------------------------------------------
ALTER TABLE workspace_projects ADD COLUMN IF NOT EXISTS archived BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE workspace_projects ADD COLUMN IF NOT EXISTS pinned BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE workspace_projects ADD COLUMN IF NOT EXISTS archived_at TEXT;
ALTER TABLE workspace_projects ADD COLUMN IF NOT EXISTS user_id TEXT;

CREATE INDEX IF NOT EXISTS idx_workspace_projects_archived_pinned
    ON workspace_projects (archived, pinned DESC, updated_at DESC);
