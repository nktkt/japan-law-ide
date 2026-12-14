//! PostgreSQL JSONB cache for Comparative Global Law API responses (`global_law_cache`).

use lawide_models::{AppError, AppResult};
use serde_json::Value;
use sqlx::{PgPool, Row};

/// Hard cap on cached entries in `global_law_cache` so repeated searches/provisions
/// cannot grow the table unboundedly.
pub const MAX_GLOBAL_LAW_CACHE_ENTRIES: i64 = 500;

/// Maximum serialized JSON payload size stored in a single `global_law_cache` row (2 MiB).
pub const MAX_GLOBAL_LAW_PAYLOAD_BYTES: usize = 2 * 1024 * 1024;

/// Fetch a cached JSON payload and whether it is still fresh (`expires_at > now()`).
///
/// Returns:
/// - `Ok(Some((payload, true)))` on a fresh cache hit
/// - `Ok(Some((payload, false)))` on an expired entry (for stale-if-error fallback)
/// - `Ok(None)` on cache miss
pub async fn get_cached_json(pool: &PgPool, key: &str) -> AppResult<Option<(Value, bool)>> {
    let row = sqlx::query(
        r#"
        SELECT payload, (expires_at > now()) AS is_fresh
        FROM global_law_cache
        WHERE cache_key = $1
        "#,
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::Internal(format!("global_law_cache read failed: {e}")))?;

    match row {
        Some(r) => {
            let payload: Value = r
                .try_get("payload")
                .map_err(|e| AppError::Internal(format!("Invalid JSONB payload: {e}")))?;
            let is_fresh: bool = r.try_get("is_fresh").unwrap_or(false);
            Ok(Some((payload, is_fresh)))
        }
        None => Ok(None),
    }
}

/// Upsert a JSON payload into `global_law_cache` with a TTL in seconds,
/// enforcing per-entry payload size and total table entry limits.
pub async fn set_cached_json(
    pool: &PgPool,
    key: &str,
    endpoint: &str,
    payload: &Value,
    ttl_secs: i64,
) -> AppResult<()> {
    let serialized_len = serde_json::to_vec(payload).map(|v| v.len()).unwrap_or(0);
    if serialized_len > MAX_GLOBAL_LAW_PAYLOAD_BYTES {
        tracing::warn!(
            cache_key = key,
            bytes = serialized_len,
            limit = MAX_GLOBAL_LAW_PAYLOAD_BYTES,
            "Skipping oversized global_law_cache entry"
        );
        return Ok(());
    }

    let ttl_f64 = ttl_secs.max(1) as f64;
    sqlx::query(
        r#"
        INSERT INTO global_law_cache (cache_key, endpoint, payload, expires_at, updated_at)
        VALUES ($1, $2, $3, now() + ($4 * interval '1 second'), now())
        ON CONFLICT (cache_key) DO UPDATE SET
            endpoint   = EXCLUDED.endpoint,
            payload    = EXCLUDED.payload,
            expires_at = EXCLUDED.expires_at,
            updated_at = now()
        "#,
    )
    .bind(key)
    .bind(endpoint)
    .bind(payload)
    .bind(ttl_f64)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("global_law_cache write failed: {e}")))?;

    // Evict expired rows first, then keep only the most recently updated `MAX_GLOBAL_LAW_CACHE_ENTRIES`.
    let _ = sqlx::query("DELETE FROM global_law_cache WHERE expires_at <= now()")
        .execute(pool)
        .await;
    let _ = sqlx::query(
        r#"
        DELETE FROM global_law_cache
        WHERE cache_key IN (
            SELECT cache_key
            FROM global_law_cache
            ORDER BY updated_at DESC, cache_key DESC
            OFFSET $1
        )
        "#,
    )
    .bind(MAX_GLOBAL_LAW_CACHE_ENTRIES)
    .execute(pool)
    .await;

    Ok(())
}

/// Remove a single cache entry (useful for tests or manual invalidation).
pub async fn delete_cached_json(pool: &PgPool, key: &str) -> AppResult<()> {
    sqlx::query("DELETE FROM global_law_cache WHERE cache_key = $1")
        .bind(key)
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("global_law_cache delete failed: {e}")))?;
    Ok(())
}

/// Count total cached entries in `global_law_cache`.
pub async fn count_cached_entries(pool: &PgPool) -> AppResult<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM global_law_cache")
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::Internal(format!("global_law_cache count failed: {e}")))
}
