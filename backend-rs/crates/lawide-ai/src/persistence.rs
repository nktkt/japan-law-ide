//! PostgreSQL persistence layer for AI provider configuration (`ai_provider_configs`)
//! and chat history (`ai_chat_sessions`, `ai_chat_messages`).

use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::{DateTime, SecondsFormat, Utc};
use lawide_models::{
    AppError, AppResult, AssistantAction, AssistantCitation, AssistantHistoryMessage,
    AssistantProvider, AssistantRole, ChatMessageRecord, ChatSessionCreateRequest,
    ChatSessionDetailResponse, ChatSessionListResponse, ChatSessionSummary,
    ChatSessionUpdateRequest, ThinkingMode, ThinkingStep,
};
use regex::Regex;
use serde_json::{Map, Value};
use sqlx::{PgPool, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::crypto::{decrypt_secret, encrypt_secret};

pub const GLOBAL_CONFIG_ID: &str = "global";
const MAX_TITLE_CHARS: usize = 120;
const PREVIEW_MAX_CHARS: usize = 96;

fn ctrl_chars_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\x00-\x1f\x7f]").unwrap())
}

fn md_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^(?:#{1,6}\s+|>\s*|[-*+]\s+)").unwrap())
}

fn ws_collapse_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").unwrap())
}

fn fmt_ts(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn clip_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let head: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", head.trim_end())
}

pub fn sanitize_session_title(raw: &str) -> String {
    let no_ctrl = ctrl_chars_re().replace_all(raw, " ");
    let collapsed = ws_collapse_re().replace_all(&no_ctrl, " ");
    clip_chars(collapsed.trim(), MAX_TITLE_CHARS)
}

pub fn make_message_preview(content: &str) -> String {
    let cleaned = md_prefix_re().replace_all(content, "");
    let collapsed = ws_collapse_re().replace_all(&cleaned, " ");
    clip_chars(collapsed.trim(), PREVIEW_MAX_CHARS)
}

pub fn action_label_ja(action: AssistantAction) -> &'static str {
    match action {
        AssistantAction::Explain => "構造解説",
        AssistantAction::AmendmentImpact => "法改正・実務影響",
        AssistantAction::CaseSummary => "判例要約",
        AssistantAction::TranslateEn => "英訳・英語解説",
        AssistantAction::Custom => "カスタム質問",
    }
}

/// Generate a crisp Japanese title for an auto-created chat session.
pub fn generate_session_title(
    context_title: &str,
    action: AssistantAction,
    question: &str,
) -> String {
    let q_clean = sanitize_session_title(question);
    if action == AssistantAction::Custom && !q_clean.is_empty() {
        return clip_chars(&q_clean, 28);
    }
    let ctx_clean = sanitize_session_title(context_title);
    let act_lbl = action_label_ja(action);
    if !ctx_clean.is_empty() {
        format!("{} — {act_lbl}", clip_chars(&ctx_clean, 36))
    } else if !q_clean.is_empty() {
        clip_chars(&q_clean, 28)
    } else {
        format!("リーガルAI — {act_lbl}")
    }
}

// ---------------------------------------------------------------------------
// 1. Persisted AI Provider Configuration (`ai_provider_configs`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct PersistedProviderConfig {
    pub id: String,
    pub user_id: Option<String>,
    pub provider: AssistantProvider,
    pub model: String,
    pub base_url: String,
    pub temperature: f64,
    pub thinking_mode: ThinkingMode,
    pub api_keys: HashMap<AssistantProvider, String>,
}

