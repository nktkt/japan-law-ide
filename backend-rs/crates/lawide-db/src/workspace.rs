//! Persistent PostgreSQL Workspace Service for Research Projects & Annotations.
//!
//! 1:1 behavioral parity with `backend/app/services/workspace_service.py`,
//! including validation rules, default project protection, multi-facet filtering,
//! and structured Japanese Markdown / JSON export.

use std::collections::{HashSet, VecDeque};
use std::sync::OnceLock;

use chrono::{DateTime, FixedOffset, SecondsFormat, Utc};
use lawide_models::{
    validate_rel_segments, AnnotationCreateRequest, AnnotationItem, AnnotationUpdateRequest,
    AppError, AppResult, ChatSessionSummary, ExportFormat, HighlightColor, ProjectCreateRequest,
    ProjectSummary, ProjectUpdateRequest, TargetKind, WorkspaceAnnotationsResponse,
    WorkspaceExportResponse, WorkspaceProjectsResponse,
};
use regex::Regex;
use serde_json::json;
use sqlx::{PgPool, Postgres, QueryBuilder, Row};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

pub const DEFAULT_PROJECT_ID: &str = "default";
pub const DEFAULT_PROJECT_NAME: &str = "一般リサーチ";
pub const DEFAULT_PROJECT_DESCRIPTION: &str = "デフォルトの調査・学習メモ";
pub const DEFAULT_PROJECT_COLOR: &str = "sky";

const MAX_PROJECT_NAME_LEN: usize = 120;
const MAX_PROJECT_DESC_LEN: usize = 2000;
const MAX_TITLE_LEN: usize = 300;
const MAX_QUOTE_LEN: usize = 4000;
const MAX_MEMO_LEN: usize = 20000;
const MAX_TAG_LEN: usize = 40;
const MAX_TAG_COUNT: usize = 20;

fn control_all_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\x00-\x1f\x7f]").unwrap())
}

fn control_keep_newline_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]").unwrap())
}

fn filename_unsafe_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"[\\/:*?"<>|\x00-\x1f\x7f\s]+"#).unwrap())
}

fn ws_case_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9A-Za-z][0-9A-Za-z._-]{0,127}$").unwrap())
}

fn color_label_ja(color: HighlightColor) -> &'static str {
    match color {
        HighlightColor::Amber => "重要 (Amber)",
        HighlightColor::Sky => "参考 (Sky)",
        HighlightColor::Emerald => "確認済 (Emerald)",
        HighlightColor::Rose => "要検討 (Rose)",
        HighlightColor::Violet => "改正・論点 (Violet)",
    }
}

fn utc_now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn jst_now_display() -> String {
    let jst = FixedOffset::east_opt(9 * 3600).unwrap();
    Utc::now()
        .with_timezone(&jst)
        .format("%Y-%m-%d %H:%M:%S JST")
        .to_string()
}

fn truncate_chars(s: &str, max_len: usize) -> String {
    s.chars().take(max_len).collect()
}

fn clean_single_line(raw: &str, max_len: usize) -> String {
    let normalized: String = raw.nfc().collect();
    let cleaned = control_all_re().replace_all(&normalized, "");
    let trimmed = cleaned.trim();
    if trimmed.chars().count() > max_len {
        truncate_chars(trimmed, max_len).trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn clean_multiline(raw: &str, max_len: usize) -> String {
    let normalized: String = raw.nfc().collect();
    let lf = normalized.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned = control_keep_newline_re().replace_all(&lf, "");
    let trimmed = cleaned.trim();
    if trimmed.chars().count() > max_len {
        truncate_chars(trimmed, max_len).trim_end().to_string()
    } else {
        trimmed.to_string()
    }
}

fn validate_color_str(raw: Option<&str>, default: Option<HighlightColor>) -> AppResult<HighlightColor> {
    match raw {
        None => default.ok_or_else(|| {
            AppError::BadRequest(
                "Invalid color: must be one of amber, sky, emerald, rose, violet".into(),
            )
        }),
        Some(s) if s.trim().is_empty() => default.ok_or_else(|| {
            AppError::BadRequest(
                "Invalid color: must be one of amber, sky, emerald, rose, violet".into(),
            )
        }),
        Some(s) => HighlightColor::from_str_opt(s).ok_or_else(|| {
            AppError::BadRequest(format!(
                "Invalid color '{s}': must be one of amber, sky, emerald, rose, violet"
            ))
        }),
    }
}

fn validate_target_kind_str(raw: &str) -> AppResult<TargetKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "article" => Ok(TargetKind::Article),
        "case" => Ok(TargetKind::Case),
        _ => Err(AppError::BadRequest(
            "target_kind must be 'article' or 'case'".into(),
        )),
    }
}

fn validate_id(raw: &str, field_name: &str) -> AppResult<String> {
    if raw.is_empty() {
        return Err(AppError::BadRequest(format!("Missing {field_name}")));
    }
    if control_all_re().is_match(raw) || raw.contains('/') || raw.contains('\\') || raw.contains("..") {
        return Err(AppError::BadRequest(format!("Invalid {field_name}")));
    }
    let cleaned = raw.trim();
    if cleaned.is_empty() || cleaned.len() > 128 {
        return Err(AppError::BadRequest(format!("Invalid {field_name}")));
    }
    Ok(cleaned.to_string())
}

fn validate_case_id_value(raw: &str) -> AppResult<String> {
    if raw.is_empty() {
        return Err(AppError::BadRequest("Missing case_id".into()));
    }
    if control_all_re().is_match(raw) {
        return Err(AppError::BadRequest("Invalid characters in case_id".into()));
    }
    let cleaned = raw.trim();
    if !ws_case_id_re().is_match(cleaned) || cleaned.contains("..") {
        return Err(AppError::BadRequest("Invalid case_id format".into()));
    }
    Ok(cleaned.to_string())
}

/// Normalize, strip leading `#`/`＃`, remove control chars, and case-insensitively deduplicate tags.
pub fn sanitize_tags(tags: &[String]) -> Vec<String> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();

    for raw_item in tags {
        for piece in raw_item.split([',', '、']) {
            let normalized: String = piece.nfc().collect();
            let stripped = control_all_re().replace_all(&normalized, "");
            let mut cleaned = stripped
                .trim()
                .trim_start_matches(['#', '＃'])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if cleaned.is_empty() {
                continue;
            }
            if cleaned.chars().count() > MAX_TAG_LEN {
                cleaned = truncate_chars(&cleaned, MAX_TAG_LEN).trim().to_string();
            }
            let key = cleaned.to_lowercase();
            if seen.insert(key) {
                result.push(cleaned);
                if result.len() >= MAX_TAG_COUNT {
                    return result;
                }
            }
        }
    }
    result
}

