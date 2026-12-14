//! Law listing and Table of Contents (TOC) routes (`GET /api/laws`, `GET /api/law/toc`).

use std::sync::Arc;

use axum::{extract::State, Json};
use lawide_models::{AppError, AppResult, LawTocResponse, LawsResponse};
use lawide_parser::extract_law_definitions_and_aliases;
use serde::Deserialize;

use crate::query::{
    empty_string_as_false, empty_string_as_none, parse_opt_i64_with_default, AppQuery,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct LawsQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default, deserialize_with = "empty_string_as_false")]
    pub has_mishiko: bool,
    #[serde(default, deserialize_with = "empty_string_as_false")]
    pub featured: bool,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub limit: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub offset: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct LawTocQuery {
    #[serde(default)]
    pub law: String,
}

pub async fn list_laws(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<LawsQuery>,
) -> AppResult<Json<LawsResponse>> {
    let limit = parse_opt_i64_with_default(params.limit, 100, 1, 500, "limit")? as usize;
    let offset = parse_opt_i64_with_default(params.offset, 0, 0, 1_000_000, "offset")? as usize;

    let res = state.catalog.list_laws(
        &params.q,
        &params.kind,
        params.has_mishiko,
        params.featured,
        limit,
        offset,
    );
    Ok(Json(res))
}

pub async fn get_law_toc(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<LawTocQuery>,
) -> AppResult<Json<LawTocResponse>> {
    if params.law.trim().is_empty() {
        return Err(AppError::BadRequest("Missing law query parameter".into()));
    }
    let (law_path, law_dir) = state.resolve_law(&params.law, true)?;

    let state_bg = Arc::clone(&state);
    let toc = tokio::task::spawn_blocking(move || {
        let (defs, _aliases) = extract_law_definitions_and_aliases(
            &law_dir,
            &law_path,
            Some(&state_bg.parser_catalog),
        );
        state_bg
            .catalog
            .get_law_toc(&law_path, defs.len() as i64, None, None)
    })
    .await
    .map_err(|e| AppError::Internal(format!("TOC worker failed: {e}")))??;

    Ok(Json(toc))
}