/// Load persisted AI configuration from `ai_provider_configs`, preferring `id = 'global'`
/// (or a specific `user_id` if provided). Decrypts stored AES-256-GCM API keys.
pub async fn load_provider_config(
    pool: &PgPool,
    user_id: Option<&str>,
) -> AppResult<Option<PersistedProviderConfig>> {
    let row_opt = if let Some(uid) = user_id.map(str::trim).filter(|s| !s.is_empty()) {
        sqlx::query(
            r#"
            SELECT id, user_id, active_provider, active_model, base_url,
                   temperature, thinking_mode, api_keys_enc
            FROM ai_provider_configs
            WHERE user_id = $1 OR id = $2
            ORDER BY (user_id = $1) DESC, (id = $2) DESC, updated_at DESC
            LIMIT 1
            "#,
        )
        .bind(uid)
        .bind(GLOBAL_CONFIG_ID)
        .fetch_optional(pool)
        .await
    } else {
        sqlx::query(
            r#"
            SELECT id, user_id, active_provider, active_model, base_url,
                   temperature, thinking_mode, api_keys_enc
            FROM ai_provider_configs
            ORDER BY (id = $1) DESC, updated_at DESC
            LIMIT 1
            "#,
        )
        .bind(GLOBAL_CONFIG_ID)
        .fetch_optional(pool)
        .await
    }
    .map_err(|e| AppError::Internal(format!("Failed to load ai_provider_configs: {e}")))?;

    let Some(row) = row_opt else {
        return Ok(None);
    };

    let id: String = row.get("id");
    let uid: Option<String> = row.get("user_id");
    let provider_str: String = row.get("active_provider");
    let model: String = row.get("active_model");
    let base_url: String = row.get("base_url");
    let temperature: f64 = row.get("temperature");
    let thinking_str: String = row.get("thinking_mode");
    let keys_json: Value = row.get("api_keys_enc");

    let provider = AssistantProvider::from_str_opt(&provider_str).unwrap_or(AssistantProvider::Local);
    let thinking_mode = ThinkingMode::from_str_lossy(&thinking_str);

    let mut api_keys: HashMap<AssistantProvider, String> = HashMap::new();
    if let Some(obj) = keys_json.as_object() {
        for (k, v) in obj {
            let Some(p) = AssistantProvider::from_str_opt(k) else {
                continue;
            };
            let Some(enc_str) = v.as_str() else {
                continue;
            };
            if enc_str.trim().is_empty() {
                continue;
            }
            match decrypt_secret(enc_str) {
                Ok(plain) if !plain.trim().is_empty() => {
                    api_keys.insert(p, plain);
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(
                        provider = k,
                        error = %err,
                        "Could not decrypt persisted AI API key; skipping entry"
                    );
                }
            }
        }
    }

    Ok(Some(PersistedProviderConfig {
        id,
        user_id: uid,
        provider,
        model,
        base_url,
        temperature,
        thinking_mode,
        api_keys,
    }))
}

/// Encrypt all configured API keys with AES-256-GCM and upsert the AI configuration
/// row in `ai_provider_configs`.
#[allow(clippy::too_many_arguments)]
pub async fn save_provider_config(
    pool: &PgPool,
    config_id: &str,
    user_id: Option<&str>,
    provider: AssistantProvider,
    model: &str,
    base_url: &str,
    temperature: f64,
    thinking_mode: ThinkingMode,
    api_keys: &HashMap<AssistantProvider, String>,
) -> AppResult<()> {
    let mut enc_map = Map::new();
    for (p, plain) in api_keys {
        let trimmed = plain.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cipher = encrypt_secret(trimmed)
            .map_err(|e| AppError::Internal(format!("Failed to encrypt API key: {e}")))?;
        enc_map.insert(p.as_str().to_string(), Value::String(cipher));
    }
    let enc_json = Value::Object(enc_map);

    sqlx::query(
        r#"
        INSERT INTO ai_provider_configs
            (id, user_id, active_provider, active_model, base_url, temperature, thinking_mode, api_keys_enc, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now())
        ON CONFLICT (id) DO UPDATE SET
            user_id         = COALESCE(EXCLUDED.user_id, ai_provider_configs.user_id),
            active_provider = EXCLUDED.active_provider,
            active_model    = EXCLUDED.active_model,
            base_url        = EXCLUDED.base_url,
            temperature     = EXCLUDED.temperature,
            thinking_mode   = EXCLUDED.thinking_mode,
            api_keys_enc    = EXCLUDED.api_keys_enc,
            updated_at      = now()
        "#,
    )
    .bind(config_id)
    .bind(user_id.map(str::trim).filter(|s| !s.is_empty()))
    .bind(provider.as_str())
    .bind(model)
    .bind(base_url)
    .bind(temperature)
    .bind(thinking_mode.as_str())
    .bind(sqlx::types::Json(enc_json))
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to persist ai_provider_configs: {e}")))?;

    Ok(())
}

