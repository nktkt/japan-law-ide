//! PostgreSQL connection pool, schema bootstrap verification, and health/readiness counters.

use std::collections::HashMap;
use std::time::Duration;

use lawide_models::{AppError, AppResult};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};

/// Default Docker Compose PostgreSQL + PGroonga URL (port 5433 avoids host Postgres on 5432).
pub const DEFAULT_DATABASE_URL: &str = "postgres://lawide:lawide@127.0.0.1:5433/lawide";

/// Extract the database name component from a `postgres://` / `postgresql://` URL.
pub fn extract_database_name(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let after_scheme = trimmed
        .strip_prefix("postgres://")
        .or_else(|| trimmed.strip_prefix("postgresql://"))?;
    let slash_idx = after_scheme.find('/')?;
    let rest = &after_scheme[slash_idx + 1..];
    let db = rest
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_matches('/');
    if db.is_empty() {
        None
    } else {
        Some(db.to_string())
    }
}

/// Return true if `url` explicitly targets a dedicated test database (database name ends with
/// `_test` or `-test`, or starts with `test_` or `test-`).
pub fn is_safe_test_database_url(url: &str) -> bool {
    let Some(db_name) = extract_database_name(url) else {
        return false;
    };
    let low = db_name.to_ascii_lowercase();
    low.ends_with("_test")
        || low.ends_with("-test")
        || low.starts_with("test_")
        || low.starts_with("test-")
}

/// Resolve a PostgreSQL URL for integration tests that mutate or clean up tables.
///
/// Prefers `LAWIDE_TEST_DATABASE_URL`, then `TEST_DATABASE_URL`, then `DATABASE_URL`, and
/// REFUSES to run against a non-test database name (such as live `lawide`) unless
/// `LAWIDE_ALLOW_DESTRUCTIVE_TESTS=1` is explicitly set.
pub fn resolve_safe_test_database_url() -> Result<String, String> {
    let url = std::env::var("LAWIDE_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("TEST_DATABASE_URL"))
        .or_else(|_| std::env::var("DATABASE_URL"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "Refusing to run PostgreSQL integration tests against the default live database. \
             Set LAWIDE_TEST_DATABASE_URL=postgres://lawide:lawide@127.0.0.1:5433/lawide_test \
             (database name must end with `_test`/`-test` or start with `test_`)."
                .to_string()
        })?;

    let allow_destructive = std::env::var("LAWIDE_ALLOW_DESTRUCTIVE_TESTS")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    if allow_destructive || is_safe_test_database_url(&url) {
        return Ok(url);
    }

    let db_name = extract_database_name(&url).unwrap_or_else(|| "<unknown>".to_string());
    Err(format!(
        "Refusing to run destructive integration tests against non-test database `{db_name}`. \
         Point LAWIDE_TEST_DATABASE_URL to a dedicated test database (e.g. `.../lawide_test`) \
         so live user/auth/workspace data is never wiped."
    ))
}

/// Expected core tables created by `db/migrations/001_init.sql`.
const REQUIRED_TABLES: &[&str] = &[
    "index_meta",
    "laws",
    "articles",
    "cases",
    "case_citations",
    "statute_refs",
    "diagnostics",
    "workspace_projects",
    "workspace_annotations",
    "global_law_cache",
];

/// Exact live row counts across all PostgreSQL tables.
#[derive(Debug, Clone, Default)]
pub struct LiveTableCounts {
    pub laws: i64,
    pub articles: i64,
    pub cases: i64,
    pub case_citations: i64,
    pub statute_refs: i64,
    pub diagnostics: i64,
    pub diagnostics_reviewed: i64,
    pub diagnostics_drafting_errors: i64,
    pub workspace_projects: i64,
    pub workspace_annotations: i64,
    pub global_law_cache: i64,
}

/// Fast health/readiness summary combining `index_meta` watermarks and table counts.
#[derive(Debug, Clone, Default)]
pub struct DbHealthStats {
    pub db_connected: bool,
    pub schema_ready: bool,
    pub index_ready: bool,
    pub caselaw_index_ready: bool,
    pub crossref_index_ready: bool,
    pub diagnostics_index_ready: bool,
    pub workspace_ready: bool,
    pub laws_count: i64,
    pub articles_count: i64,
    pub cases_count: i64,
    pub statute_refs_count: i64,
    pub diagnostics_count: i64,
    pub diagnostics_reviewed_count: i64,
    pub diagnostics_drafting_error_count: i64,
    pub repo_head: Option<String>,
    pub caselaw_head: Option<String>,
    pub meta: HashMap<String, String>,
}

/// Create a `sqlx::PgPool` configured for LawIDE (`max_connections(20)`).
pub async fn create_pool(database_url: &str) -> AppResult<PgPool> {
    let url = if database_url.trim().is_empty() {
        DEFAULT_DATABASE_URL
    } else {
        database_url.trim()
    };

    PgPoolOptions::new()
        .max_connections(20)
        .min_connections(2)
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(300))
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                // Disable LLVM JIT per connection so PGroonga queries never incur ~25ms JIT compilation overhead
                sqlx::query("SET jit = off").execute(conn).await?;
                Ok(())
            })
        })
        .connect(url)
        .await
        .map_err(|e| AppError::ServiceUnavailable(format!("Failed to connect to PostgreSQL: {e}")))
}

