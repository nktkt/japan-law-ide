//! Compliance Impact Check routes (`GET /api/compliance/presets`, `POST /api/compliance/check`).

use std::sync::Arc;

use axum::{extract::State, Json};
use lawide_models::{
    AppError, AppResult, ComplianceCheckRequest, ComplianceCheckResponse, CompliancePresetsResponse,
};

use crate::query::AppJson;
use crate::state::AppState;

pub async fn list_compliance_presets(
    State(state): State<Arc<AppState>>,
) -> AppResult<Json<CompliancePresetsResponse>> {
    Ok(Json(state.compliance.get_presets()))
}

pub async fn check_compliance(
    State(state): State<Arc<AppState>>,
    AppJson(payload): AppJson<ComplianceCheckRequest>,
) -> AppResult<Json<ComplianceCheckResponse>> {
    if payload.max_laws == 0 || payload.max_laws > 100 {
        return Err(AppError::BadRequest(
            "max_laws must be between 1 and 100".into(),
        ));
    }

    let state_bg = Arc::clone(&state);
    let resp = tokio::task::spawn_blocking(move || {
        state_bg
            .compliance
            .check_document(&payload, &state_bg.catalog, &state_bg.citation_resolver)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Compliance worker failed: {e}")))??;

    Ok(Json(resp))
}