fn safe_export_filename(project_name: &str, project_id: &str, ext: &str) -> String {
    let normalized: String = project_name.nfc().collect();
    let replaced = filename_unsafe_re().replace_all(&normalized, "_");
    let mut cleaned = replaced.trim_matches(['.', '_']).to_string();
    if cleaned.is_empty() {
        let fb = filename_unsafe_re().replace_all(project_id, "_");
        cleaned = fb.trim_matches(['.', '_']).to_string();
        if cleaned.is_empty() {
            cleaned = "workspace".to_string();
        }
    }
    if cleaned.chars().count() > 80 {
        cleaned = truncate_chars(&cleaned, 80)
            .trim_end_matches(['.', '_'])
            .to_string();
        if cleaned.is_empty() {
            cleaned = "workspace".to_string();
        }
    }
    format!("{cleaned}.{ext}")
}

fn format_blockquote(text: &str) -> Vec<String> {
    text.lines()
        .map(|raw_line| {
            let s = raw_line.trim();
            if s.is_empty() {
                ">".to_string()
            } else {
                format!("> {s}")
            }
        })
        .collect()
}

fn row_to_project(row: &sqlx::postgres::PgRow) -> ProjectSummary {
    ProjectSummary {
        id: row.try_get("id").unwrap_or_default(),
        name: row.try_get("name").unwrap_or_default(),
        description: row.try_get("description").unwrap_or_default(),
        color: row
            .try_get::<String, _>("color")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_PROJECT_COLOR.to_string()),
        created_at: row.try_get("created_at").unwrap_or_default(),
        updated_at: row.try_get("updated_at").unwrap_or_default(),
        note_count: row.try_get("note_count").unwrap_or(0),
        archived: row.try_get("archived").unwrap_or(false),
        pinned: row.try_get("pinned").unwrap_or(false),
        archived_at: row.try_get("archived_at").ok().flatten(),
        chat_count: row.try_get("chat_count").unwrap_or(0),
    }
}

fn row_to_annotation(row: &sqlx::postgres::PgRow) -> AnnotationItem {
    let color_raw: String = row.try_get("color").unwrap_or_else(|_| "amber".into());
    let color = HighlightColor::from_str_opt(&color_raw).unwrap_or(HighlightColor::Amber);

    let tk_raw: String = row
        .try_get("target_kind")
        .unwrap_or_else(|_| "article".into());
    let target_kind = match tk_raw.as_str() {
        "case" => TargetKind::Case,
        _ => TargetKind::Article,
    };

    let tags: Vec<String> = row.try_get("tags").unwrap_or_default();

    AnnotationItem {
        id: row.try_get("id").unwrap_or_default(),
        project_id: row.try_get("project_id").unwrap_or_default(),
        target_kind,
        law_path: row.try_get("law_path").ok().flatten(),
        file: row.try_get("file").ok().flatten(),
        case_id: row.try_get("case_id").ok().flatten(),
        target_title: row.try_get("target_title").unwrap_or_default(),
        line_no: row.try_get("line_no").unwrap_or(1),
        para_num: row.try_get("para_num").ok().flatten(),
        quote_text: row.try_get("quote_text").unwrap_or_default(),
        memo: row.try_get("memo").unwrap_or_default(),
        color,
        tags,
        created_at: row.try_get("created_at").unwrap_or_default(),
        updated_at: row.try_get("updated_at").unwrap_or_default(),
    }
}

/// Ensure the `'default'` project exists if `workspace_projects` is empty.
pub async fn ensure_default_project(pool: &PgPool) -> AppResult<()> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM workspace_projects")
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::Internal(format!("workspace_projects check failed: {e}")))?;

    if count == 0 {
        let now = utc_now_iso();
        sqlx::query(
            r#"
            INSERT INTO workspace_projects (id, name, description, color, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (id) DO NOTHING
            "#,
        )
        .bind(DEFAULT_PROJECT_ID)
        .bind(DEFAULT_PROJECT_NAME)
        .bind(DEFAULT_PROJECT_DESCRIPTION)
        .bind(DEFAULT_PROJECT_COLOR)
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to seed default project: {e}")))?;
    }
    Ok(())
}

fn normalize_owner_id(user_id_opt: Option<&str>) -> Option<String> {
    user_id_opt
        .map(|s| clean_single_line(s, 128))
        .filter(|s| !s.is_empty())
}

async fn fetch_project_summary(
    pool: &PgPool,
    project_id: &str,
    user_id_opt: Option<&str>,
) -> AppResult<Option<ProjectSummary>> {
    let owner = normalize_owner_id(user_id_opt);
    let row = sqlx::query(
        r#"
        SELECT p.id, p.name, p.description, p.color, p.created_at, p.updated_at,
               p.archived, p.pinned, p.archived_at,
               (
                   SELECT COUNT(*)
                   FROM workspace_annotations a
                   WHERE a.project_id = p.id
                     AND ($2::text IS NULL OR a.user_id = $2 OR (a.user_id IS NULL AND (p.user_id = $2 OR $2 = 'default')))
               ) AS note_count,
               (
                   SELECT COUNT(*)
                   FROM ai_chat_sessions s
                   WHERE s.project_id = p.id
                     AND ($2::text IS NULL OR s.user_id = $2 OR ($2 = 'default' AND s.user_id IS NULL))
               ) AS chat_count
        FROM workspace_projects p
        WHERE p.id = $1
          AND ($2::text IS NULL OR p.user_id = $2 OR (p.user_id IS NULL AND (p.id = 'default' OR $2 = 'default')))
        "#,
    )
    .bind(project_id)
    .bind(&owner)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to fetch project: {e}")))?;

    Ok(row.as_ref().map(row_to_project))
}

// ---------------------------------------------------------------------------
// Projects CRUD
// ---------------------------------------------------------------------------

pub async fn list_projects(
    pool: &PgPool,
    include_archived: bool,
) -> AppResult<WorkspaceProjectsResponse> {
    list_projects_for_user(pool, None, include_archived).await
}

pub async fn list_projects_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    include_archived: bool,
) -> AppResult<WorkspaceProjectsResponse> {
    let owner = normalize_owner_id(user_id_opt);
    let rows = sqlx::query(
        r#"
        SELECT p.id, p.name, p.description, p.color, p.created_at, p.updated_at,
               p.archived, p.pinned, p.archived_at,
               (
                   SELECT COUNT(*)
                   FROM workspace_annotations a
                   WHERE a.project_id = p.id
                     AND ($3::text IS NULL OR a.user_id = $3 OR (a.user_id IS NULL AND (p.user_id = $3 OR $3 = 'default')))
               ) AS note_count,
               (
                   SELECT COUNT(*)
                   FROM ai_chat_sessions s
                   WHERE s.project_id = p.id
                     AND ($3::text IS NULL OR s.user_id = $3 OR ($3 = 'default' AND s.user_id IS NULL))
               ) AS chat_count
        FROM workspace_projects p
        WHERE ($2::boolean OR p.archived = FALSE)
          AND ($3::text IS NULL OR p.user_id = $3 OR (p.user_id IS NULL AND (p.id = 'default' OR $3 = 'default')))
        ORDER BY p.pinned DESC,
                 p.archived ASC,
                 CASE WHEN p.id = $1 THEN 0 ELSE 1 END ASC,
                 p.updated_at DESC,
                 p.created_at ASC
        "#,
    )
    .bind(DEFAULT_PROJECT_ID)
    .bind(include_archived)
    .bind(&owner)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to list projects: {e}")))?;

    Ok(WorkspaceProjectsResponse {
        projects: rows.iter().map(row_to_project).collect(),
    })
}

