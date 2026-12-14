//! Unified PGroonga full-text search route (`GET /api/search`).

use std::sync::Arc;

use axum::{
    extract::{Extension, State},
    Json,
};
use lawide_auth::AuthUserContext;
use lawide_models::{
    ActivityLogCreateRequest, AppError, AppResult, SearchResponse,
};
use serde::Deserialize;
use serde_json::json;

use crate::query::{empty_string_as_none, parse_opt_i64_with_default, AppQuery};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub law: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub limit: Option<i64>,
}

pub async fn search_all(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppQuery(params): AppQuery<SearchQuery>,
) -> AppResult<Json<SearchResponse>> {
    let scope = if params.scope.trim().is_empty() {
        "all"
    } else {
        params.scope.trim()
    };
    if !matches!(scope, "all" | "laws" | "articles" | "cases") {
        return Err(AppError::BadRequest(
            "scope must be 'all', 'laws', 'articles', or 'cases'".into(),
        ));
    }

    let limit = parse_opt_i64_with_default(params.limit, 50, 1, 200, "limit")?;

    let normalized_law = if !params.law.trim().is_empty() {
        let (norm, _) = state.resolve_law(&params.law, false)?;
        norm
    } else {
        String::new()
    };

    // Fire-and-forget async activity recording in parallel with the PGroonga search
    // so search response latency remains unaffected (<15ms).
    let trimmed_q = params.q.trim().to_string();
    if !trimmed_q.is_empty() {
        let pool = state.pool.clone();
        let user_id = auth.map(|Extension(ctx)| ctx.user_id);
        let scope_owned = scope.to_string();
        let kind_owned = params.kind.trim().to_string();
        let law_owned = normalized_law.clone();
        tokio::spawn(async move {
            let req = ActivityLogCreateRequest {
                kind: "search".to_string(),
                action: "search_query".to_string(),
                title: trimmed_q.clone(),
                query_text: Some(trimmed_q),
                target_kind: None,
                law_path: if law_owned.is_empty() {
                    None
                } else {
                    Some(law_owned)
                },
                file: None,
                case_id: None,
                metadata: json!({
                    "scope": scope_owned,
                    "law_kind": kind_owned,
                }),
            };
            let _ = lawide_db::record_activity(&pool, user_id.as_deref(), &req).await;
        });
    }

    let resp = lawide_db::search(
        &state.pool,
        &params.q,
        scope,
        params.kind.trim(),
        &normalized_law,
        limit,
    )
    .await?;

    Ok(Json(resp))
}
