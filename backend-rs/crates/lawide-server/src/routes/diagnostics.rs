//! Legal Linter & Statutory Diagnostics routes (2 endpoints):
//! `GET /api/article/diagnostics`, `GET /api/diagnostics/overview`.

use std::sync::Arc;

use axum::{extract::State, Json};
use lawide_db::GlobalDiagnosticsFilter;
use lawide_models::{
    validate_article_file, AppError, AppResult, ArticleDiagnosticsResponse,
    GlobalDiagnosticsResponse,
};
use lawide_parser::{extract_law_definitions_and_aliases, parse_article};
use serde::Deserialize;

use crate::query::{
    empty_string_as_false, empty_string_as_none, empty_string_as_none_str,
    parse_opt_i64_with_default, AppQuery,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct ArticleDiagnosticsQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
}

#[derive(Debug, Deserialize)]
pub struct DiagnosticsOverviewQuery {
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub category: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub severity: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_false")]
    pub reviewed_only: bool,
    #[serde(default, deserialize_with = "empty_string_as_false")]
    pub drafting_errors_only: bool,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub q: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub law: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub limit: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub offset: Option<i64>,
}

pub async fn get_article_diagnostics(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<ArticleDiagnosticsQuery>,
) -> AppResult<Json<ArticleDiagnosticsResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, true)?;
    let (file_name, file_path) = validate_article_file(&law_dir, &params.file, true)?;

    let state_bg = Arc::clone(&state);
    let lp = law_path.clone();
    let fn_name = file_name.clone();
    let parsed = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let raw_markdown = std::fs::read_to_string(&file_path).map_err(|_| {
            AppError::NotFound(format!("Article not found: {lp}/{fn_name}"))
        })?;
        let (defs, aliases) = extract_law_definitions_and_aliases(
            &law_dir,
            &lp,
            Some(&state_bg.parser_catalog),
        );
        Ok(parse_article(
            &raw_markdown,
            &lp,
            &fn_name,
            &state_bg.parser_catalog,
            &defs,
            &aliases,
        ))
    })
    .await
    .map_err(|e| AppError::Internal(format!("Diagnostics parse worker failed: {e}")))??;

    let resp = lawide_db::get_article_diagnostics(&state.pool, &law_path, &file_name, &parsed).await?;
    Ok(Json(resp))
}

pub async fn get_diagnostics_overview(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<DiagnosticsOverviewQuery>,
) -> AppResult<Json<GlobalDiagnosticsResponse>> {
    let limit = parse_opt_i64_with_default(params.limit, 50, 1, 200, "limit")?;
    let offset = parse_opt_i64_with_default(params.offset, 0, 0, 1_000_000, "offset")?;

    let sev_norm = match params.severity.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let low = raw.to_ascii_lowercase();
            if !matches!(low.as_str(), "error" | "warning" | "info") {
                return Err(AppError::BadRequest(
                    "severity must be one of 'error', 'warning', or 'info'".into(),
                ));
            }
            Some(low)
        }
        None => None,
    };

    let law_norm = match params.law.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let (norm, _) = state.resolve_law(raw, false)?;
            Some(norm)
        }
        None => None,
    };

    let filter = GlobalDiagnosticsFilter {
        category: params.category.as_deref(),
        severity: sev_norm.as_deref(),
        reviewed_only: params.reviewed_only,
        drafting_errors_only: params.drafting_errors_only,
        q: params.q.as_deref(),
        law_path: law_norm.as_deref(),
        limit,
        offset,
    };

    let resp = lawide_db::list_global_diagnostics(&state.pool, &filter).await?;
    Ok(Json(resp))
}