pub async fn get_project(pool: &PgPool, project_id: &str) -> AppResult<ProjectSummary> {
    get_project_for_user(pool, None, project_id).await
}

pub async fn get_project_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    project_id: &str,
) -> AppResult<ProjectSummary> {
    let pid = validate_id(project_id, "project_id")?;
    fetch_project_summary(pool, &pid, user_id_opt)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Project not found: {pid}")))
}

pub async fn create_project(
    pool: &PgPool,
    req: &ProjectCreateRequest,
) -> AppResult<ProjectSummary> {
    create_project_for_user(pool, None, req).await
}

pub async fn create_project_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    req: &ProjectCreateRequest,
) -> AppResult<ProjectSummary> {
    let name = clean_single_line(&req.name, MAX_PROJECT_NAME_LEN);
    if name.is_empty() {
        return Err(AppError::BadRequest(
            "プロジェクト名を入力してください".into(),
        ));
    }
    let description = clean_multiline(&req.description, MAX_PROJECT_DESC_LEN);
    let color = validate_color_str(Some(&req.color), Some(HighlightColor::Sky))?;
    let user_id = user_id_opt
        .map(|s| clean_single_line(s, 128))
        .filter(|s| !s.is_empty());
    let now = utc_now_iso();
    let hex = Uuid::new_v4().simple().to_string();
    let project_id = format!("prj_{}", &hex[..12]);

    sqlx::query(
        r#"
        INSERT INTO workspace_projects (
            id, name, description, color, created_at, updated_at,
            archived, pinned, archived_at, user_id
        )
        VALUES ($1, $2, $3, $4, $5, $6, FALSE, FALSE, NULL, $7)
        "#,
    )
    .bind(&project_id)
    .bind(&name)
    .bind(&description)
    .bind(color.as_str())
    .bind(&now)
    .bind(&now)
    .bind(&user_id)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to create project: {e}")))?;

    fetch_project_summary(pool, &project_id, user_id_opt)
        .await?
        .ok_or_else(|| AppError::Internal("Created project missing".into()))
}

pub async fn update_project(
    pool: &PgPool,
    project_id: &str,
    req: &ProjectUpdateRequest,
) -> AppResult<ProjectSummary> {
    update_project_for_user(pool, None, project_id, req).await
}

pub async fn update_project_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    project_id: &str,
    req: &ProjectUpdateRequest,
) -> AppResult<ProjectSummary> {
    let pid = validate_id(project_id, "project_id")?;
    let owner = normalize_owner_id(user_id_opt);

    let existing = sqlx::query(
        r#"
        SELECT id, name, description, color, archived, pinned, archived_at
        FROM workspace_projects p
        WHERE p.id = $1
          AND ($2::text IS NULL OR p.user_id = $2 OR (p.user_id IS NULL AND (p.id = 'default' OR $2 = 'default')))
        "#,
    )
    .bind(&pid)
    .bind(&owner)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to load project: {e}")))?
    .ok_or_else(|| AppError::NotFound(format!("Project not found: {pid}")))?;

    let mut new_name: String = existing.try_get("name").unwrap_or_default();
    let mut new_desc: String = existing.try_get("description").unwrap_or_default();
    let mut new_color: String = existing
        .try_get("color")
        .unwrap_or_else(|_| DEFAULT_PROJECT_COLOR.to_string());
    let mut new_archived: bool = existing.try_get("archived").unwrap_or(false);
    let mut new_pinned: bool = existing.try_get("pinned").unwrap_or(false);
    let mut new_archived_at: Option<String> = existing.try_get("archived_at").ok().flatten();

    if let Some(ref name_raw) = req.name {
        let cleaned = clean_single_line(name_raw, MAX_PROJECT_NAME_LEN);
        if cleaned.is_empty() {
            return Err(AppError::BadRequest("プロジェクト名は空にできません".into()));
        }
        new_name = cleaned;
    }
    if let Some(ref desc_raw) = req.description {
        new_desc = clean_multiline(desc_raw, MAX_PROJECT_DESC_LEN);
    }
    if let Some(ref color_raw) = req.color {
        new_color = validate_color_str(Some(color_raw), None)?.as_str().to_string();
    }

    let now = utc_now_iso();

    if let Some(arch) = req.archived {
        if pid == DEFAULT_PROJECT_ID && arch {
            return Err(AppError::BadRequest(
                "デフォルトプロジェクトはアーカイブできません".into(),
            ));
        }
        new_archived = arch;
        if arch {
            if new_archived_at.is_none() {
                new_archived_at = Some(now.clone());
            }
        } else {
            new_archived_at = None;
        }
    }

    if let Some(pin) = req.pinned {
        new_pinned = pin;
    }

    sqlx::query(
        r#"
        UPDATE workspace_projects
        SET name = $1, description = $2, color = $3, archived = $4,
            pinned = $5, archived_at = $6, updated_at = $7
        WHERE id = $8
        "#,
    )
    .bind(&new_name)
    .bind(&new_desc)
    .bind(&new_color)
    .bind(new_archived)
    .bind(new_pinned)
    .bind(&new_archived_at)
    .bind(&now)
    .bind(&pid)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to update project: {e}")))?;

    fetch_project_summary(pool, &pid, user_id_opt)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Project not found: {pid}")))
}

