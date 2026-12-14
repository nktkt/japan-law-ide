//! Bilingual JP/EN Glossary & Comparative Global Law routes (5 endpoints):
//! `GET /api/bilingual/article`, `GET /api/comparative/presets`,
//! `GET /api/comparative/jurisdictions`, `GET /api/comparative/search`,
//! `GET /api/comparative/provision`.

use std::sync::Arc;

use axum::{extract::State, Json};
use lawide_models::{
    validate_article_file, AppError, AppResult, BilingualArticleResponse,
    ComparativeJurisdictionsResponse, ComparativePresetsResponse, ComparativeProvisionResponse,
    ComparativeSearchResponse,
};
use serde::Deserialize;

use crate::query::{
    empty_string_as_none, empty_string_as_none_str, parse_opt_i64_with_default, AppQuery,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct BilingualArticleQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
}

#[derive(Debug, Deserialize)]
pub struct ComparativeSearchQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub jurisdiction: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct ComparativeProvisionQuery {
    #[serde(default)]
    pub path: String,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub date: Option<String>,
}

pub async fn get_bilingual_article(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<BilingualArticleQuery>,
) -> AppResult<Json<BilingualArticleResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, false)?;
    let (file_name, file_path) = validate_article_file(&law_dir, &params.file, false)?;

    let state_bg = Arc::clone(&state);
    let resp = tokio::task::spawn_blocking(move || -> AppResult<BilingualArticleResponse> {
        if !file_path.is_file() {
            return Err(AppError::NotFound(format!(
                "Article not found: {law_path}/{file_name}"
            )));
        }
        let raw_markdown = std::fs::read_to_string(&file_path).map_err(|_| {
            AppError::NotFound(format!("Article not found: {law_path}/{file_name}"))
        })?;
        let law_title = state_bg.get_or_synthetic_law(&law_path).title;
        Ok(state_bg.comparative.get_bilingual_article_from_markdown(
            &law_path,
            &file_name,
            &raw_markdown,
            &law_title,
        ))
    })
    .await
    .map_err(|e| AppError::Internal(format!("Bilingual worker failed: {e}")))??;

    Ok(Json(resp))
}

pub async fn list_comparative_presets(
    State(state): State<Arc<AppState>>,
) -> AppResult<Json<ComparativePresetsResponse>> {
    Ok(Json(state.comparative.get_presets()))
}

pub async fn list_comparative_jurisdictions(
    State(state): State<Arc<AppState>>,
) -> AppResult<Json<ComparativeJurisdictionsResponse>> {
    let resp = state.comparative.get_jurisdictions(Some(&state.pool)).await;
    Ok(Json(resp))
}

pub async fn search_comparative_law(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<ComparativeSearchQuery>,
) -> AppResult<Json<ComparativeSearchResponse>> {
    if params.q.trim().is_empty() {
        return Err(AppError::BadRequest("Missing search query 'q'".into()));
    }
    let jurisdiction = if params.jurisdiction.trim().is_empty() {
        "united-states"
    } else {
        params.jurisdiction.trim()
    };
    let limit = parse_opt_i64_with_default(params.limit, 30, 1, 50, "limit")? as i32;

    let resp = state
        .comparative
        .search_global_law(Some(&state.pool), &params.q, jurisdiction, limit)
        .await?;
    Ok(Json(resp))
}

pub async fn get_comparative_provision(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<ComparativeProvisionQuery>,
) -> AppResult<Json<ComparativeProvisionResponse>> {
    if params.path.trim().is_empty() {
        return Err(AppError::BadRequest("Missing provision path".into()));
    }

    let resp = state
        .comparative
        .get_provision(Some(&state.pool), &params.path, params.date.as_deref())
        .await?;
    Ok(Json(resp))
}
