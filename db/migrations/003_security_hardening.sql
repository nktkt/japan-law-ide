-- Japan Law IDE Viewer — Security Hardening Migration
-- Adds TOTP same-window replay guard and owner-scoping columns/indexes.
-- Fully idempotent (safe to re-run against existing databases).

-- 1. TOTP same-window replay prevention (stores the highest accepted RFC 6238 30s time-step).
ALTER TABLE users
    ADD COLUMN IF NOT EXISTS totp_last_used_step BIGINT;

-- 2. Owner scoping on workspace annotations and owner lookup indexes.
ALTER TABLE workspace_annotations
    ADD COLUMN IF NOT EXISTS user_id TEXT;

CREATE INDEX IF NOT EXISTS idx_workspace_projects_user_id
    ON workspace_projects (user_id);

CREATE INDEX IF NOT EXISTS idx_workspace_annotations_user_id
    ON workspace_annotations (user_id);

CREATE INDEX IF NOT EXISTS idx_ai_chat_sessions_user_id
    ON ai_chat_sessions (user_id);