/// Clone an existing project and all of its workspace annotations into a fresh active project.
pub async fn duplicate_project(
    pool: &PgPool,
    project_id: &str,
    new_name_opt: Option<&str>,
    user_id_opt: Option<&str>,
) -> AppResult<ProjectSummary> {
    let pid = validate_id(project_id, "project_id")?;
    let owner = normalize_owner_id(user_id_opt);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::Internal(format!("Transaction begin failed: {e}")))?;

    let source = sqlx::query(
        r#"
        SELECT id, name, description, color, user_id
        FROM workspace_projects p
        WHERE p.id = $1
          AND ($2::text IS NULL OR p.user_id = $2 OR (p.user_id IS NULL AND (p.id = 'default' OR $2 = 'default')))
        "#,
    )
    .bind(&pid)
    .bind(&owner)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to load source project: {e}")))?
    .ok_or_else(|| AppError::NotFound(format!("Project not found: {pid}")))?;

    let src_name: String = source.try_get("name").unwrap_or_default();
    let src_desc: String = source.try_get("description").unwrap_or_default();
    let src_color: String = source
        .try_get("color")
        .unwrap_or_else(|_| DEFAULT_PROJECT_COLOR.to_string());
    let src_user_id: Option<String> = source.try_get("user_id").ok().flatten();

    let new_name = match new_name_opt
        .map(|s| clean_single_line(s, MAX_PROJECT_NAME_LEN))
        .filter(|s| !s.is_empty())
    {
        Some(custom) => custom,
        None => clean_single_line(&format!("{src_name} (コピー)"), MAX_PROJECT_NAME_LEN),
    };
    let final_user_id = user_id_opt
        .map(|s| clean_single_line(s, 128))
        .filter(|s| !s.is_empty())
        .or(src_user_id);

    let now = utc_now_iso();
    let hex = Uuid::new_v4().simple().to_string();
    let new_project_id = format!("prj_{}", &hex[..12]);

    sqlx::query(
        r#"
        INSERT INTO workspace_projects (
            id, name, description, color, created_at, updated_at,
            archived, pinned, archived_at, user_id
        )
        VALUES ($1, $2, $3, $4, $5, $6, FALSE, FALSE, NULL, $7)
        "#,
    )
    .bind(&new_project_id)
    .bind(&new_name)
    .bind(&src_desc)
    .bind(&src_color)
    .bind(&now)
    .bind(&now)
    .bind(&final_user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to insert duplicated project: {e}")))?;

    let src_annotations = sqlx::query(
        r#"
        SELECT a.target_kind, a.law_path, a.file, a.case_id, a.target_title, a.line_no, a.para_num,
               a.quote_text, a.memo, a.color, a.tags
        FROM workspace_annotations a
        JOIN workspace_projects p ON p.id = a.project_id
        WHERE a.project_id = $1
          AND ($2::text IS NULL OR a.user_id = $2 OR (a.user_id IS NULL AND (p.user_id = $2 OR $2 = 'default')))
        ORDER BY a.created_at ASC, a.id ASC
        "#,
    )
    .bind(&pid)
    .bind(&owner)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to load annotations to duplicate: {e}")))?;

    for row in &src_annotations {
        let ann_hex = Uuid::new_v4().simple().to_string();
        let new_ann_id = format!("ann_{}", &ann_hex[..12]);
        let target_kind: String = row.try_get("target_kind").unwrap_or_else(|_| "article".into());
        let law_path: Option<String> = row.try_get("law_path").ok().flatten();
        let file: Option<String> = row.try_get("file").ok().flatten();
        let case_id: Option<String> = row.try_get("case_id").ok().flatten();
        let target_title: String = row.try_get("target_title").unwrap_or_default();
        let line_no: i32 = row.try_get("line_no").unwrap_or(1);
        let para_num: Option<i32> = row.try_get("para_num").ok().flatten();
        let quote_text: String = row.try_get("quote_text").unwrap_or_default();
        let memo: String = row.try_get("memo").unwrap_or_default();
        let color: String = row.try_get("color").unwrap_or_else(|_| "amber".into());
        let tags: Vec<String> = row.try_get("tags").unwrap_or_default();

        sqlx::query(
            r#"
            INSERT INTO workspace_annotations (
                id, project_id, target_kind, law_path, file, case_id,
                target_title, line_no, para_num, quote_text, memo, color,
                tags, created_at, updated_at, user_id
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
            "#,
        )
        .bind(&new_ann_id)
        .bind(&new_project_id)
        .bind(&target_kind)
        .bind(&law_path)
        .bind(&file)
        .bind(&case_id)
        .bind(&target_title)
        .bind(line_no)
        .bind(para_num)
        .bind(&quote_text)
        .bind(&memo)
        .bind(&color)
        .bind(&tags)
        .bind(&now)
        .bind(&now)
        .bind(&final_user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to clone annotation: {e}")))?;
    }

    tx.commit()
        .await
        .map_err(|e| AppError::Internal(format!("Transaction commit failed: {e}")))?;

    fetch_project_summary(pool, &new_project_id, user_id_opt)
        .await?
        .ok_or_else(|| AppError::Internal("Duplicated project missing".into()))
}

pub async fn delete_project(pool: &PgPool, project_id: &str) -> AppResult<String> {
    delete_project_for_user(pool, None, project_id).await
}

pub async fn delete_project_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    project_id: &str,
) -> AppResult<String> {
    let pid = validate_id(project_id, "project_id")?;
    if pid == DEFAULT_PROJECT_ID {
        return Err(AppError::BadRequest(
            "デフォルトプロジェクトは削除できません".into(),
        ));
    }
    let owner = normalize_owner_id(user_id_opt);

    let exists: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM workspace_projects p
            WHERE p.id = $1
              AND ($2::text IS NULL OR p.user_id = $2 OR ($2 = 'default' AND p.user_id IS NULL))
        )
        "#,
    )
    .bind(&pid)
    .bind(&owner)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Project existence check failed: {e}")))?;
    if !exists {
        return Err(AppError::NotFound(format!("Project not found: {pid}")));
    }

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*) FROM workspace_projects p
        WHERE ($1::text IS NULL OR p.user_id = $1 OR (p.user_id IS NULL AND (p.id = 'default' OR $1 = 'default')))
        "#,
    )
    .bind(&owner)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Project count check failed: {e}")))?;
    if total <= 1 {
        return Err(AppError::BadRequest(
            "最後のプロジェクトは削除できません".into(),
        ));
    }

    sqlx::query(
        r#"
        DELETE FROM workspace_projects
        WHERE id = $1
          AND ($2::text IS NULL OR user_id = $2 OR ($2 = 'default' AND user_id IS NULL))
        "#,
    )
    .bind(&pid)
    .bind(&owner)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to delete project: {e}")))?;

    Ok(pid)
}

// ---------------------------------------------------------------------------
// Annotations CRUD & Filtering
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct AnnotationListFilter<'a> {
    pub user_id: Option<&'a str>,
    pub project_id: Option<&'a str>,
    pub target_kind: Option<&'a str>,
    pub law_path: Option<&'a str>,
    pub file: Option<&'a str>,
    pub case_id: Option<&'a str>,
    pub tag: Option<&'a str>,
    pub color: Option<&'a str>,
    pub q: Option<&'a str>,
}