/// Verify that PGroonga extension and all required tables exist in the `public` schema.
pub async fn check_schema_ready(pool: &PgPool) -> AppResult<bool> {
    let ext_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pgroonga')",
    )
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Schema check failed: {e}")))?;

    if !ext_exists {
        return Ok(false);
    }

    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'public'",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Schema table check failed: {e}")))?;

    Ok(REQUIRED_TABLES
        .iter()
        .all(|req| tables.iter().any(|t| t == req)))
}

/// Fetch all key-value entries from `index_meta`.
pub async fn get_meta_map(pool: &PgPool) -> AppResult<HashMap<String, String>> {
    let rows = sqlx::query("SELECT key, value FROM index_meta")
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to read index_meta: {e}")))?;

    let mut map = HashMap::with_capacity(rows.len());
    for row in rows {
        let k: String = row.try_get("key").unwrap_or_default();
        let v: String = row.try_get("value").unwrap_or_default();
        map.insert(k, v);
    }
    Ok(map)
}

/// Fetch a single key from `index_meta`.
pub async fn get_meta(pool: &PgPool, key: &str) -> AppResult<Option<String>> {
    sqlx::query_scalar("SELECT value FROM index_meta WHERE key = $1")
        .bind(key)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to read index_meta[{key}]: {e}")))
}

