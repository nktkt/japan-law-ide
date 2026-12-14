//! Hybrid AI / Legal RAG Assistant v2 routes (11 endpoints):
//! - `GET /api/assistant/status`
//! - `POST /api/assistant/config`
//! - `POST /api/assistant/test`
//! - `POST /api/assistant/chat`
//! - `POST /api/assistant/chat/stream` (Real-time SSE streaming)
//! - `POST /api/assistant/context-prompt`
//! - `GET /api/assistant/sessions?project_id=&include_archived=false`
//! - `POST /api/assistant/sessions`
//! - `GET /api/assistant/sessions/{session_id}`
//! - `PATCH /api/assistant/sessions/{session_id}`
//! - `DELETE /api/assistant/sessions/{session_id}`

use std::convert::Infallible;
use std::sync::Arc;

use axum::{
    extract::{Extension, Path, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    Json,
};
use lawide_ai::{LiveAssistantDeps, OwnedAssistantDeps};
use lawide_auth::AuthUserContext;
use lawide_models::{
    validate_article_file, validate_case_id, validate_iso_date, AppError,
    AppResult, AssistantAction, AssistantChatRequest, AssistantChatResponse,
    AssistantConfigRequest, AssistantContextPromptRequest, AssistantContextPromptResponse,
    AssistantStatusResponse, AssistantTestResponse, ChatSessionCreateRequest,
    ChatSessionDetailResponse, ChatSessionListResponse, ChatSessionSummary,
    ChatSessionUpdateRequest, TargetKind, WorkspaceDeleteResponse,
};
use serde::Deserialize;
use tokio_stream::{Stream, StreamExt};

use crate::query::{
    empty_string_as_false, empty_string_as_none_str, AppJson, AppQuery, OptionalAppJson,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct SessionsListQuery {
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub project_id: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_false")]
    pub include_archived: bool,
}

fn prevalidate_target(
    state: &AppState,
    target_kind: TargetKind,
    law_path: Option<&str>,
    file_name: Option<&str>,
    case_id: Option<&str>,
    as_of_date: Option<&str>,
    allow_empty_corpus: bool,
) -> AppResult<()> {
    if let Some(d) = as_of_date.map(str::trim).filter(|s| !s.is_empty()) {
        validate_iso_date(d, "as_of_date")?;
    }

    match target_kind {
        TargetKind::Case => {
            let cid = case_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AppError::BadRequest("case_id is required when target_kind is 'case'".into())
                })?;
            validate_case_id(cid)?;
            Ok(())
        }
        TargetKind::Article => {
            let lp = law_path.map(str::trim).filter(|s| !s.is_empty());
            let fn_opt = file_name.map(str::trim).filter(|s| !s.is_empty());
            let cid = case_id.map(str::trim).filter(|s| !s.is_empty());

            if allow_empty_corpus && lp.is_none() && fn_opt.is_none() && cid.is_none() {
                return Ok(());
            }

            let (Some(law_str), Some(file_str)) = (lp, fn_opt) else {
                return Err(AppError::BadRequest(
                    "law_path and file are required when target_kind is 'article'".into(),
                ));
            };

            let (_norm_law, law_dir) =
                state.resolve_law(law_str, false)?;
            validate_article_file(&law_dir, file_str, false)?;
            Ok(())
        }
    }
}

/// Upper bound on the free-form question forwarded to the model provider (characters).
const MAX_ASSISTANT_QUESTION_CHARS: usize = 20_000;

fn validate_question_len(question: &str) -> AppResult<()> {
    if question.chars().count() > MAX_ASSISTANT_QUESTION_CHARS {
        return Err(AppError::BadRequest(format!(
            "question is too long (max {MAX_ASSISTANT_QUESTION_CHARS} characters)"
        )));
    }
    Ok(())
}

pub async fn get_assistant_status(
    State(state): State<Arc<AppState>>,
) -> AppResult<Json<AssistantStatusResponse>> {
    let resp = state.assistant.get_status().await;
    Ok(Json(resp))
}

pub async fn update_assistant_config(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppJson(req): AppJson<AssistantConfigRequest>,
) -> AppResult<Json<AssistantStatusResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let resp = state
        .assistant
        .update_config_persisted(&state.pool, user_id, &req)
        .await?;
    Ok(Json(resp))
}

pub async fn test_assistant_config(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<AssistantConfigRequest>,
) -> AppResult<Json<AssistantTestResponse>> {
    let resp = state.assistant.test_provider(&req).await?;
    Ok(Json(resp))
}

