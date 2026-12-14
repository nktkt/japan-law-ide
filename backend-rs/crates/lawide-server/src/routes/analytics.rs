//! Statute × Case Law Analytics routes (2 endpoints):
//! `GET /api/analytics/overview`, `GET /api/analytics/article-trend`.

use std::sync::Arc;

use axum::{extract::State, Json};
use lawide_models::{
    validate_article_file, AnalyticsOverviewResponse, AppError, AppResult,
    ArticleTrendResponse,
};
use serde::Deserialize;

use crate::query::AppQuery;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct ArticleTrendQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
}

pub async fn analytics_overview(
    State(state): State<Arc<AppState>>,
) -> AppResult<Json<AnalyticsOverviewResponse>> {
    let catalog = Arc::clone(&state.catalog);
    let (top_amended, mishiko_by_month, total_laws, mishiko_laws, mishiko_articles) =
        tokio::task::spawn_blocking(move || {
            let summary = catalog.get_mishiko_summary();
            let top_amended = catalog.top_amended_laws(15);
            let monthly = catalog.mishiko_monthly_metrics();
            (
                top_amended,
                monthly,
                catalog.total_laws() as i64,
                summary.total_laws as i64,
                summary.total_articles as i64,
            )
        })
        .await
        .map_err(|e| AppError::Internal(format!("Analytics catalog worker failed: {e}")))?;

    let resp = lawide_db::get_analytics_overview(
        &state.pool,
        top_amended,
        mishiko_by_month,
        total_laws,
        0, // populated from PostgreSQL snapshot
        mishiko_laws,
        mishiko_articles,
    )
    .await?;

    Ok(Json(resp))
}

pub async fn analytics_article_trend(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<ArticleTrendQuery>,
) -> AppResult<Json<ArticleTrendResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, false)?;
    let (file_name, _) = validate_article_file(&law_dir, &params.file, false)?;

    let resp = lawide_db::get_article_trend(&state.pool, &law_path, &file_name, None).await?;
    Ok(Json(resp))
}
