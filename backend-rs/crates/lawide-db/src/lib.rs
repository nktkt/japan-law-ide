//! PostgreSQL (PGroonga + sqlx) Data Layer & Dual-Mode High-Speed Bulk Ingester for Japan Law IDE Viewer.

pub mod activity;
pub mod analytics;
pub mod caselaw;
pub mod crossref;
pub mod diagnostics;
pub mod global_cache;
pub mod ingest;
pub mod pool;
pub mod preferences;
pub mod search;
pub mod text_utils;
pub mod workspace;

pub use activity::{
    clear_activity, delete_activity, delete_activity_for_user, list_activity, record_activity,
    DEDUP_WINDOW_SECONDS, MAX_ACTIVITY_ROWS_PER_USER,
};
pub use analytics::{get_analytics_overview, get_article_trend, invalidate_analytics_cache};
pub use caselaw::{
    get_article_cases, get_case_row, get_case_row_by_id_or_path, get_caselaw_stats,
    get_related_cases, invalidate_caselaw_stats_cache, list_cases, CaseListQuery,
};
pub use crossref::{
    build_article_graph, get_cross_law_incoming, is_junyo_context, ArticleGraphParams,
};
pub use diagnostics::{
    compute_article_complexity_and_lints, get_article_diagnostics,
    get_article_vulnerability_flags, invalidate_diagnostics_cache, list_global_diagnostics,
    GlobalDiagnosticsFilter,
};
pub use global_cache::{
    count_cached_entries, delete_cached_json, get_cached_json, set_cached_json,
};
pub use ingest::{
    check_already_synced, ingest_from_repos, ingest_from_sqlite_cache, IngestReport,
};
pub use pool::{
    check_schema_ready, create_pool, extract_database_name, get_health_stats,
    get_live_table_counts, get_meta, get_meta_map, is_safe_test_database_url,
    resolve_safe_test_database_url, set_meta, DbHealthStats, LiveTableCounts,
    DEFAULT_DATABASE_URL,
};
pub use preferences::{get_preferences, sanitize_preferences, save_preferences, DEFAULT_PREFS_USER_ID};
pub use search::{search, search_articles, search_cases, search_laws};
pub use sqlx::PgPool;
pub use workspace::{
    create_annotation, create_annotation_for_user, create_project, create_project_for_user,
    delete_annotation, delete_annotation_for_user, delete_project, delete_project_for_user,
    duplicate_project, ensure_default_project, export_project, export_project_for_user,
    get_project, get_project_for_user, list_annotations, list_projects, list_projects_for_user,
    render_markdown_with_chats, update_annotation, update_annotation_for_user, update_project,
    update_project_for_user, AnnotationListFilter,
};