// ---------------------------------------------------------------------------
// 2. Persistent Chat Sessions & Messages (`ai_chat_sessions` / `ai_chat_messages`)
// ---------------------------------------------------------------------------

fn row_to_session_summary(row: &sqlx::postgres::PgRow) -> ChatSessionSummary {
    let created_at: DateTime<Utc> = row.get("created_at");
    let updated_at: DateTime<Utc> = row.get("updated_at");
    let raw_preview: Option<String> = row.try_get("last_message_content").ok().flatten();
    let preview = raw_preview
        .as_deref()
        .map(make_message_preview)
        .unwrap_or_default();

    ChatSessionSummary {
        id: row.get("id"),
        project_id: row.get("project_id"),
        title: row.get("title"),
        target_kind: row.get("target_kind"),
        law_path: row.get("law_path"),
        file: row.get("file"),
        case_id: row.get("case_id"),
        archived: row.get("archived"),
        pinned: row.get("pinned"),
        message_count: row.try_get::<i64, _>("message_count").unwrap_or(0),
        last_message_preview: preview,
        created_at: fmt_ts(created_at),
        updated_at: fmt_ts(updated_at),
    }
}

fn row_to_chat_message(row: &sqlx::postgres::PgRow) -> ChatMessageRecord {
    let created_at: DateTime<Utc> = row.get("created_at");
    let steps_val: Value = row.get("thinking_steps");
    let cites_val: Value = row.get("citations");
    let thinking_steps: Vec<ThinkingStep> =
        serde_json::from_value(steps_val).unwrap_or_default();
    let citations: Vec<AssistantCitation> =
        serde_json::from_value(cites_val).unwrap_or_default();
    let latency_ms: i32 = row.get("latency_ms");

    ChatMessageRecord {
        id: row.get("id"),
        session_id: row.get("session_id"),
        role: row.get("role"),
        action: row.get("action"),
        content: row.get("content"),
        thinking_text: row.get("thinking_text"),
        thinking_steps,
        citations,
        provider_used: row.get("provider_used"),
        model_used: row.get("model_used"),
        fallback_notice: row.get("fallback_notice"),
        latency_ms: latency_ms as i64,
        created_at: fmt_ts(created_at),
    }
}

/// List persisted chat sessions ordered by `pinned DESC, updated_at DESC`, with message counts
/// and last-message previews.
pub async fn list_sessions(
    pool: &PgPool,
    user_id: Option<&str>,
    project_id: Option<&str>,
    include_archived: bool,
) -> AppResult<ChatSessionListResponse> {
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"
        SELECT
            s.id,
            s.project_id,
            s.title,
            s.target_kind,
            s.law_path,
            s.file,
            s.case_id,
            s.archived,
            s.pinned,
            s.created_at,
            s.updated_at,
            COALESCE(agg.msg_count, 0)::BIGINT AS message_count,
            last_msg.content AS last_message_content
        FROM ai_chat_sessions s
        LEFT JOIN (
            SELECT session_id, COUNT(*)::BIGINT AS msg_count
            FROM ai_chat_messages
            GROUP BY session_id
        ) agg ON agg.session_id = s.id
        LEFT JOIN LATERAL (
            SELECT content
            FROM ai_chat_messages m
            WHERE m.session_id = s.id
            ORDER BY m.created_at DESC, m.id DESC
            LIMIT 1
        ) last_msg ON TRUE
        WHERE 1=1
        "#,
    );

    if let Some(uid) = user_id.map(str::trim).filter(|s| !s.is_empty()) {
        if uid == "default" {
            qb.push(" AND (s.user_id = ");
            qb.push_bind(uid);
            qb.push(" OR s.user_id IS NULL)");
        } else {
            qb.push(" AND s.user_id = ");
            qb.push_bind(uid);
        }
    }

    if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
        qb.push(" AND s.project_id = ");
        qb.push_bind(pid);
    }

    if !include_archived {
        qb.push(" AND s.archived = FALSE");
    }

    qb.push(" ORDER BY s.pinned DESC, s.updated_at DESC, s.created_at DESC LIMIT 200");

    let rows = qb
        .build()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to list ai_chat_sessions: {e}")))?;

    let items: Vec<ChatSessionSummary> = rows.iter().map(row_to_session_summary).collect();
    let total = items.len() as i64;
    Ok(ChatSessionListResponse { total, items })
}