pub async fn list_annotations(
    pool: &PgPool,
    filter: &AnnotationListFilter<'_>,
) -> AppResult<WorkspaceAnnotationsResponse> {
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"
        SELECT a.id, a.project_id, a.target_kind, a.law_path, a.file, a.case_id,
               a.target_title, a.line_no, a.para_num, a.quote_text, a.memo, a.color,
               a.tags, a.created_at, a.updated_at
        FROM workspace_annotations a
        JOIN workspace_projects p ON p.id = a.project_id
        WHERE 1=1
        "#,
    );

    if let Some(owner) = normalize_owner_id(filter.user_id) {
        qb.push(" AND (p.user_id = ")
            .push_bind(owner.clone())
            .push(" OR (p.user_id IS NULL AND (p.id = 'default' OR ")
            .push_bind(owner.clone())
            .push(" = 'default'))) AND (a.user_id = ")
            .push_bind(owner.clone())
            .push(" OR (a.user_id IS NULL AND (p.user_id = ")
            .push_bind(owner.clone())
            .push(" OR ")
            .push_bind(owner)
            .push(" = 'default')))");
    }

    if let Some(raw_pid) = filter.project_id.map(str::trim).filter(|s| !s.is_empty()) {
        let pid = validate_id(raw_pid, "project_id")?;
        qb.push(" AND a.project_id = ").push_bind(pid);
    }
    if let Some(raw_kind) = filter.target_kind.map(str::trim).filter(|s| !s.is_empty()) {
        let kind = validate_target_kind_str(raw_kind)?;
        qb.push(" AND a.target_kind = ").push_bind(kind.as_str());
    }
    if let Some(raw_law) = filter.law_path.map(str::trim).filter(|s| !s.is_empty()) {
        let norm_law = validate_rel_segments(raw_law, "law")?;
        qb.push(" AND a.law_path = ").push_bind(norm_law);
    }
    if let Some(raw_file) = filter.file.map(str::trim).filter(|s| !s.is_empty()) {
        let norm_file = validate_rel_segments(raw_file, "file")?;
        qb.push(" AND a.file = ").push_bind(norm_file);
    }
    if let Some(raw_case) = filter.case_id.map(str::trim).filter(|s| !s.is_empty()) {
        let norm_case = validate_case_id_value(raw_case)?;
        qb.push(" AND a.case_id = ").push_bind(norm_case);
    }
    if let Some(raw_color) = filter.color.map(str::trim).filter(|s| !s.is_empty()) {
        let norm_color = validate_color_str(Some(raw_color), None)?;
        qb.push(" AND a.color = ").push_bind(norm_color.as_str());
    }

    qb.push(" ORDER BY a.updated_at DESC, a.created_at DESC, a.id DESC");

    let rows = qb
        .build()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to list annotations: {e}")))?;

    let mut items: Vec<AnnotationItem> = rows.iter().map(row_to_annotation).collect();

    if let Some(raw_tag) = filter.tag.map(str::trim).filter(|s| !s.is_empty()) {
        let norm_tag = raw_tag
            .nfc()
            .collect::<String>()
            .trim()
            .trim_start_matches(['#', '＃'])
            .trim()
            .to_lowercase();
        if !norm_tag.is_empty() {
            items.retain(|it| it.tags.iter().any(|t| t.to_lowercase() == norm_tag));
        }
    }

    if let Some(raw_q) = filter.q.map(str::trim).filter(|s| !s.is_empty()) {
        let norm_q: String = raw_q.nfc().collect();
        let tokens: Vec<String> = norm_q
            .split(|c: char| c.is_whitespace() || c == '\u{3000}')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase())
            .collect();
        if !tokens.is_empty() {
            items.retain(|it| {
                let haystack = format!(
                    "{} {} {} {} {} {} {}",
                    it.target_title,
                    it.quote_text,
                    it.memo,
                    it.law_path.as_deref().unwrap_or(""),
                    it.file.as_deref().unwrap_or(""),
                    it.case_id.as_deref().unwrap_or(""),
                    it.tags.join(" "),
                )
                .to_lowercase();
                tokens.iter().all(|tok| haystack.contains(tok))
            });
        }
    }

    let total = items.len() as i64;
    Ok(WorkspaceAnnotationsResponse { total, items })
}

pub async fn create_annotation(
    pool: &PgPool,
    req: &AnnotationCreateRequest,
) -> AppResult<AnnotationItem> {
    create_annotation_for_user(pool, None, req).await
}

pub async fn create_annotation_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    req: &AnnotationCreateRequest,
) -> AppResult<AnnotationItem> {
    let owner = normalize_owner_id(user_id_opt);
    let raw_pid = if req.project_id.trim().is_empty() {
        DEFAULT_PROJECT_ID
    } else {
        req.project_id.trim()
    };
    let pid = validate_id(raw_pid, "project_id")?;

    if req.line_no < 1 {
        return Err(AppError::BadRequest("line_no must be >= 1".into()));
    }
    if let Some(p) = req.para_num {
        if p < 1 {
            return Err(AppError::BadRequest("para_num must be >= 1".into()));
        }
    }

    let (norm_law, norm_file, norm_case, fallback_title) = match req.target_kind {
        TargetKind::Article => {
            let lp = req
                .law_path
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    AppError::BadRequest(
                        "Article annotations require both 'law_path' and 'file'".into(),
                    )
                })?;
            let fl = req
                .file
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    AppError::BadRequest(
                        "Article annotations require both 'law_path' and 'file'".into(),
                    )
                })?;
            let nl = validate_rel_segments(lp, "law_path")?;
            let nf = validate_rel_segments(fl, "file")?;
            let fb = format!("{nl} ({nf})");
            (Some(nl), Some(nf), None, fb)
        }
        TargetKind::Case => {
            let cid = req
                .case_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| AppError::BadRequest("Case annotations require 'case_id'".into()))?;
            let nc = validate_case_id_value(cid)?;
            let fb = format!("判例 {nc}");
            (None, None, Some(nc), fb)
        }
    };

    let cleaned_title = clean_single_line(&req.target_title, MAX_TITLE_LEN);
    let target_title = if cleaned_title.is_empty() {
        fallback_title
    } else {
        cleaned_title
    };
    let quote_text = clean_multiline(&req.quote_text, MAX_QUOTE_LEN);
    let memo = clean_multiline(&req.memo, MAX_MEMO_LEN);
    let tags = sanitize_tags(&req.tags);
    let now = utc_now_iso();
    let hex = Uuid::new_v4().simple().to_string();
    let ann_id = format!("ann_{}", &hex[..12]);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::Internal(format!("Transaction begin failed: {e}")))?;

    let proj_exists: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM workspace_projects p
            WHERE p.id = $1
              AND ($2::text IS NULL OR p.user_id = $2 OR (p.user_id IS NULL AND (p.id = 'default' OR $2 = 'default')))
        )
        "#,
    )
    .bind(&pid)
    .bind(&owner)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Project check failed: {e}")))?;
    if !proj_exists {
        return Err(AppError::NotFound(format!("Project not found: {pid}")));
    }

    let row = sqlx::query(
        r#"
        INSERT INTO workspace_annotations (
            id, project_id, target_kind, law_path, file, case_id,
            target_title, line_no, para_num, quote_text, memo, color,
            tags, created_at, updated_at, user_id
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
        RETURNING id, project_id, target_kind, law_path, file, case_id,
                  target_title, line_no, para_num, quote_text, memo, color,
                  tags, created_at, updated_at
        "#,
    )
    .bind(&ann_id)
    .bind(&pid)
    .bind(req.target_kind.as_str())
    .bind(&norm_law)
    .bind(&norm_file)
    .bind(&norm_case)
    .bind(&target_title)
    .bind(req.line_no)
    .bind(req.para_num)
    .bind(&quote_text)
    .bind(&memo)
    .bind(req.color.as_str())
    .bind(&tags)
    .bind(&now)
    .bind(&now)
    .bind(&owner)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to insert annotation: {e}")))?;

    sqlx::query("UPDATE workspace_projects SET updated_at = $1 WHERE id = $2")
        .bind(&now)
        .bind(&pid)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to touch project updated_at: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| AppError::Internal(format!("Transaction commit failed: {e}")))?;

    Ok(row_to_annotation(&row))
}

