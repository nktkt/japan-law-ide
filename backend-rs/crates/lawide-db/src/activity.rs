//! Persistent PostgreSQL Search & Operation Activity History (`user_activity_logs`).
//!
//! Records user searches, article/case opens, AI queries, and tool actions with
//! 15-second consecutive deduplication and automatic per-user capping (1,000 rows).

use std::sync::OnceLock;

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use lawide_models::{
    ActivityLogCreateRequest, ActivityLogItem, ActivityLogListResponse, AppError, AppResult,
};
use regex::Regex;
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, QueryBuilder, Row};
use unicode_normalization::UnicodeNormalization;

/// Maximum number of retained activity log rows per user.
pub const MAX_ACTIVITY_ROWS_PER_USER: i64 = 1_000;
/// Window (seconds) within which identical consecutive entries are deduplicated.
pub const DEDUP_WINDOW_SECONDS: i64 = 15;

const MAX_KIND_LEN: usize = 32;
const MAX_ACTION_LEN: usize = 64;
const MAX_TITLE_LEN: usize = 300;
const MAX_QUERY_LEN: usize = 500;
const MAX_PATH_LEN: usize = 256;
const MAX_METADATA_BYTES: usize = 4 * 1024;

fn control_all_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\x00-\x1f\x7f]").unwrap())
}