/// Upsert a key-value pair into `index_meta`.
pub async fn set_meta(pool: &PgPool, key: &str, value: &str) -> AppResult<()> {
    sqlx::query(
        r#"
        INSERT INTO index_meta (key, value, updated_at)
        VALUES ($1, $2, now())
        ON CONFLICT (key) DO UPDATE
        SET value = EXCLUDED.value, updated_at = now()
        "#,
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to write index_meta[{key}]: {e}")))?;
    Ok(())
}

/// Query exact live row counts across all tables in a single database round-trip.
pub async fn get_live_table_counts(pool: &PgPool) -> AppResult<LiveTableCounts> {
    let row = sqlx::query(
        r#"
        SELECT
            (SELECT COUNT(*) FROM laws) AS laws,
            (SELECT COUNT(*) FROM articles) AS articles,
            (SELECT COUNT(*) FROM cases) AS cases,
            (SELECT COUNT(*) FROM case_citations) AS case_citations,
            (SELECT COUNT(*) FROM statute_refs) AS statute_refs,
            (SELECT COUNT(*) FROM diagnostics) AS diagnostics,
            (SELECT COUNT(*) FROM diagnostics WHERE reviewed = TRUE) AS diagnostics_reviewed,
            (SELECT COUNT(*) FROM diagnostics WHERE is_drafting_error = TRUE) AS diagnostics_drafting_errors,
            (SELECT COUNT(*) FROM workspace_projects) AS workspace_projects,
            (SELECT COUNT(*) FROM workspace_annotations) AS workspace_annotations,
            (SELECT COUNT(*) FROM global_law_cache) AS global_law_cache
        "#,
    )
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to query live table counts: {e}")))?;

    Ok(LiveTableCounts {
        laws: row.try_get("laws").unwrap_or(0),
        articles: row.try_get("articles").unwrap_or(0),
        cases: row.try_get("cases").unwrap_or(0),
        case_citations: row.try_get("case_citations").unwrap_or(0),
        statute_refs: row.try_get("statute_refs").unwrap_or(0),
        diagnostics: row.try_get("diagnostics").unwrap_or(0),
        diagnostics_reviewed: row.try_get("diagnostics_reviewed").unwrap_or(0),
        diagnostics_drafting_errors: row.try_get("diagnostics_drafting_errors").unwrap_or(0),
        workspace_projects: row.try_get("workspace_projects").unwrap_or(0),
        workspace_annotations: row.try_get("workspace_annotations").unwrap_or(0),
        global_law_cache: row.try_get("global_law_cache").unwrap_or(0),
    })
}

fn parse_meta_i64(meta: &HashMap<String, String>, key: &str) -> Option<i64> {
    meta.get(key).and_then(|v| v.trim().parse::<i64>().ok())
}

/// Fast (<5ms) health & readiness check combining `index_meta` watermarks and live table fallback.
pub async fn get_health_stats(pool: &PgPool) -> AppResult<DbHealthStats> {
    let schema_ready = match check_schema_ready(pool).await {
        Ok(ok) => ok,
        Err(_) => {
            return Ok(DbHealthStats {
                db_connected: false,
                schema_ready: false,
                ..Default::default()
            });
        }
    };
    if !schema_ready {
        return Ok(DbHealthStats {
            db_connected: true,
            schema_ready: false,
            ..Default::default()
        });
    }

    let meta = get_meta_map(pool).await?;

    let mut laws_count = parse_meta_i64(&meta, "laws_count").unwrap_or(-1);
    let mut articles_count = parse_meta_i64(&meta, "articles_count").unwrap_or(-1);
    let mut cases_count = parse_meta_i64(&meta, "cases_count").unwrap_or(-1);
    let mut statute_refs_count = parse_meta_i64(&meta, "statute_refs_count").unwrap_or(-1);
    let mut diagnostics_count = parse_meta_i64(&meta, "diagnostics_count").unwrap_or(-1);
    let mut diagnostics_reviewed_count =
        parse_meta_i64(&meta, "diagnostics_reviewed_count").unwrap_or(-1);
    let mut diagnostics_drafting_error_count =
        parse_meta_i64(&meta, "diagnostics_drafting_error_count").unwrap_or(-1);

    // If any watermark counter is missing from index_meta, read live table counts once.
    if laws_count < 0
        || articles_count < 0
        || cases_count < 0
        || statute_refs_count < 0
        || diagnostics_count < 0
        || diagnostics_reviewed_count < 0
        || diagnostics_drafting_error_count < 0
    {
        let live = get_live_table_counts(pool).await?;
        if laws_count < 0 {
            laws_count = live.laws;
        }
        if articles_count < 0 {
            articles_count = live.articles;
        }
        if cases_count < 0 {
            cases_count = live.cases;
        }
        if statute_refs_count < 0 {
            statute_refs_count = live.statute_refs;
        }
        if diagnostics_count < 0 {
            diagnostics_count = live.diagnostics;
        }
        if diagnostics_reviewed_count < 0 {
            diagnostics_reviewed_count = live.diagnostics_reviewed;
        }
        if diagnostics_drafting_error_count < 0 {
            diagnostics_drafting_error_count = live.diagnostics_drafting_errors;
        }
    }

    let repo_head = meta
        .get("repo_head")
        .filter(|s| !s.is_empty())
        .cloned();
    let caselaw_head = meta
        .get("caselaw_head")
        .filter(|s| !s.is_empty())
        .cloned();

    Ok(DbHealthStats {
        db_connected: true,
        schema_ready: true,
        index_ready: articles_count > 0,
        caselaw_index_ready: cases_count > 0,
        crossref_index_ready: statute_refs_count > 0,
        diagnostics_index_ready: diagnostics_count > 0,
        workspace_ready: true,
        laws_count,
        articles_count,
        cases_count,
        statute_refs_count,
        diagnostics_count,
        diagnostics_reviewed_count,
        diagnostics_drafting_error_count,
        repo_head,
        caselaw_head,
        meta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_database_name_and_safe_test_db_guard() {
        assert_eq!(
            extract_database_name("postgres://lawide:lawide@127.0.0.1:5433/lawide").as_deref(),
            Some("lawide")
        );
        assert_eq!(
            extract_database_name("postgresql://u:p@localhost:5433/lawide_test?sslmode=disable")
                .as_deref(),
            Some("lawide_test")
        );
        assert_eq!(extract_database_name("postgres://u:p@localhost:5433/"), None);

        assert!(!is_safe_test_database_url(
            "postgres://lawide:lawide@127.0.0.1:5433/lawide"
        ));
        assert!(!is_safe_test_database_url(
            "postgres://lawide:lawide@127.0.0.1:5433/production"
        ));
        assert!(is_safe_test_database_url(
            "postgres://lawide:lawide@127.0.0.1:5433/lawide_test"
        ));
        assert!(is_safe_test_database_url(
            "postgres://lawide:lawide@127.0.0.1:5433/test_lawide"
        ));
        assert!(is_safe_test_database_url(
            "postgres://lawide:lawide@127.0.0.1:5433/lawide-test?connect_timeout=5"
        ));
    }
}