pub async fn update_annotation(
    pool: &PgPool,
    annotation_id: &str,
    req: &AnnotationUpdateRequest,
) -> AppResult<AnnotationItem> {
    update_annotation_for_user(pool, None, annotation_id, req).await
}

pub async fn update_annotation_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    annotation_id: &str,
    req: &AnnotationUpdateRequest,
) -> AppResult<AnnotationItem> {
    let aid = validate_id(annotation_id, "annotation_id")?;
    let owner = normalize_owner_id(user_id_opt);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::Internal(format!("Transaction begin failed: {e}")))?;

    let existing = sqlx::query(
        r#"
        SELECT a.id, a.project_id, a.target_kind, a.law_path, a.file, a.case_id,
               a.target_title, a.line_no, a.para_num, a.quote_text, a.memo, a.color,
               a.tags, a.created_at, a.updated_at
        FROM workspace_annotations a
        JOIN workspace_projects p ON p.id = a.project_id
        WHERE a.id = $1
          AND ($2::text IS NULL OR (
              (p.user_id = $2 OR (p.user_id IS NULL AND (p.id = 'default' OR $2 = 'default')))
              AND (a.user_id = $2 OR (a.user_id IS NULL AND (p.user_id = $2 OR $2 = 'default')))
          ))
        "#,
    )
    .bind(&aid)
    .bind(&owner)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to fetch annotation: {e}")))?
    .ok_or_else(|| AppError::NotFound(format!("Annotation not found: {aid}")))?;

    let existing_item = row_to_annotation(&existing);
    let old_pid = existing_item.project_id.clone();
    let mut new_pid = existing_item.project_id;
    let mut new_title = existing_item.target_title;
    let mut new_line_no = existing_item.line_no;
    let mut new_para_num = existing_item.para_num;
    let mut new_quote = existing_item.quote_text;
    let mut new_memo = existing_item.memo;
    let mut new_color = existing_item.color;
    let mut new_tags = existing_item.tags;

    if let Some(ref pid_raw) = req.project_id {
        let candidate_pid = validate_id(pid_raw, "project_id")?;
        let exists: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS(
                SELECT 1 FROM workspace_projects p
                WHERE p.id = $1
                  AND ($2::text IS NULL OR p.user_id = $2 OR (p.user_id IS NULL AND (p.id = 'default' OR $2 = 'default')))
            )
            "#,
        )
        .bind(&candidate_pid)
        .bind(&owner)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::Internal(format!("Project check failed: {e}")))?;
        if !exists {
            return Err(AppError::NotFound(format!(
                "Project not found: {candidate_pid}"
            )));
        }
        new_pid = candidate_pid;
    }

    if let Some(ref title_raw) = req.target_title {
        let cleaned = clean_single_line(title_raw, MAX_TITLE_LEN);
        if cleaned.is_empty() {
            return Err(AppError::BadRequest("target_title cannot be empty".into()));
        }
        new_title = cleaned;
    }

    if let Some(lno) = req.line_no {
        if lno < 1 {
            return Err(AppError::BadRequest("line_no must be >= 1".into()));
        }
        new_line_no = lno;
    }

    if let Some(pnum) = req.para_num {
        if pnum < 1 {
            return Err(AppError::BadRequest("para_num must be >= 1".into()));
        }
        new_para_num = Some(pnum);
    }

    if let Some(ref quote_raw) = req.quote_text {
        new_quote = clean_multiline(quote_raw, MAX_QUOTE_LEN);
    }

    if let Some(ref memo_raw) = req.memo {
        new_memo = clean_multiline(memo_raw, MAX_MEMO_LEN);
    }

    if let Some(c) = req.color {
        new_color = c;
    }

    if let Some(ref tags_raw) = req.tags {
        new_tags = sanitize_tags(tags_raw);
    }

    let now = utc_now_iso();
    let updated = sqlx::query(
        r#"
        UPDATE workspace_annotations
        SET project_id = $1, target_title = $2, line_no = $3, para_num = $4,
            quote_text = $5, memo = $6, color = $7, tags = $8, updated_at = $9
        WHERE id = $10
        RETURNING id, project_id, target_kind, law_path, file, case_id,
                  target_title, line_no, para_num, quote_text, memo, color,
                  tags, created_at, updated_at
        "#,
    )
    .bind(&new_pid)
    .bind(&new_title)
    .bind(new_line_no)
    .bind(new_para_num)
    .bind(&new_quote)
    .bind(&new_memo)
    .bind(new_color.as_str())
    .bind(&new_tags)
    .bind(&now)
    .bind(&aid)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to update annotation: {e}")))?;

    sqlx::query("UPDATE workspace_projects SET updated_at = $1 WHERE id = $2")
        .bind(&now)
        .bind(&new_pid)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to update project timestamp: {e}")))?;

    if new_pid != old_pid {
        sqlx::query("UPDATE workspace_projects SET updated_at = $1 WHERE id = $2")
            .bind(&now)
            .bind(&old_pid)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to update old project timestamp: {e}")))?;
    }

    tx.commit()
        .await
        .map_err(|e| AppError::Internal(format!("Transaction commit failed: {e}")))?;

    Ok(row_to_annotation(&updated))
}

pub async fn delete_annotation(pool: &PgPool, annotation_id: &str) -> AppResult<String> {
    delete_annotation_for_user(pool, None, annotation_id).await
}

pub async fn delete_annotation_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    annotation_id: &str,
) -> AppResult<String> {
    let aid = validate_id(annotation_id, "annotation_id")?;
    let owner = normalize_owner_id(user_id_opt);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::Internal(format!("Transaction begin failed: {e}")))?;

    let project_id: Option<String> = sqlx::query_scalar(
        r#"
        DELETE FROM workspace_annotations a
        USING workspace_projects p
        WHERE a.id = $1
          AND p.id = a.project_id
          AND ($2::text IS NULL OR (
              (p.user_id = $2 OR (p.user_id IS NULL AND (p.id = 'default' OR $2 = 'default')))
              AND (a.user_id = $2 OR (a.user_id IS NULL AND (p.user_id = $2 OR $2 = 'default')))
          ))
        RETURNING a.project_id
        "#,
    )
    .bind(&aid)
    .bind(&owner)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to delete annotation: {e}")))?;

    let Some(pid) = project_id else {
        return Err(AppError::NotFound(format!("Annotation not found: {aid}")));
    };

    let now = utc_now_iso();
    sqlx::query("UPDATE workspace_projects SET updated_at = $1 WHERE id = $2")
        .bind(&now)
        .bind(&pid)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to touch project updated_at: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| AppError::Internal(format!("Transaction commit failed: {e}")))?;

    Ok(aid)
}

