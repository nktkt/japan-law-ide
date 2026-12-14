//! Workspace Projects & Annotations (案件別リサーチノート) routes (10 endpoints).

use std::sync::Arc;

use axum::{
    extract::{Extension, Path, State},
    http::StatusCode,
    Json,
};
use lawide_auth::AuthUserContext;
use lawide_db::AnnotationListFilter;
use lawide_models::{
    AnnotationCreateRequest, AnnotationItem, AnnotationUpdateRequest, AppResult,
    ProjectCreateRequest, ProjectDuplicateRequest, ProjectSummary, ProjectUpdateRequest,
    WorkspaceAnnotationsResponse, WorkspaceDeleteResponse, WorkspaceExportResponse,
    WorkspaceProjectsResponse,
};
use serde::Deserialize;

use crate::query::{
    empty_string_as_false, empty_string_as_none_str, AppJson, AppQuery, OptionalAppJson,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct ProjectsListQuery {
    #[serde(default, deserialize_with = "empty_string_as_false")]
    pub include_archived: bool,
}

#[derive(Debug, Deserialize)]
pub struct ExportProjectQuery {
    #[serde(default)]
    pub format: String,
}

#[derive(Debug, Deserialize)]
pub struct AnnotationsListQuery {
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub project_id: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub target_kind: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub law: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub file: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub case_id: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub tag: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub color: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub q: Option<String>,
}

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

pub async fn list_projects(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppQuery(params): AppQuery<ProjectsListQuery>,
) -> AppResult<Json<WorkspaceProjectsResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let resp =
        lawide_db::list_projects_for_user(&state.pool, user_id, params.include_archived).await?;
    Ok(Json(resp))
}

pub async fn create_project(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppJson(payload): AppJson<ProjectCreateRequest>,
) -> AppResult<(StatusCode, Json<ProjectSummary>)> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let created = lawide_db::create_project_for_user(&state.pool, user_id, &payload).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_project(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(project_id): Path<String>,
    AppJson(payload): AppJson<ProjectUpdateRequest>,
) -> AppResult<Json<ProjectSummary>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let updated =
        lawide_db::update_project_for_user(&state.pool, user_id, &project_id, &payload).await?;
    Ok(Json(updated))
}

pub async fn duplicate_project(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(project_id): Path<String>,
    OptionalAppJson(payload): OptionalAppJson<ProjectDuplicateRequest>,
) -> AppResult<(StatusCode, Json<ProjectSummary>)> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let duplicated = lawide_db::duplicate_project(
        &state.pool,
        &project_id,
        payload.name.as_deref(),
        user_id,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(duplicated)))
}

pub async fn delete_project(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(project_id): Path<String>,
) -> AppResult<Json<WorkspaceDeleteResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let deleted_id = lawide_db::delete_project_for_user(&state.pool, user_id, &project_id).await?;
    Ok(Json(WorkspaceDeleteResponse {
        deleted: true,
        id: deleted_id,
    }))
}

pub async fn export_project(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(project_id): Path<String>,
    AppQuery(params): AppQuery<ExportProjectQuery>,
) -> AppResult<Json<WorkspaceExportResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let fmt = if params.format.trim().is_empty() {
        "markdown"
    } else {
        params.format.trim()
    };
    let resp = lawide_db::export_project_for_user(&state.pool, user_id, &project_id, fmt).await?;
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// Annotations
// ---------------------------------------------------------------------------

pub async fn list_annotations(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppQuery(params): AppQuery<AnnotationsListQuery>,
) -> AppResult<Json<WorkspaceAnnotationsResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let filter = AnnotationListFilter {
        user_id,
        project_id: params.project_id.as_deref(),
        target_kind: params.target_kind.as_deref(),
        law_path: params.law.as_deref(),
        file: params.file.as_deref(),
        case_id: params.case_id.as_deref(),
        tag: params.tag.as_deref(),
        color: params.color.as_deref(),
        q: params.q.as_deref(),
    };
    let resp = lawide_db::list_annotations(&state.pool, &filter).await?;
    Ok(Json(resp))
}

pub async fn create_annotation(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppJson(payload): AppJson<AnnotationCreateRequest>,
) -> AppResult<(StatusCode, Json<AnnotationItem>)> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let created = lawide_db::create_annotation_for_user(&state.pool, user_id, &payload).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_annotation(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(annotation_id): Path<String>,
    AppJson(payload): AppJson<AnnotationUpdateRequest>,
) -> AppResult<Json<AnnotationItem>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let updated =
        lawide_db::update_annotation_for_user(&state.pool, user_id, &annotation_id, &payload)
            .await?;
    Ok(Json(updated))
}

pub async fn delete_annotation(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(annotation_id): Path<String>,
) -> AppResult<Json<WorkspaceDeleteResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let deleted_id =
        lawide_db::delete_annotation_for_user(&state.pool, user_id, &annotation_id).await?;
    Ok(Json(WorkspaceDeleteResponse {
        deleted: true,
        id: deleted_id,
    }))
}
