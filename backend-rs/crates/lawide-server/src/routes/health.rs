//! Health check route (`GET /api/health`).

use std::sync::Arc;

use axum::{extract::State, Json};
use lawide_models::{AppResult, HealthResponse};

use crate::state::AppState;

pub async fn health_check(State(state): State<Arc<AppState>>) -> AppResult<Json<HealthResponse>> {
    let repo_ready = state.git.is_repo_ready();

    let (mishiko_laws_count, mishiko_articles_count, repo_head, mishiko_head) = if repo_ready {
        let state_bg = Arc::clone(&state);
        tokio::task::spawn_blocking(move || {
            let summary = state_bg.catalog.get_mishiko_summary();
            let head_main = state_bg.git.repo_head();
            let head_mishiko = state_bg.git.mishiko_head();
            (
                summary.total_laws as i64,
                summary.total_articles as i64,
                head_main,
                head_mishiko,
            )
        })
        .await
        .unwrap_or((0, 0, None, None))
    } else {
        (0, 0, None, None)
    };

    let db_stats = lawide_db::get_health_stats(&state.pool)
        .await
        .unwrap_or_default();

    let catalog_laws = state.catalog.total_laws() as i64;
    let total_laws = if catalog_laws > 0 {
        catalog_laws
    } else {
        db_stats.laws_count
    };

    let caselaw_ready = state.caselaw_ready;
    let caselaw_index_ready = db_stats.caselaw_index_ready;
    let total_cases = if caselaw_ready {
        db_stats.cases_count
    } else {
        0
    };
    let caselaw_head = if caselaw_ready {
        state.caselaw_head.clone().or(db_stats.caselaw_head)
    } else {
        None
    };

    let crossref_index_ready = db_stats.crossref_index_ready;
    let total_cross_refs = if crossref_index_ready {
        db_stats.statute_refs_count
    } else {
        0
    };

    let diagnostics_index_ready = db_stats.diagnostics_index_ready;
    let total_diagnostics = if diagnostics_index_ready {
        db_stats.diagnostics_count
    } else {
        0
    };

    Ok(Json(HealthResponse {
        status: if repo_ready { "ok" } else { "degraded" }.to_string(),
        repo_ready,
        index_ready: db_stats.index_ready,
        total_laws,
        mishiko_laws_count,
        mishiko_articles_count,
        repo_head,
        mishiko_head,
        caselaw_ready,
        caselaw_index_ready,
        total_cases,
        caselaw_head,
        crossref_index_ready,
        total_cross_refs,
        diagnostics_index_ready,
        total_diagnostics,
        workspace_ready: db_stats.workspace_ready,
        assistant_ready: state.assistant.is_ready(),
        comparative_ready: state.comparative.is_ready(),
        glossary_terms_count: state.comparative.glossary_terms_count() as i64,
    }))
}