// ---------------------------------------------------------------------------
// Export Generator (Markdown / JSON) — 1:1 parity with Python workspace_service.py
// ---------------------------------------------------------------------------

async fn fetch_project_chat_sessions(
    pool: &PgPool,
    project_id: &str,
    user_id_opt: Option<&str>,
) -> AppResult<Vec<ChatSessionSummary>> {
    let owner = normalize_owner_id(user_id_opt);
    let rows = sqlx::query(
        r#"
        SELECT s.id, s.project_id, s.title, s.target_kind, s.law_path, s.file, s.case_id,
               s.archived, s.pinned, s.created_at, s.updated_at,
               (SELECT COUNT(*) FROM ai_chat_messages m WHERE m.session_id = s.id) AS message_count,
               COALESCE((
                   SELECT LEFT(m.content, 200)
                   FROM ai_chat_messages m
                   WHERE m.session_id = s.id
                   ORDER BY m.created_at DESC
                   LIMIT 1
               ), '') AS last_message_preview
        FROM ai_chat_sessions s
        WHERE s.project_id = $1
          AND ($2::text IS NULL OR s.user_id = $2 OR ($2 = 'default' AND s.user_id IS NULL))
        ORDER BY s.pinned DESC, s.updated_at DESC
        "#,
    )
    .bind(project_id)
    .bind(&owner)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to load project AI chat sessions: {e}")))?;

    Ok(rows
        .iter()
        .map(|r| {
            let created_ts: DateTime<Utc> = r
                .try_get::<DateTime<Utc>, _>("created_at")
                .unwrap_or_else(|_| Utc::now());
            let updated_ts: DateTime<Utc> = r
                .try_get::<DateTime<Utc>, _>("updated_at")
                .unwrap_or_else(|_| Utc::now());
            ChatSessionSummary {
                id: r.try_get("id").unwrap_or_default(),
                project_id: r.try_get("project_id").ok().flatten(),
                title: r.try_get("title").unwrap_or_default(),
                target_kind: r
                    .try_get("target_kind")
                    .unwrap_or_else(|_| "article".to_string()),
                law_path: r.try_get("law_path").ok().flatten(),
                file: r.try_get("file").ok().flatten(),
                case_id: r.try_get("case_id").ok().flatten(),
                archived: r.try_get("archived").unwrap_or(false),
                pinned: r.try_get("pinned").unwrap_or(false),
                message_count: r.try_get("message_count").unwrap_or(0),
                last_message_preview: r.try_get("last_message_preview").unwrap_or_default(),
                created_at: created_ts.to_rfc3339_opts(SecondsFormat::Secs, true),
                updated_at: updated_ts.to_rfc3339_opts(SecondsFormat::Secs, true),
            }
        })
        .collect())
}

pub async fn export_project(
    pool: &PgPool,
    project_id: &str,
    fmt: &str,
) -> AppResult<WorkspaceExportResponse> {
    export_project_for_user(pool, None, project_id, fmt).await
}

pub async fn export_project_for_user(
    pool: &PgPool,
    user_id_opt: Option<&str>,
    project_id: &str,
    fmt: &str,
) -> AppResult<WorkspaceExportResponse> {
    let pid = validate_id(project_id, "project_id")?;
    let owner = normalize_owner_id(user_id_opt);
    let format = match fmt.trim().to_ascii_lowercase().as_str() {
        "" | "markdown" => ExportFormat::Markdown,
        "json" => ExportFormat::Json,
        _ => {
            return Err(AppError::BadRequest(
                "format must be 'markdown' or 'json'".into(),
            ));
        }
    };

    let project = fetch_project_summary(pool, &pid, user_id_opt)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Project not found: {pid}")))?;

    let rows = sqlx::query(
        r#"
        SELECT a.id, a.project_id, a.target_kind, a.law_path, a.file, a.case_id,
               a.target_title, a.line_no, a.para_num, a.quote_text, a.memo, a.color,
               a.tags, a.created_at, a.updated_at
        FROM workspace_annotations a
        JOIN workspace_projects p ON p.id = a.project_id
        WHERE a.project_id = $1
          AND ($2::text IS NULL OR a.user_id = $2 OR (a.user_id IS NULL AND (p.user_id = $2 OR $2 = 'default')))
        ORDER BY a.target_kind ASC,
                 COALESCE(a.law_path, '') ASC,
                 COALESCE(a.file, '') ASC,
                 COALESCE(a.case_id, '') ASC,
                 a.line_no ASC,
                 a.created_at ASC
        "#,
    )
    .bind(&pid)
    .bind(&owner)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to load annotations for export: {e}")))?;

    let annotations: Vec<AnnotationItem> = rows.iter().map(row_to_annotation).collect();
    let chat_sessions = fetch_project_chat_sessions(pool, &pid, user_id_opt)
        .await
        .unwrap_or_default();

    match format {
        ExportFormat::Json => {
            let article_count = annotations
                .iter()
                .filter(|a| a.target_kind == TargetKind::Article)
                .count();
            let case_count = annotations
                .iter()
                .filter(|a| a.target_kind == TargetKind::Case)
                .count();
            let payload = json!({
                "exported_at": utc_now_iso(),
                "project": project,
                "summary": {
                    "total": annotations.len(),
                    "article_count": article_count,
                    "case_count": case_count,
                    "chat_session_count": chat_sessions.len(),
                },
                "annotations": annotations,
                "ai_chat_sessions": chat_sessions,
            });
            let content = serde_json::to_string_pretty(&payload)?;
            let filename = safe_export_filename(&project.name, &project.id, "json");
            Ok(WorkspaceExportResponse {
                project_id: project.id,
                project_name: project.name,
                format: ExportFormat::Json,
                filename,
                content,
            })
        }
        ExportFormat::Markdown => {
            let content = render_markdown_with_chats(&project, &annotations, &chat_sessions);
            let filename = safe_export_filename(&project.name, &project.id, "md");
            Ok(WorkspaceExportResponse {
                project_id: project.id,
                project_name: project.name,
                format: ExportFormat::Markdown,
                filename,
                content,
            })
        }
    }
}

pub fn render_markdown(project: &ProjectSummary, annotations: &[AnnotationItem]) -> String {
    render_markdown_with_chats(project, annotations, &[])
}

