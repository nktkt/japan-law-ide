//! Full Wave 5 Axum router registration + Auth/2FA/WebAuthn + AI SSE + Activity/Prefs +
//! `/assets` static serving + SPA fallback.

pub mod analytics;
pub mod articles;
pub mod assistant;
pub mod caselaw;
pub mod comparative;
pub mod compliance;
pub mod diagnostics;
pub mod health;
pub mod history;
pub mod laws;
pub mod mishiko;
pub mod preferences;
pub mod search;
pub mod workspace;

use std::sync::Arc;

use axum::{
    extract::State,
    http::Uri,
    middleware,
    response::Response,
    routing::{delete, get, patch, post},
    Router,
};
use lawide_auth::{auth_router, require_auth_middleware, AuthMiddlewareState};
use tower_http::{
    compression::CompressionLayer,
    services::ServeDir,
    trace::TraceLayer,
};

use crate::security::{
    request_guard_middleware, security_headers_middleware, RequestGuardConfig,
};
use crate::state::AppState;
use crate::static_files::{build_cors_layer_for, serve_spa_dir};

async fn app_spa_fallback(State(state): State<Arc<AppState>>, uri: Uri) -> Response {
    serve_spa_dir(&state.config.frontend_dist_dir, &uri).await
}

/// Build the complete production Axum `Router` with all REST & SSE API endpoints,
/// session authentication middleware, Host/Origin request guard, security response headers,
/// CORS, gzip compression (auto-skipped for SSE), tracing, `/assets` static files, and safe
/// SPA fallback.
pub fn build_router(state: Arc<AppState>) -> Router {
    let auth_enabled = state.config.auth_enabled;
    let auth_pool = state.pool.clone();
    let auth_mw_state = AuthMiddlewareState::new(auth_pool.clone(), auth_enabled);
    let trusted_origins = state.config.trusted_origins();
    let guard_config = RequestGuardConfig::new(&state.config.allowed_hosts, &trusted_origins);

    let mut router: Router<Arc<AppState>> = Router::new()
        // Health (1 — public)
        .route("/api/health", get(health::health_check))
        // Laws (2)
        .route("/api/laws", get(laws::list_laws))
        .route("/api/law/toc", get(laws::get_law_toc))
        // Articles (9)
        .route("/api/article", get(articles::get_article))
        .route("/api/hover", get(articles::get_article_hover))
        .route("/api/article/blame", get(articles::get_article_blame))
        .route("/api/article/history", get(articles::get_article_history))
        .route("/api/article/diff", get(articles::get_article_diff))
        .route("/api/article/mishiko", get(articles::get_article_mishiko))
        .route("/api/article/junyo", get(articles::get_article_junyo))
        .route(
            "/api/article/references",
            get(articles::get_article_references),
        )
        .route("/api/article/graph", get(articles::get_article_graph))
        // Mishiko (2)
        .route("/api/mishiko/upcoming", get(mishiko::get_mishiko_upcoming))
        .route("/api/mishiko/calendar", get(mishiko::get_mishiko_calendar))
        // Search (1)
        .route("/api/search", get(search::search_all))
        // Case Law (4)
        .route("/api/cases/stats", get(caselaw::get_caselaw_stats))
        .route("/api/cases", get(caselaw::list_cases))
        .route("/api/case", get(caselaw::get_case_detail))
        .route("/api/article/cases", get(caselaw::get_article_cases))
        // Workspace (10) — Axum 0.8 `{param}` path syntax
        .route(
            "/api/workspace/projects",
            get(workspace::list_projects).post(workspace::create_project),
        )
        .route(
            "/api/workspace/projects/{project_id}",
            patch(workspace::update_project).delete(workspace::delete_project),
        )
        .route(
            "/api/workspace/projects/{project_id}/duplicate",
            post(workspace::duplicate_project),
        )
        .route(
            "/api/workspace/projects/{project_id}/export",
            get(workspace::export_project),
        )
        .route(
            "/api/workspace/annotations",
            get(workspace::list_annotations).post(workspace::create_annotation),
        )
        .route(
            "/api/workspace/annotations/{annotation_id}",
            patch(workspace::update_annotation).delete(workspace::delete_annotation),
        )
        // Compliance (2)
        .route(
            "/api/compliance/presets",
            get(compliance::list_compliance_presets),
        )
        .route("/api/compliance/check", post(compliance::check_compliance))
        // Diagnostics (2)
        .route(
            "/api/article/diagnostics",
            get(diagnostics::get_article_diagnostics),
        )
        .route(
            "/api/diagnostics/overview",
            get(diagnostics::get_diagnostics_overview),
        )
        // Analytics (2)
        .route(
            "/api/analytics/overview",
            get(analytics::analytics_overview),
        )
        .route(
            "/api/analytics/article-trend",
            get(analytics::analytics_article_trend),
        )
        // Assistant v2 (11 — persistent config, sessions CRUD, SSE deep thinking stream)
        .route(
            "/api/assistant/status",
            get(assistant::get_assistant_status),
        )
        .route(
            "/api/assistant/config",
            post(assistant::update_assistant_config),
        )
        .route(
            "/api/assistant/test",
            post(assistant::test_assistant_config),
        )
        .route("/api/assistant/chat", post(assistant::assistant_chat))
        .route(
            "/api/assistant/chat/stream",
            post(assistant::assistant_chat_stream),
        )
        .route(
            "/api/assistant/context-prompt",
            post(assistant::assistant_context_prompt),
        )
        .route(
            "/api/assistant/sessions",
            get(assistant::list_assistant_sessions).post(assistant::create_assistant_session),
        )
        .route(
            "/api/assistant/sessions/{session_id}",
            get(assistant::get_assistant_session)
                .patch(assistant::update_assistant_session)
                .delete(assistant::delete_assistant_session),
        )
        // Activity History (4)
        .route(
            "/api/history",
            get(history::list_history)
                .post(history::create_history)
                .delete(history::clear_history),
        )
        .route("/api/history/{id}", delete(history::delete_history_item))
        // User Reading / UX Preferences (2)
        .route(
            "/api/user/preferences",
            get(preferences::get_user_preferences).put(preferences::save_user_preferences),
        )
        // Bilingual & Comparative (5)
        .route(
            "/api/bilingual/article",
            get(comparative::get_bilingual_article),
        )
        .route(
            "/api/comparative/presets",
            get(comparative::list_comparative_presets),
        )
        .route(
            "/api/comparative/jurisdictions",
            get(comparative::list_comparative_jurisdictions),
        )
        .route(
            "/api/comparative/search",
            get(comparative::search_comparative_law),
        )
        .route(
            "/api/comparative/provision",
            get(comparative::get_comparative_provision),
        );

    let assets_dir = state.config.frontend_dist_dir.join("assets");
    if assets_dir.is_dir() {
        router = router.nest_service("/assets", ServeDir::new(assets_dir));
    }

    router
        .fallback(app_spa_fallback)
        .with_state(state)
        .nest("/api/auth", auth_router(auth_pool, auth_enabled))
        .layer(middleware::from_fn_with_state(
            auth_mw_state,
            require_auth_middleware,
        ))
        // Runs before authentication: rejects DNS-rebinding hosts and cross-origin writes.
        .layer(middleware::from_fn_with_state(
            guard_config,
            request_guard_middleware,
        ))
        .layer(CompressionLayer::new())
        .layer(build_cors_layer_for(&trusted_origins))
        // Outermost (bar tracing) so CORS preflights and rejections carry the headers too.
        .layer(middleware::from_fn(security_headers_middleware))
        .layer(TraceLayer::new_for_http())
}
