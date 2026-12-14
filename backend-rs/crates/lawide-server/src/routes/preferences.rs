//! User Reading & UX Preferences routes (2 endpoints):
//! - `GET /api/user/preferences`
//! - `PUT /api/user/preferences`

use std::sync::Arc;

use axum::{
    extract::{Extension, State},
    Json,
};
use lawide_auth::AuthUserContext;
use lawide_db::DEFAULT_PREFS_USER_ID;
use lawide_models::{AppResult, UserPreferences};

use crate::query::AppJson;
use crate::state::AppState;

fn resolve_prefs_user_id(auth: &Option<Extension<AuthUserContext>>) -> &str {
    auth.as_ref()
        .map(|Extension(ctx)| ctx.user_id.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_PREFS_USER_ID)
}

pub async fn get_user_preferences(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
) -> AppResult<Json<UserPreferences>> {
    let user_id = resolve_prefs_user_id(&auth);
    let prefs = lawide_db::get_preferences(&state.pool, user_id).await?;
    Ok(Json(prefs))
}

pub async fn save_user_preferences(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppJson(payload): AppJson<UserPreferences>,
) -> AppResult<Json<UserPreferences>> {
    let user_id = resolve_prefs_user_id(&auth);
    let saved = lawide_db::save_preferences(&state.pool, user_id, &payload).await?;
    Ok(Json(saved))
}