/// Fetch a single `ChatSessionSummary` by ID (including message count & preview).
pub async fn get_session_summary(
    pool: &PgPool,
    session_id: &str,
) -> AppResult<Option<ChatSessionSummary>> {
    get_session_summary_for_user(pool, session_id, None).await
}

/// Fetch a single `ChatSessionSummary` by ID scoped to `user_id` when present.
pub async fn get_session_summary_for_user(
    pool: &PgPool,
    session_id: &str,
    user_id: Option<&str>,
) -> AppResult<Option<ChatSessionSummary>> {
    let clean_uid = user_id.map(str::trim).filter(|s| !s.is_empty());
    let row_opt = sqlx::query(
        r#"
        SELECT
            s.id,
            s.project_id,
            s.title,
            s.target_kind,
            s.law_path,
            s.file,
            s.case_id,
            s.archived,
            s.pinned,
            s.created_at,
            s.updated_at,
            COALESCE((SELECT COUNT(*)::BIGINT FROM ai_chat_messages m WHERE m.session_id = s.id), 0) AS message_count,
            (SELECT m.content FROM ai_chat_messages m WHERE m.session_id = s.id ORDER BY m.created_at DESC, m.id DESC LIMIT 1) AS last_message_content
        FROM ai_chat_sessions s
        WHERE s.id = $1
          AND ($2::text IS NULL OR s.user_id = $2 OR ($2 = 'default' AND s.user_id IS NULL))
        "#,
    )
    .bind(session_id)
    .bind(clean_uid)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to fetch chat session: {e}")))?;

    Ok(row_opt.as_ref().map(row_to_session_summary))
}

/// Create a new persisted chat session in `ai_chat_sessions`.
#[allow(clippy::too_many_arguments)]
pub async fn create_session(
    pool: &PgPool,
    user_id: Option<&str>,
    project_id: Option<&str>,
    title: &str,
    target_kind: &str,
    law_path: Option<&str>,
    file: Option<&str>,
    case_id: Option<&str>,
) -> AppResult<ChatSessionSummary> {
    let id = Uuid::new_v4().to_string();
    let clean_title = {
        let s = sanitize_session_title(title);
        if s.is_empty() {
            "新しいチャット".to_string()
        } else {
            s
        }
    };
    let clean_target = if target_kind.trim().eq_ignore_ascii_case("case") {
        "case"
    } else {
        "article"
    };
    let clean_uid = user_id.map(str::trim).filter(|s| !s.is_empty());
    let clean_pid = project_id.map(str::trim).filter(|s| !s.is_empty());
    let clean_law = law_path.map(str::trim).filter(|s| !s.is_empty());
    let clean_file = file.map(str::trim).filter(|s| !s.is_empty());
    let clean_case = case_id.map(str::trim).filter(|s| !s.is_empty());

    let row = sqlx::query(
        r#"
        INSERT INTO ai_chat_sessions
            (id, user_id, project_id, title, target_kind, law_path, file, case_id, archived, pinned, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, FALSE, FALSE, now(), now())
        RETURNING id, project_id, title, target_kind, law_path, file, case_id, archived, pinned, created_at, updated_at
        "#,
    )
    .bind(&id)
    .bind(clean_uid)
    .bind(clean_pid)
    .bind(&clean_title)
    .bind(clean_target)
    .bind(clean_law)
    .bind(clean_file)
    .bind(clean_case)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to create ai_chat_session: {e}")))?;

    Ok(row_to_session_summary(&row))
}

/// Create a session directly from `ChatSessionCreateRequest`.
pub async fn create_session_from_request(
    pool: &PgPool,
    user_id: Option<&str>,
    req: &ChatSessionCreateRequest,
) -> AppResult<ChatSessionSummary> {
    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("新しいチャット");
    create_session(
        pool,
        user_id,
        req.project_id.as_deref(),
        title,
        &req.target_kind,
        req.law_path.as_deref(),
        req.file.as_deref(),
        req.case_id.as_deref(),
    )
    .await
}

/// Fetch full session metadata + chronological list of messages.
pub async fn get_session_detail(
    pool: &PgPool,
    session_id: &str,
) -> AppResult<ChatSessionDetailResponse> {
    get_session_detail_for_user(pool, session_id, None).await
}

