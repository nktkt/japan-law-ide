//! Search & Operation Activity History routes (4 endpoints):
//! - `GET /api/history?kind=&q=&limit=80&offset=0`
//! - `POST /api/history`
//! - `DELETE /api/history/{id}`
//! - `DELETE /api/history?kind=`

use std::sync::Arc;

use axum::{
    extract::{Extension, Path, State},
    http::StatusCode,
    Json,
};
use lawide_auth::AuthUserContext;
use lawide_models::{
    ActivityClearResponse, ActivityLogCreateRequest, ActivityLogItem, ActivityLogListResponse,
    AppResult, WorkspaceDeleteResponse,
};
use serde::Deserialize;

use crate::query::{
    empty_string_as_none, empty_string_as_none_str, parse_opt_i64_with_default, AppJson, AppQuery,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct HistoryListQuery {
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub q: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub limit: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub offset: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct HistoryClearQuery {
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub kind: Option<String>,
}

pub async fn list_history(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppQuery(params): AppQuery<HistoryListQuery>,
) -> AppResult<Json<ActivityLogListResponse>> {
    let limit = parse_opt_i64_with_default(params.limit, 80, 1, 500, "limit")?;
    let offset = parse_opt_i64_with_default(params.offset, 0, 0, 100_000, "offset")?;
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());

    let resp = lawide_db::list_activity(
        &state.pool,
        user_id,
        params.kind.as_deref(),
        params.q.as_deref(),
        limit,
        offset,
    )
    .await?;

    Ok(Json(resp))
}

pub async fn create_history(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppJson(payload): AppJson<ActivityLogCreateRequest>,
) -> AppResult<(StatusCode, Json<ActivityLogItem>)> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let created = lawide_db::record_activity(&state.pool, user_id, &payload).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_history_item(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(id): Path<i64>,
) -> AppResult<Json<WorkspaceDeleteResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let deleted_id = lawide_db::delete_activity_for_user(&state.pool, user_id, id).await?;
    Ok(Json(WorkspaceDeleteResponse {
        deleted: true,
        id: deleted_id.to_string(),
    }))
}

pub async fn clear_history(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppQuery(params): AppQuery<HistoryClearQuery>,
) -> AppResult<Json<ActivityClearResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let deleted_count =
        lawide_db::clear_activity(&state.pool, user_id, params.kind.as_deref()).await?;
    Ok(Json(ActivityClearResponse { deleted_count }))
}
