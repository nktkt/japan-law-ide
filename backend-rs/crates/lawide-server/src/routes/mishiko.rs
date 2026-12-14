//! Upcoming un-enforced changes (`mishiko` branch) routes:
//! `GET /api/mishiko/upcoming`, `GET /api/mishiko/calendar`.

use std::sync::Arc;

use axum::{extract::State, Json};
use lawide_models::{AppError, AppResult, MishikoCalendarResponse, MishikoUpcomingResponse};
use serde::Deserialize;

use crate::query::{
    empty_string_as_none, parse_opt_i64_with_default, validate_opt_i32_range, AppQuery,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct MishikoUpcomingQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct MishikoCalendarQuery {
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub year: Option<i32>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub month: Option<i32>,
}

pub async fn get_mishiko_upcoming(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<MishikoUpcomingQuery>,
) -> AppResult<Json<MishikoUpcomingResponse>> {
    let limit = parse_opt_i64_with_default(params.limit, 100, 1, 500, "limit")? as usize;
    let q = params.q;
    let catalog = Arc::clone(&state.catalog);

    let resp = tokio::task::spawn_blocking(move || catalog.get_mishiko_upcoming(&q, limit))
        .await
        .map_err(|e| AppError::Internal(format!("Mishiko upcoming failed: {e}")))?;

    Ok(Json(resp))
}

pub async fn get_mishiko_calendar(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<MishikoCalendarQuery>,
) -> AppResult<Json<MishikoCalendarResponse>> {
    let year = validate_opt_i32_range(params.year, 1900, 2100, "year")?;
    let month = validate_opt_i32_range(params.month, 1, 12, "month")?;
    let catalog = Arc::clone(&state.catalog);

    let resp = tokio::task::spawn_blocking(move || catalog.get_mishiko_calendar(year, month))
        .await
        .map_err(|e| AppError::Internal(format!("Mishiko calendar failed: {e}")))?;

    Ok(Json(resp))
}