/// Fetch full session metadata + chronological list of messages scoped to `user_id`.
pub async fn get_session_detail_for_user(
    pool: &PgPool,
    session_id: &str,
    user_id: Option<&str>,
) -> AppResult<ChatSessionDetailResponse> {
    let sid = session_id.trim();
    if sid.is_empty() {
        return Err(AppError::BadRequest("session_id is required".to_string()));
    }
    let Some(mut session) = get_session_summary_for_user(pool, sid, user_id).await? else {
        return Err(AppError::NotFound(format!("Chat session not found: {sid}")));
    };

    let rows = sqlx::query(
        r#"
        SELECT id, session_id, role, action, content, thinking_text,
               thinking_steps, citations, provider_used, model_used,
               fallback_notice, latency_ms, created_at
        FROM ai_chat_messages
        WHERE session_id = $1
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(sid)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to load ai_chat_messages: {e}")))?;

    let messages: Vec<ChatMessageRecord> = rows.iter().map(row_to_chat_message).collect();
    session.message_count = messages.len() as i64;
    if let Some(last) = messages.last() {
        session.last_message_preview = make_message_preview(&last.content);
    }

    Ok(ChatSessionDetailResponse { session, messages })
}

/// Update session title, project link, archive state, or pin state.
pub async fn update_session(
    pool: &PgPool,
    session_id: &str,
    req: &ChatSessionUpdateRequest,
) -> AppResult<ChatSessionSummary> {
    update_session_for_user(pool, session_id, None, req).await
}

/// Update session metadata scoped to `user_id`.
pub async fn update_session_for_user(
    pool: &PgPool,
    session_id: &str,
    user_id: Option<&str>,
    req: &ChatSessionUpdateRequest,
) -> AppResult<ChatSessionSummary> {
    let sid = session_id.trim();
    if sid.is_empty() {
        return Err(AppError::BadRequest("session_id is required".to_string()));
    }
    let Some(existing) = get_session_summary_for_user(pool, sid, user_id).await? else {
        return Err(AppError::NotFound(format!("Chat session not found: {sid}")));
    };

    let new_title = match req.title.as_deref() {
        Some(raw) => {
            let cleaned = sanitize_session_title(raw);
            if cleaned.is_empty() {
                return Err(AppError::BadRequest(
                    "Session title cannot be empty".to_string(),
                ));
            }
            cleaned
        }
        None => existing.title.clone(),
    };

    let new_project_id: Option<String> = match req.project_id.as_deref() {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        None => existing.project_id.clone(),
    };

    let new_archived = req.archived.unwrap_or(existing.archived);
    let new_pinned = req.pinned.unwrap_or(existing.pinned);
    let clean_uid = user_id.map(str::trim).filter(|s| !s.is_empty());

    let res = sqlx::query(
        r#"
        UPDATE ai_chat_sessions
        SET title = $2,
            project_id = $3,
            archived = $4,
            pinned = $5,
            updated_at = now()
        WHERE id = $1
          AND ($6::text IS NULL OR user_id = $6 OR ($6 = 'default' AND user_id IS NULL))
        "#,
    )
    .bind(sid)
    .bind(&new_title)
    .bind(new_project_id.as_deref())
    .bind(new_archived)
    .bind(new_pinned)
    .bind(clean_uid)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to update ai_chat_session: {e}")))?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Chat session not found: {sid}")));
    }

    get_session_summary_for_user(pool, sid, user_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Chat session not found: {sid}")))
}

/// Permanently delete a chat session (cascading to all its messages).
pub async fn delete_session(pool: &PgPool, session_id: &str) -> AppResult<()> {
    delete_session_for_user(pool, session_id, None).await
}

/// Permanently delete a chat session scoped to `user_id`.
pub async fn delete_session_for_user(
    pool: &PgPool,
    session_id: &str,
    user_id: Option<&str>,
) -> AppResult<()> {
    let sid = session_id.trim();
    if sid.is_empty() {
        return Err(AppError::BadRequest("session_id is required".to_string()));
    }
    let clean_uid = user_id.map(str::trim).filter(|s| !s.is_empty());
    let res = sqlx::query(
        r#"
        DELETE FROM ai_chat_sessions
        WHERE id = $1
          AND ($2::text IS NULL OR user_id = $2 OR ($2 = 'default' AND user_id IS NULL))
        "#,
    )
    .bind(sid)
    .bind(clean_uid)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to delete ai_chat_session: {e}")))?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Chat session not found: {sid}")));
    }
    Ok(())
}