fn clean_text(raw: &str, max_len: usize) -> String {
    let normalized: String = raw.nfc().collect();
    let cleaned = control_all_re().replace_all(&normalized, "");
    let trimmed = cleaned.trim();
    if trimmed.chars().count() > max_len {
        trimmed.chars().take(max_len).collect::<String>().trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn clean_opt(raw: Option<&str>, max_len: usize) -> Option<String> {
    raw.map(|s| clean_text(s, max_len))
        .filter(|s| !s.is_empty())
}

fn escape_ilike(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn format_ts(ts: DateTime<Utc>) -> String {
    ts.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn row_to_activity_item(row: &sqlx::postgres::PgRow) -> ActivityLogItem {
    let created_at: DateTime<Utc> = row
        .try_get::<DateTime<Utc>, _>("created_at")
        .unwrap_or_else(|_| Utc::now());
    let metadata: Value = row
        .try_get::<Value, _>("metadata")
        .unwrap_or_else(|_| json!({}));

    ActivityLogItem {
        id: row.try_get("id").unwrap_or_default(),
        kind: row.try_get("kind").unwrap_or_default(),
        action: row.try_get("action").unwrap_or_default(),
        title: row.try_get("title").unwrap_or_default(),
        query_text: row.try_get("query_text").ok().flatten(),
        target_kind: row.try_get("target_kind").ok().flatten(),
        law_path: row.try_get("law_path").ok().flatten(),
        file: row.try_get("file").ok().flatten(),
        case_id: row.try_get("case_id").ok().flatten(),
        metadata,
        created_at: format_ts(created_at),
    }
}

/// Record a user activity log entry, deduplicating identical consecutive entries
/// within 15 seconds and keeping at most `MAX_ACTIVITY_ROWS_PER_USER` (1,000) rows per user.
pub async fn record_activity(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    req: &ActivityLogCreateRequest,
) -> AppResult<ActivityLogItem> {
    let user_id = clean_opt(user_id_opt, 128);
    let kind = clean_text(&req.kind, MAX_KIND_LEN).to_ascii_lowercase();
    if kind.is_empty() {
        return Err(AppError::BadRequest("kind is required".into()));
    }
    let action = clean_text(&req.action, MAX_ACTION_LEN);
    if action.is_empty() {
        return Err(AppError::BadRequest("action is required".into()));
    }

    let query_text = clean_opt(req.query_text.as_deref(), MAX_QUERY_LEN);
    let target_kind = clean_opt(req.target_kind.as_deref(), 32).map(|s| s.to_ascii_lowercase());
    let law_path = clean_opt(req.law_path.as_deref(), MAX_PATH_LEN);
    let file = clean_opt(req.file.as_deref(), MAX_PATH_LEN);
    let case_id = clean_opt(req.case_id.as_deref(), 128);

    let mut title = clean_text(&req.title, MAX_TITLE_LEN);
    if title.is_empty() {
        if let Some(ref q) = query_text {
            title = q.clone();
        } else if let Some(ref cid) = case_id {
            title = format!("判例 {cid}");
        } else if let (Some(ref lp), Some(ref fl)) = (&law_path, &file) {
            title = format!("{lp}/{fl}");
        } else {
            title = action.clone();
        }
    }

    let metadata = if req.metadata.is_object() {
        // The request body limit alone would allow megabytes of JSON per row
        // (x MAX_ACTIVITY_ROWS_PER_USER rows, all returned by the history listing).
        let encoded_len = serde_json::to_vec(&req.metadata).map(|v| v.len()).unwrap_or(usize::MAX);
        if encoded_len > MAX_METADATA_BYTES {
            return Err(AppError::BadRequest(format!(
                "metadata is too large (max {MAX_METADATA_BYTES} bytes)"
            )));
        }
        req.metadata.clone()
    } else {
        json!({})
    };

    // Check most recent entry for this user to deduplicate rapid consecutive duplicates within 15s
    let latest_row = sqlx::query(
        r#"
        SELECT id, kind, action, title, query_text, target_kind,
               law_path, file, case_id, metadata, created_at
        FROM user_activity_logs
        WHERE user_id IS NOT DISTINCT FROM $1
        ORDER BY created_at DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(&user_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to check latest activity log: {e}")))?;

    if let Some(ref prev) = latest_row {
        let prev_ts: DateTime<Utc> = prev
            .try_get("created_at")
            .unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
        let age = Utc::now().signed_duration_since(prev_ts);
        if age <= Duration::seconds(DEDUP_WINDOW_SECONDS) && age >= Duration::seconds(-5) {
            let prev_item = row_to_activity_item(prev);
            if prev_item.kind == kind
                && prev_item.action == action
                && prev_item.title == title
                && prev_item.query_text == query_text
                && prev_item.target_kind == target_kind
                && prev_item.law_path == law_path
                && prev_item.file == file
                && prev_item.case_id == case_id
            {
                return Ok(prev_item);
            }
        }
    }

    let inserted = sqlx::query(
        r#"
        INSERT INTO user_activity_logs (
            user_id, kind, action, title, query_text, target_kind,
            law_path, file, case_id, metadata
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING id, kind, action, title, query_text, target_kind,
                  law_path, file, case_id, metadata, created_at
        "#,
    )
    .bind(&user_id)
    .bind(&kind)
    .bind(&action)
    .bind(&title)
    .bind(&query_text)
    .bind(&target_kind)
    .bind(&law_path)
    .bind(&file)
    .bind(&case_id)
    .bind(&metadata)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to insert activity log: {e}")))?;

    // Cap per-user history cleanly at MAX_ACTIVITY_ROWS_PER_USER
    let _ = sqlx::query(
        r#"
        DELETE FROM user_activity_logs
        WHERE id IN (
            SELECT id
            FROM user_activity_logs
            WHERE user_id IS NOT DISTINCT FROM $1
            ORDER BY created_at DESC, id DESC
            OFFSET $2
        )
        "#,
    )
    .bind(&user_id)
    .bind(MAX_ACTIVITY_ROWS_PER_USER)
    .execute(pool)
    .await;

    Ok(row_to_activity_item(&inserted))
}

/// List user activity history entries, filterable by `kind` and keyword `q`, newest first.
pub async fn list_activity(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    kind_opt: Option<&str>,
    q_opt: Option<&str>,
    limit: i64,
    offset: i64,
) -> AppResult<ActivityLogListResponse> {
    let user_id = clean_opt(user_id_opt, 128);
    let kind_filter = clean_opt(kind_opt, MAX_KIND_LEN)
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s != "all");
    let limit = limit.clamp(1, 500);
    let offset = offset.max(0);

    let tokens: Vec<String> = q_opt
        .map(|s| clean_text(s, MAX_QUERY_LEN))
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.split(|c: char| c.is_whitespace() || c == '\u{3000}')
                .filter(|t| !t.is_empty())
                .map(|t| format!("%{}%", escape_ilike(t)))
                .collect()
        })
        .unwrap_or_default();

    // Count query
    let mut count_qb: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT COUNT(*) FROM user_activity_logs WHERE user_id IS NOT DISTINCT FROM ",
    );
    count_qb.push_bind(user_id.clone());

    if let Some(ref k) = kind_filter {
        count_qb.push(" AND kind = ").push_bind(k.clone());
    }
    for tok in &tokens {
        count_qb
            .push(" AND (title ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR COALESCE(query_text, '') ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR COALESCE(law_path, '') ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR COALESCE(file, '') ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR COALESCE(case_id, '') ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR action ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\')");
    }

    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to count activity logs: {e}")))?;

    // Data query
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"
        SELECT id, kind, action, title, query_text, target_kind,
               law_path, file, case_id, metadata, created_at
        FROM user_activity_logs
        WHERE user_id IS NOT DISTINCT FROM 
        "#,
    );
    qb.push_bind(user_id);

    if let Some(ref k) = kind_filter {
        qb.push(" AND kind = ").push_bind(k.clone());
    }
    for tok in &tokens {
        qb.push(" AND (title ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR COALESCE(query_text, '') ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR COALESCE(law_path, '') ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR COALESCE(file, '') ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR COALESCE(case_id, '') ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\' OR action ILIKE ")
            .push_bind(tok.clone())
            .push(" ESCAPE '\\')");
    }

    qb.push(" ORDER BY created_at DESC, id DESC LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset);

    let rows = qb
        .build()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to list activity logs: {e}")))?;

    let items = rows.iter().map(row_to_activity_item).collect();
    Ok(ActivityLogListResponse { total, items })
}

/// Delete a single activity log entry by ID (scoped to the user if provided).
pub async fn delete_activity(pool: &PgPool, id: i64) -> AppResult<i64> {
    if id <= 0 {
        return Err(AppError::BadRequest("Invalid activity id".into()));
    }
    let deleted: Option<i64> =
        sqlx::query_scalar("DELETE FROM user_activity_logs WHERE id = $1 RETURNING id")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to delete activity log: {e}")))?;

    deleted.ok_or_else(|| AppError::NotFound(format!("Activity log not found: {id}")))
}

/// Delete a single activity log entry by ID scoped to `user_id_opt`.
pub async fn delete_activity_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    id: i64,
) -> AppResult<i64> {
    if id <= 0 {
        return Err(AppError::BadRequest("Invalid activity id".into()));
    }
    let user_id = clean_opt(user_id_opt, 128);
    let deleted: Option<i64> = sqlx::query_scalar(
        "DELETE FROM user_activity_logs WHERE id = $1 AND user_id IS NOT DISTINCT FROM $2 RETURNING id",
    )
    .bind(id)
    .bind(&user_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to delete activity log: {e}")))?;

    deleted.ok_or_else(|| AppError::NotFound(format!("Activity log not found: {id}")))
}

/// Clear all activity logs for a user (optionally restricted to a specific `kind`).
pub async fn clear_activity(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    kind_opt: Option<&str>,
) -> AppResult<i64> {
    let user_id = clean_opt(user_id_opt, 128);
    let kind_filter = clean_opt(kind_opt, MAX_KIND_LEN)
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s != "all");

    let res = if let Some(ref k) = kind_filter {
        sqlx::query(
            "DELETE FROM user_activity_logs WHERE user_id IS NOT DISTINCT FROM $1 AND kind = $2",
        )
        .bind(&user_id)
        .bind(k)
        .execute(pool)
        .await
    } else {
        sqlx::query("DELETE FROM user_activity_logs WHERE user_id IS NOT DISTINCT FROM $1")
            .bind(&user_id)
            .execute(pool)
            .await
    }
    .map_err(|e| AppError::Internal(format!("Failed to clear activity logs: {e}")))?;

    Ok(res.rows_affected() as i64)
}