pub async fn assistant_chat(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppJson(req): AppJson<AssistantChatRequest>,
) -> AppResult<Json<AssistantChatResponse>> {
    validate_question_len(&req.question)?;
    let allow_empty = req.action == AssistantAction::Custom && !req.question.trim().is_empty();
    prevalidate_target(
        &state,
        req.target_kind,
        req.law_path.as_deref(),
        req.file.as_deref(),
        req.case_id.as_deref(),
        req.as_of_date.as_deref(),
        allow_empty,
    )?;

    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let deps = LiveAssistantDeps {
        pool: Some(&state.pool),
        catalog: &state.catalog,
        parser_catalog: &state.parser_catalog,
        comparative: Some(&state.comparative),
        caselaw_repo_dir: &state.caselaw_repo_dir,
        citation_resolver: &state.citation_resolver,
    };
    let resp = state.assistant.chat_for_user(&deps, user_id, &req).await?;
    Ok(Json(resp))
}

pub async fn assistant_chat_stream(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppJson(req): AppJson<AssistantChatRequest>,
) -> AppResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    validate_question_len(&req.question)?;
    let allow_empty = req.action == AssistantAction::Custom && !req.question.trim().is_empty();
    prevalidate_target(
        &state,
        req.target_kind,
        req.law_path.as_deref(),
        req.file.as_deref(),
        req.case_id.as_deref(),
        req.as_of_date.as_deref(),
        allow_empty,
    )?;

    let user_id = auth.map(|Extension(ctx)| ctx.user_id);
    let owned_deps = OwnedAssistantDeps {
        pool: Some(state.pool.clone()),
        catalog: Arc::clone(&state.catalog),
        parser_catalog: Arc::clone(&state.parser_catalog),
        comparative: Some(Arc::clone(&state.comparative)),
        caselaw_repo_dir: state.caselaw_repo_dir.clone(),
        citation_resolver: Arc::clone(&state.citation_resolver),
    };

    // `AssistantEventStream` aborts its spawned producer task automatically on Drop
    // when the SSE HTTP client disconnects.
    let event_stream = Arc::clone(&state.assistant).chat_stream(owned_deps, user_id, req);
    let stream = event_stream.map(|evt| {
        Ok::<Event, Infallible>(
            Event::default()
                .event(evt.event_name())
                .data(evt.payload_json()),
        )
    });

    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

pub async fn assistant_context_prompt(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<AssistantContextPromptRequest>,
) -> AppResult<Json<AssistantContextPromptResponse>> {
    prevalidate_target(
        &state,
        req.target_kind,
        req.law_path.as_deref(),
        req.file.as_deref(),
        req.case_id.as_deref(),
        req.as_of_date.as_deref(),
        false,
    )?;

    let deps = LiveAssistantDeps {
        pool: Some(&state.pool),
        catalog: &state.catalog,
        parser_catalog: &state.parser_catalog,
        comparative: Some(&state.comparative),
        caselaw_repo_dir: &state.caselaw_repo_dir,
        citation_resolver: &state.citation_resolver,
    };
    let resp = state.assistant.build_context_prompt(&deps, &req).await?;
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// Persistent AI Chat Sessions CRUD
// ---------------------------------------------------------------------------

pub async fn list_assistant_sessions(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    AppQuery(params): AppQuery<SessionsListQuery>,
) -> AppResult<Json<ChatSessionListResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let resp = state
        .assistant
        .list_sessions(
            &state.pool,
            user_id,
            params.project_id.as_deref(),
            params.include_archived,
        )
        .await?;
    Ok(Json(resp))
}

pub async fn create_assistant_session(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    OptionalAppJson(req): OptionalAppJson<ChatSessionCreateRequest>,
) -> AppResult<(StatusCode, Json<ChatSessionSummary>)> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let created = state
        .assistant
        .create_session(&state.pool, user_id, &req)
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn get_assistant_session(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(session_id): Path<String>,
) -> AppResult<Json<ChatSessionDetailResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let detail = state
        .assistant
        .get_session_detail_for_user(&state.pool, &session_id, user_id)
        .await?;
    Ok(Json(detail))
}

pub async fn update_assistant_session(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(session_id): Path<String>,
    AppJson(req): AppJson<ChatSessionUpdateRequest>,
) -> AppResult<Json<ChatSessionSummary>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    let updated = state
        .assistant
        .update_session_for_user(&state.pool, &session_id, user_id, &req)
        .await?;
    Ok(Json(updated))
}

pub async fn delete_assistant_session(
    State(state): State<Arc<AppState>>,
    auth: Option<Extension<AuthUserContext>>,
    Path(session_id): Path<String>,
) -> AppResult<Json<WorkspaceDeleteResponse>> {
    let user_id = auth.as_ref().map(|Extension(ctx)| ctx.user_id.as_str());
    state
        .assistant
        .delete_session_for_user(&state.pool, &session_id, user_id)
        .await?;
    Ok(Json(WorkspaceDeleteResponse {
        deleted: true,
        id: session_id,
    }))
}