/// Check whether a chat session row exists.
pub async fn session_exists(pool: &PgPool, session_id: &str) -> AppResult<bool> {
    session_exists_for_user(pool, session_id, None).await
}

/// Check whether a chat session row exists and belongs to `user_id`.
pub async fn session_exists_for_user(
    pool: &PgPool,
    session_id: &str,
    user_id: Option<&str>,
) -> AppResult<bool> {
    let clean_uid = user_id.map(str::trim).filter(|s| !s.is_empty());
    let exists: Option<i32> = sqlx::query_scalar(
        r#"
        SELECT 1 FROM ai_chat_sessions
        WHERE id = $1
          AND ($2::text IS NULL OR user_id = $2 OR ($2 = 'default' AND user_id IS NULL))
        "#,
    )
    .bind(session_id)
    .bind(clean_uid)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to check chat session: {e}")))?;
    Ok(exists.is_some())
}

/// Load the most recent messages of a session as `AssistantHistoryMessage`s for multi-turn prompts.
pub async fn load_recent_history(
    pool: &PgPool,
    session_id: &str,
    limit: i64,
) -> Vec<AssistantHistoryMessage> {
    let Ok(rows) = sqlx::query(
        r#"
        SELECT role, content
        FROM (
            SELECT role, content, created_at, id
            FROM ai_chat_messages
            WHERE session_id = $1
            ORDER BY created_at DESC, id DESC
            LIMIT $2
        ) sub
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(session_id)
    .bind(limit)
    .fetch_all(pool)
    .await
    else {
        return Vec::new();
    };

    rows.into_iter()
        .map(|row| {
            let role_s: String = row.get("role");
            let role = if role_s.eq_ignore_ascii_case("assistant") {
                AssistantRole::Assistant
            } else {
                AssistantRole::User
            };
            AssistantHistoryMessage {
                role,
                content: row.get("content"),
            }
        })
        .collect()
}

/// Parameters for persisting a chat message row into `ai_chat_messages`.
pub struct NewChatMessage<'a> {
    pub session_id: &'a str,
    pub role: &'a str,
    pub action: Option<&'a str>,
    pub content: &'a str,
    pub thinking_text: Option<&'a str>,
    pub thinking_steps: &'a [ThinkingStep],
    pub citations: &'a [AssistantCitation],
    pub provider_used: Option<&'a str>,
    pub model_used: Option<&'a str>,
    pub fallback_notice: Option<&'a str>,
    pub latency_ms: i64,
}

/// Insert a message into `ai_chat_messages`, bump `ai_chat_sessions.updated_at`, and return the new message ID.
pub async fn append_chat_message(pool: &PgPool, msg: &NewChatMessage<'_>) -> AppResult<String> {
    let msg_id = Uuid::new_v4().to_string();
    let steps_json = serde_json::to_value(msg.thinking_steps).unwrap_or(Value::Array(Vec::new()));
    let cites_json = serde_json::to_value(msg.citations).unwrap_or(Value::Array(Vec::new()));
    let latency_i32 = msg.latency_ms.clamp(0, i32::MAX as i64) as i32;

    sqlx::query(
        r#"
        INSERT INTO ai_chat_messages
            (id, session_id, role, action, content, thinking_text, thinking_steps, citations,
             provider_used, model_used, fallback_notice, latency_ms, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, now())
        "#,
    )
    .bind(&msg_id)
    .bind(msg.session_id)
    .bind(msg.role)
    .bind(msg.action)
    .bind(msg.content)
    .bind(msg.thinking_text)
    .bind(sqlx::types::Json(steps_json))
    .bind(sqlx::types::Json(cites_json))
    .bind(msg.provider_used)
    .bind(msg.model_used)
    .bind(msg.fallback_notice)
    .bind(latency_i32)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to persist ai_chat_message: {e}")))?;

    let _ = sqlx::query("UPDATE ai_chat_sessions SET updated_at = now() WHERE id = $1")
        .bind(msg.session_id)
        .execute(pool)
        .await;

    Ok(msg_id)
}