pub fn render_markdown_with_chats(
    project: &ProjectSummary,
    annotations: &[AnnotationItem],
    chat_sessions: &[ChatSessionSummary],
) -> String {
    let article_notes: Vec<&AnnotationItem> = annotations
        .iter()
        .filter(|a| a.target_kind == TargetKind::Article)
        .collect();
    let case_notes: Vec<&AnnotationItem> = annotations
        .iter()
        .filter(|a| a.target_kind == TargetKind::Case)
        .collect();

    let mut lines: Vec<String> = vec![format!("# {}", project.name), String::new()];
    if !project.description.is_empty() {
        lines.extend(format_blockquote(&project.description));
        lines.push(String::new());
    }

    lines.extend([
        format!("- **案件ID**: `{}`", project.id),
        format!("- **エクスポート日時**: {}", jst_now_display()),
        format!(
            "- **合計メモ数**: {}件（条文メモ: {}件 / 判例メモ: {}件 / AIチャット: {}件）",
            annotations.len(),
            article_notes.len(),
            case_notes.len(),
            chat_sessions.len(),
        ),
        String::new(),
        "---".to_string(),
        String::new(),
        "## 条文メモ・ハイライト".to_string(),
        String::new(),
    ]);

    if article_notes.is_empty() {
        lines.push("*（条文メモ・ハイライトはまだありません）*".to_string());
        lines.push(String::new());
    } else {
        // Group preserving order by (law_path, file)
        let mut group_keys: VecDeque<(String, String)> = VecDeque::new();
        let mut groups: std::collections::HashMap<(String, String), Vec<&AnnotationItem>> =
            std::collections::HashMap::new();
        for ann in &article_notes {
            let key = (
                ann.law_path.clone().unwrap_or_default(),
                ann.file.clone().unwrap_or_default(),
            );
            if !groups.contains_key(&key) {
                group_keys.push_back(key.clone());
            }
            groups.entry(key).or_default().push(*ann);
        }

        for key in group_keys {
            let Some(group) = groups.get(&key) else {
                continue;
            };
            let (ref lp, ref fnm) = key;
            let heading_title = if !group[0].target_title.is_empty() {
                group[0].target_title.clone()
            } else {
                format!("{lp}/{fnm}")
            };
            let ref_code = format!("{lp}/{fnm}").trim_matches('/').to_string();
            lines.push(format!("### {heading_title} (`{ref_code}`)"));
            lines.push(String::new());

            for ann in group {
                let c_label = color_label_ja(ann.color);
                let para_part = ann
                    .para_num
                    .map(|p| format!("（第{p}項）"))
                    .unwrap_or_default();
                lines.push(format!("#### L{}{para_part} · {c_label}", ann.line_no));
                lines.push(String::new());

                if !ann.quote_text.is_empty() {
                    lines.extend(format_blockquote(&ann.quote_text));
                    lines.push(String::new());
                }
                if !ann.memo.is_empty() {
                    lines.push("**メモ**:".to_string());
                    lines.push(String::new());
                    lines.push(ann.memo.clone());
                    lines.push(String::new());
                }
                if !ann.tags.is_empty() {
                    let chips = ann
                        .tags
                        .iter()
                        .map(|t| format!("`#{t}`"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    lines.push(format!("**タグ**: {chips}"));
                    lines.push(String::new());
                }
                lines.push(format!("*更新日時: {}*", ann.updated_at));
                lines.push(String::new());
            }
        }
    }

    lines.extend([
        "---".to_string(),
        String::new(),
        "## 判例メモ・ハイライト".to_string(),
        String::new(),
    ]);

    if case_notes.is_empty() {
        lines.push("*（判例メモ・ハイライトはまだありません）*".to_string());
        lines.push(String::new());
    } else {
        let mut group_keys: VecDeque<String> = VecDeque::new();
        let mut groups: std::collections::HashMap<String, Vec<&AnnotationItem>> =
            std::collections::HashMap::new();
        for ann in &case_notes {
            let key = ann.case_id.clone().unwrap_or_default();
            if !groups.contains_key(&key) {
                group_keys.push_back(key.clone());
            }
            groups.entry(key).or_default().push(*ann);
        }

        for cid in group_keys {
            let Some(group) = groups.get(&cid) else {
                continue;
            };
            let heading_title = if !group[0].target_title.is_empty() {
                group[0].target_title.clone()
            } else {
                format!("判例 {cid}")
            };
            lines.push(format!("### {heading_title} (`case:{cid}`)"));
            lines.push(String::new());

            for ann in group {
                let c_label = color_label_ja(ann.color);
                lines.push(format!("#### L{} · {c_label}", ann.line_no));
                lines.push(String::new());

                if !ann.quote_text.is_empty() {
                    lines.extend(format_blockquote(&ann.quote_text));
                    lines.push(String::new());
                }
                if !ann.memo.is_empty() {
                    lines.push("**メモ**:".to_string());
                    lines.push(String::new());
                    lines.push(ann.memo.clone());
                    lines.push(String::new());
                }
                if !ann.tags.is_empty() {
                    let chips = ann
                        .tags
                        .iter()
                        .map(|t| format!("`#{t}`"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    lines.push(format!("**タグ**: {chips}"));
                    lines.push(String::new());
                }
                lines.push(format!("*更新日時: {}*", ann.updated_at));
                lines.push(String::new());
            }
        }
    }

    lines.extend([
        "---".to_string(),
        String::new(),
        "## AI チャットセッション".to_string(),
        String::new(),
    ]);

    if chat_sessions.is_empty() {
        lines.push("*（この案件に紐づく AI チャットセッションはまだありません）*".to_string());
        lines.push(String::new());
    } else {
        for sess in chat_sessions {
            let mut badges = Vec::new();
            if sess.pinned {
                badges.push("📌 ピン留め");
            }
            if sess.archived {
                badges.push("アーカイブ");
            }
            let badge_str = if badges.is_empty() {
                String::new()
            } else {
                format!(" [{}]", badges.join(" / "))
            };
            lines.push(format!("### {}{badge_str}", sess.title));
            lines.push(String::new());

            let target_ref = match (
                sess.law_path.as_deref(),
                sess.file.as_deref(),
                sess.case_id.as_deref(),
            ) {
                (Some(lp), Some(fl), _) => format!("`{lp}/{fl}`"),
                (_, _, Some(cid)) => format!("`case:{cid}`"),
                _ => "全般".to_string(),
            };
            lines.push(format!(
                "- **対象**: {target_ref} · **メッセージ数**: {}件 · **更新日時**: {}",
                sess.message_count, sess.updated_at
            ));
            lines.push(String::new());
            if !sess.last_message_preview.trim().is_empty() {
                lines.extend(format_blockquote(&sess.last_message_preview));
                lines.push(String::new());
            }
        }
    }

    format!("{}\n", lines.join("\n").trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_tags() {
        let tags = vec![
            "#労働法, ＃有給休暇、労働法".to_string(),
            "  #  テスト  ".to_string(),
            "".to_string(),
        ];
        assert_eq!(sanitize_tags(&tags), vec!["労働法", "有給休暇", "テスト"]);
    }

    #[test]
    fn test_safe_export_filename() {
        assert_eq!(
            safe_export_filename("一般リサーチ", "default", "md"),
            "一般リサーチ.md"
        );
        assert_eq!(
            safe_export_filename("a/b:c*d?", "prj_1", "json"),
            "a_b_c_d.json"
        );
    }
}
