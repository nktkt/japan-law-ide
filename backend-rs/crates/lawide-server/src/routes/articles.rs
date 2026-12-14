//! Article content, hover preview, blame, history, diff, mishiko, junyo, references,
//! and call graph routes (9 endpoints).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use axum::{extract::State, Json};
use lawide_db::ArticleGraphParams;
use lawide_git::compute_article_diff;
use lawide_models::{
    validate_article_file, validate_branch, validate_git_sha, validate_iso_date,
    AppError, AppResult, ArticleBlameResponse, ArticleDiffResponse,
    ArticleGraphResponse, ArticleHistoryResponse, ArticleJunyoResponse, ArticleMishikoResponse,
    ArticleReferencesResponse, ArticleResponse, ArticleSpan, DefinitionInfo, HoverResponse,
};
use lawide_parser::{
    analyze_article_junyo, extract_law_definitions_and_aliases, extract_quick_article_header,
    load_target_from_catalog, parse_article,
};
use serde::Deserialize;

use crate::hover::build_hover_paragraphs;
use crate::query::{
    empty_string_as_false, empty_string_as_none, empty_string_as_none_str,
    parse_opt_i64_with_default, AppQuery,
};
use crate::state::AppState;

// ---------------------------------------------------------------------------
// Query Structs
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ArticleQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub date: Option<String>,
    #[serde(default)]
    pub branch: String,
}

#[derive(Debug, Deserialize)]
pub struct HoverQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub para: Option<i32>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub item: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub date: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_false")]
    pub compare_current: bool,
}

#[derive(Debug, Deserialize)]
pub struct LawFileQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
}

#[derive(Debug, Deserialize)]
pub struct ArticleDiffQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub from_sha: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub to_sha: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub from_date: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub to_date: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ArticleJunyoQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub date: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ArticleGraphQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub max_incoming: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub max_outgoing: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub max_cases: Option<i64>,
}

// ---------------------------------------------------------------------------
// 1. GET /api/article
// ---------------------------------------------------------------------------

pub async fn get_article(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<ArticleQuery>,
) -> AppResult<Json<ArticleResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, false)?;
    let (file_name, file_path) = validate_article_file(&law_dir, &params.file, false)?;
    let branch_raw = if params.branch.trim().is_empty() {
        "main"
    } else {
        params.branch.trim()
    };
    let branch_norm = validate_branch(branch_raw)?;
    let date_norm = match params.date.as_deref() {
        Some(d) => Some(validate_iso_date(d, "date")?),
        None => None,
    };

    let state_bg = Arc::clone(&state);
    let resp = tokio::task::spawn_blocking(move || -> AppResult<ArticleResponse> {
        let mishiko_idx = state_bg.catalog.get_mishiko_index();
        let mishiko_summary = state_bg
            .git
            .get_mishiko_summary_for_file(&law_path, &file_name, &mishiko_idx);
        let has_mishiko = mishiko_summary.is_some();

        let raw_markdown: String;
        let commit_sha: Option<String>;
        let mut in_force_date: Option<String>;
        let effective_branch: String;

        if let Some(ref date_str) = date_norm {
            effective_branch = "main".to_string();
            let hist_paths = state_bg.catalog.get_historical_paths(&law_path);
            if let Some(resolved) =
                state_bg
                    .git
                    .resolve_file_at_date(&law_path, &file_name, date_str, &hist_paths)
            {
                raw_markdown = resolved.content;
                commit_sha = resolved.commit_sha;
                in_force_date = resolved.in_force_date;
            } else if let Some(fb) = state_bg.git.resolve_file_at_date_with_fallback(
                &law_path,
                &file_name,
                date_str,
                &hist_paths,
                false,
                Some(&file_path),
            ) {
                raw_markdown = fb.content;
                commit_sha = fb.status.resolved_commit_sha;
                in_force_date = fb.status.resolved_in_force_date;
            } else {
                return Err(AppError::NotFound(format!(
                    "No version of {law_path}/{file_name} found in force on {date_str}"
                )));
            }
        } else if branch_norm == "mishiko" {
            effective_branch = "mishiko".to_string();
            let mishiko_ref = state_bg
                .git
                .get_mishiko_ref()
                .ok_or_else(|| AppError::NotFound("mishiko branch is not available".into()))?;
            let rel = format!("{law_path}/{file_name}");
            raw_markdown = state_bg
                .git
                .read_file_at_ref(&mishiko_ref, &rel)
                .ok_or_else(|| {
                    AppError::NotFound(format!(
                        "Article not found on mishiko branch: {law_path}/{file_name}"
                    ))
                })?;
            let m_change = mishiko_idx
                .by_law
                .get(&law_path)
                .and_then(|e| e.files.get(&file_name));
            commit_sha = m_change
                .and_then(|c| c.commit_sha.clone())
                .or_else(|| state_bg.git.get_head_sha("mishiko"));
            in_force_date = m_change.and_then(|c| c.in_force_date.clone());
        } else {
            effective_branch = "main".to_string();
            if !file_path.is_file() {
                return Err(AppError::NotFound(format!(
                    "Article not found: {law_path}/{file_name}"
                )));
            }
            raw_markdown = std::fs::read_to_string(&file_path).map_err(|_| {
                AppError::NotFound(format!("Article not found: {law_path}/{file_name}"))
            })?;
            let hist_paths = state_bg.catalog.get_historical_paths(&law_path);
            if let Some(latest_meta) =
                state_bg
                    .git
                    .get_latest_file_commit(&law_path, &file_name, &hist_paths)
            {
                commit_sha = Some(latest_meta.sha);
                in_force_date = latest_meta.in_force;
            } else {
                commit_sha = state_bg.git.get_head_sha("main");
                in_force_date = None;
            }
        }

        let law_summary = state_bg.get_or_synthetic_law(&law_path);
        if in_force_date.is_none() && date_norm.is_none() && branch_norm == "main" {
            in_force_date = law_summary.latest_in_force.clone();
        }

        let (defs, aliases) = if law_dir.is_dir() {
            extract_law_definitions_and_aliases(&law_dir, &law_path, Some(&state_bg.parser_catalog))
        } else {
            (Vec::new(), Default::default())
        };

        let parsed = parse_article(
            &raw_markdown,
            &law_path,
            &file_name,
            &state_bg.parser_catalog,
            &defs,
            &aliases,
        );

        let fallback_stem = Path::new(&file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&file_name)
            .to_string();

        Ok(ArticleResponse {
            law: law_summary,
            file: file_name,
            article_num: if parsed.article_num.is_empty() {
                fallback_stem
            } else {
                parsed.article_num
            },
            caption: parsed.caption,
            branch: effective_branch,
            as_of_date: date_norm,
            commit_sha,
            in_force_date,
            raw_markdown,
            has_mishiko,
            mishiko_summary,
            paragraphs: parsed.paragraphs,
            definitions_in_article: parsed.definitions_in_article,
            outgoing_refs: parsed.outgoing_refs,
        })
    })
    .await
    .map_err(|e| AppError::Internal(format!("Article worker failed: {e}")))??;

    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// 2. GET /api/hover
// ---------------------------------------------------------------------------

pub async fn get_article_hover(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<HoverQuery>,
) -> AppResult<Json<HoverResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, false)?;
    let (file_name, file_path) = validate_article_file(&law_dir, &params.file, false)?;
    if let Some(p) = params.para {
        if p < 1 {
            return Err(AppError::BadRequest("para must be >= 1".into()));
        }
    }
    let date_norm = match params.date.as_deref() {
        Some(d) => Some(validate_iso_date(d, "date")?),
        None => None,
    };
    let compare_current = params.compare_current;
    let target_para = params.para;
    let target_item = params.item;

    let state_bg = Arc::clone(&state);
    let resp = tokio::task::spawn_blocking(move || -> AppResult<HoverResponse> {
        let mut resolved_in_force_date: Option<String> = None;
        let mut predates_history = false;
        let mut amended_since = false;
        let mut amendment_count_since = 0;
        let mut latest_in_force_date: Option<String> = None;

        let raw_markdown = if let Some(ref date_str) = date_norm {
            let hist_paths = state_bg.catalog.get_historical_paths(&law_path);
            let fb = state_bg
                .git
                .resolve_file_at_date_with_fallback(
                    &law_path,
                    &file_name,
                    date_str,
                    &hist_paths,
                    compare_current,
                    Some(&file_path),
                )
                .ok_or_else(|| {
                    AppError::NotFound(format!(
                        "Article not found in force on {date_str}: {law_path}/{file_name}"
                    ))
                })?;
            resolved_in_force_date = fb.status.resolved_in_force_date;
            predates_history = fb.status.predates_history;
            latest_in_force_date = fb.status.latest_in_force_date;
            if compare_current {
                amended_since = fb.status.amended_since;
                amendment_count_since = fb.status.amendment_count_since;
            }
            fb.content
        } else {
            if !file_path.is_file() {
                return Err(AppError::NotFound(format!(
                    "Article not found: {law_path}/{file_name}"
                )));
            }
            std::fs::read_to_string(&file_path).map_err(|_| {
                AppError::NotFound(format!("Article not found: {law_path}/{file_name}"))
            })?
        };

        let law_summary = state_bg.get_or_synthetic_law(&law_path);
        let (article_num, caption) = extract_quick_article_header(&raw_markdown, &file_name);
        let paragraphs =
            build_hover_paragraphs(&raw_markdown, target_para, target_item.as_deref());

        let mishiko_idx = state_bg.catalog.get_mishiko_index();
        let has_mishiko = mishiko_idx
            .by_law
            .get(&law_path)
            .map(|e| e.files.contains_key(&file_name))
            .unwrap_or(false);

        Ok(HoverResponse {
            law_path,
            law_title: law_summary.title,
            law_num: law_summary.law_num,
            file: file_name,
            article_num,
            caption,
            target_para,
            paragraphs,
            has_mishiko,
            as_of_date: date_norm,
            resolved_in_force_date,
            predates_history,
            amended_since,
            amendment_count_since,
            latest_in_force_date,
        })
    })
    .await
    .map_err(|e| AppError::Internal(format!("Hover worker failed: {e}")))??;

    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// 3. GET /api/article/blame
// ---------------------------------------------------------------------------

pub async fn get_article_blame(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<LawFileQuery>,
) -> AppResult<Json<ArticleBlameResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, true)?;
    let (file_name, _) = validate_article_file(&law_dir, &params.file, true)?;
    let hist_paths = state.catalog.get_historical_paths(&law_path);
    let resp = state
        .git
        .get_article_blame_async(law_path, file_name, hist_paths)
        .await?;
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// 4. GET /api/article/history
// ---------------------------------------------------------------------------

pub async fn get_article_history(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<LawFileQuery>,
) -> AppResult<Json<ArticleHistoryResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, false)?;
    let (file_name, _) = validate_article_file(&law_dir, &params.file, false)?;
    let hist_paths = state.catalog.get_historical_paths(&law_path);
    let resp = state
        .git
        .get_article_history_async(law_path, file_name, hist_paths)
        .await?;
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// 5. GET /api/article/diff
// ---------------------------------------------------------------------------

fn short_sha(sha: &str) -> &str {
    &sha[..sha.len().min(8)]
}

pub async fn get_article_diff(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<ArticleDiffQuery>,
) -> AppResult<Json<ArticleDiffResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, false)?;
    let (file_name, file_path) = validate_article_file(&law_dir, &params.file, false)?;

    let f_sha = match params.from_sha.as_deref() {
        Some(s) => Some(validate_git_sha(s, "from_sha")?),
        None => None,
    };
    let t_sha = match params.to_sha.as_deref() {
        Some(s) => Some(validate_git_sha(s, "to_sha")?),
        None => None,
    };
    let f_date = match params.from_date.as_deref() {
        Some(s) => Some(validate_iso_date(s, "from_date")?),
        None => None,
    };
    let t_date = match params.to_date.as_deref() {
        Some(s) => Some(validate_iso_date(s, "to_date")?),
        None => None,
    };

    let state_bg = Arc::clone(&state);
    let resp = tokio::task::spawn_blocking(move || -> AppResult<ArticleDiffResponse> {
        let hist_paths = state_bg.catalog.get_historical_paths(&law_path);

        // Resolve TO version
        let to_text: Option<String>;
        let resolved_to_sha: Option<String>;
        let to_label: String;

        if let Some(ref ts) = t_sha {
            let (txt, t_meta) =
                state_bg
                    .git
                    .read_file_at_sha(ts, &law_path, &file_name, &hist_paths);
            to_text = txt;
            let sha_str = t_meta
                .as_ref()
                .map(|m| m.sha.clone())
                .unwrap_or_else(|| ts.clone());
            to_label = t_meta
                .as_ref()
                .and_then(|m| m.in_force.clone())
                .unwrap_or_else(|| short_sha(&sha_str).to_string());
            resolved_to_sha = Some(sha_str);
        } else if let Some(ref td) = t_date {
            if let Some(res) =
                state_bg
                    .git
                    .resolve_file_at_date(&law_path, &file_name, td, &hist_paths)
            {
                to_text = Some(res.content);
                resolved_to_sha = res.commit_sha;
                let suffix = match res.in_force_date.as_deref() {
                    Some(inf) if inf != td => format!(" ({inf})"),
                    _ => String::new(),
                };
                to_label = format!("{td}時点{suffix}");
            } else if let Some(fb) = state_bg.git.resolve_file_at_date_with_fallback(
                &law_path,
                &file_name,
                td,
                &hist_paths,
                false,
                Some(&file_path),
            ) {
                to_text = Some(fb.content);
                resolved_to_sha = fb.status.resolved_commit_sha;
                let suffix = match fb.status.resolved_in_force_date.as_deref() {
                    Some(inf) => format!(" (最古収録版 {inf})"),
                    None => " (最古収録版)".to_string(),
                };
                to_label = format!("{td}時点{suffix}");
            } else {
                to_text = None;
                resolved_to_sha = None;
                to_label = format!("{td}時点");
            }
        } else {
            to_text = if file_path.is_file() {
                std::fs::read_to_string(&file_path).ok()
            } else {
                let main_ref = state_bg.git.get_main_ref();
                state_bg
                    .git
                    .read_file_at_ref(&main_ref, &format!("{law_path}/{file_name}"))
            };
            let latest = state_bg
                .git
                .get_latest_file_commit(&law_path, &file_name, &hist_paths);
            resolved_to_sha = latest
                .as_ref()
                .map(|m| m.sha.clone())
                .or_else(|| state_bg.git.get_head_sha("main"));
            to_label = match latest.as_ref().and_then(|m| m.in_force.as_deref()) {
                Some(inf) => format!("現行 ({inf})"),
                None => "現行 (main)".to_string(),
            };
        }

        // Resolve FROM version
        let from_text: Option<String>;
        let resolved_from_sha: Option<String>;
        let from_label: String;

        if let Some(ref fs) = f_sha {
            let (txt, f_meta) =
                state_bg
                    .git
                    .read_file_at_sha(fs, &law_path, &file_name, &hist_paths);
            from_text = txt;
            let sha_str = f_meta
                .as_ref()
                .map(|m| m.sha.clone())
                .unwrap_or_else(|| fs.clone());
            from_label = f_meta
                .as_ref()
                .and_then(|m| m.in_force.clone())
                .unwrap_or_else(|| short_sha(&sha_str).to_string());
            resolved_from_sha = Some(sha_str);
        } else if let Some(ref fd) = f_date {
            if let Some(res) =
                state_bg
                    .git
                    .resolve_file_at_date(&law_path, &file_name, fd, &hist_paths)
            {
                from_text = Some(res.content);
                resolved_from_sha = res.commit_sha;
                let suffix = match res.in_force_date.as_deref() {
                    Some(inf) if inf != fd => format!(" ({inf})"),
                    _ => String::new(),
                };
                from_label = format!("{fd}時点{suffix}");
            } else if let Some(fb) = state_bg.git.resolve_file_at_date_with_fallback(
                &law_path,
                &file_name,
                fd,
                &hist_paths,
                false,
                Some(&file_path),
            ) {
                from_text = Some(fb.content);
                resolved_from_sha = fb.status.resolved_commit_sha;
                let suffix = match fb.status.resolved_in_force_date.as_deref() {
                    Some(inf) => format!(" (最古収録版 {inf})"),
                    None => " (最古収録版)".to_string(),
                };
                from_label = format!("{fd}時点{suffix}");
            } else {
                from_text = None;
                resolved_from_sha = None;
                from_label = format!("{fd}時点");
            }
        } else {
            // Default to immediate previous revision before resolved_to_sha
            let records = state_bg
                .git
                .get_article_history_records(&law_path, &file_name, &hist_paths);
            let mut prev_rec = None;
            let mut matched_to = false;

            if !records.is_empty() {
                if let Some(ref to_s) = resolved_to_sha {
                    for (i, rec) in records.iter().enumerate() {
                        if rec.meta.sha == *to_s || rec.meta.sha.starts_with(to_s.as_str()) {
                            matched_to = true;
                            if i + 1 < records.len() {
                                prev_rec = Some(&records[i + 1]);
                            }
                            break;
                        }
                    }
                }
                if !matched_to && t_sha.is_none() && t_date.is_none() && records.len() >= 2 {
                    prev_rec = Some(&records[1]);
                }
            }

            if let Some(prev) = prev_rec {
                resolved_from_sha = Some(prev.meta.sha.clone());
                from_text = state_bg
                    .git
                    .read_file_at_ref(&prev.meta.sha, &prev.path_at_commit)
                    .or_else(|| {
                        state_bg
                            .git
                            .read_file_at_ref(&prev.meta.sha, &format!("{law_path}/{file_name}"))
                    });
                from_label = prev
                    .meta
                    .in_force
                    .clone()
                    .unwrap_or_else(|| short_sha(&prev.meta.sha).to_string());
            } else {
                // Oldest revision edge case
                resolved_from_sha = None;
                from_text = Some(String::new());
                from_label = "(初版以前)".to_string();
            }
        }

        if from_text.is_none() && to_text.is_none() {
            return Err(AppError::NotFound(
                "Neither diff revision could be resolved".into(),
            ));
        }

        Ok(compute_article_diff(
            &law_path,
            &file_name,
            from_text.as_deref().unwrap_or(""),
            to_text.as_deref().unwrap_or(""),
            &from_label,
            &to_label,
            resolved_from_sha,
            resolved_to_sha,
        ))
    })
    .await
    .map_err(|e| AppError::Internal(format!("Diff worker failed: {e}")))??;

    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// 6. GET /api/article/mishiko
// ---------------------------------------------------------------------------

pub async fn get_article_mishiko(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<LawFileQuery>,
) -> AppResult<Json<ArticleMishikoResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, false)?;
    let (file_name, _) = validate_article_file(&law_dir, &params.file, false)?;

    let catalog = Arc::clone(&state.catalog);
    let resp = tokio::task::spawn_blocking(move || catalog.get_article_mishiko(&law_path, &file_name))
        .await
        .map_err(|e| AppError::Internal(format!("Mishiko worker failed: {e}")))??;

    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// 7. GET /api/article/junyo
// ---------------------------------------------------------------------------

pub async fn get_article_junyo(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<ArticleJunyoQuery>,
) -> AppResult<Json<ArticleJunyoResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, false)?;
    let (file_name, file_path) = validate_article_file(&law_dir, &params.file, false)?;
    let date_norm = match params.date.as_deref() {
        Some(d) => Some(validate_iso_date(d, "date")?),
        None => None,
    };

    let state_bg = Arc::clone(&state);
    let resp = tokio::task::spawn_blocking(move || -> AppResult<ArticleJunyoResponse> {
        let raw_markdown = if let Some(ref date_str) = date_norm {
            let hist_paths = state_bg.catalog.get_historical_paths(&law_path);
            let fb = state_bg
                .git
                .resolve_file_at_date_with_fallback(
                    &law_path,
                    &file_name,
                    date_str,
                    &hist_paths,
                    false,
                    Some(&file_path),
                )
                .ok_or_else(|| {
                    AppError::NotFound(format!(
                        "Article not found in force on {date_str}: {law_path}/{file_name}"
                    ))
                })?;
            fb.content
        } else {
            if !file_path.is_file() {
                return Err(AppError::NotFound(format!(
                    "Article not found: {law_path}/{file_name}"
                )));
            }
            std::fs::read_to_string(&file_path).map_err(|_| {
                AppError::NotFound(format!("Article not found: {law_path}/{file_name}"))
            })?
        };

        let aliases = if law_dir.is_dir() {
            let (_, al) = extract_law_definitions_and_aliases(
                &law_dir,
                &law_path,
                Some(&state_bg.parser_catalog),
            );
            Some(al)
        } else {
            None
        };

        let result = analyze_article_junyo(
            &raw_markdown,
            &law_path,
            &file_name,
            &state_bg.parser_catalog,
            aliases.as_ref(),
            date_norm.as_deref(),
            |target_law: &str, target_file: &str| -> Option<(String, String)> {
                if let Some(ref d) = date_norm {
                    let t_hist = state_bg.catalog.get_historical_paths(target_law);
                    let disk_p = state_bg.catalog.repo_dir().join(target_law).join(target_file);
                    let title = state_bg
                        .catalog
                        .get_law(target_law)
                        .map(|l| l.title)
                        .unwrap_or_else(|| target_law.to_string());
                    if let Some(fb) = state_bg.git.resolve_file_at_date_with_fallback(
                        target_law,
                        target_file,
                        d,
                        &t_hist,
                        false,
                        Some(&disk_p),
                    ) {
                        return Some((fb.content, title));
                    }
                }
                load_target_from_catalog(&state_bg.parser_catalog, target_law, target_file)
            },
        );

        Ok(result)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Junyo worker failed: {e}")))??;

    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// 8. GET /api/article/references
// ---------------------------------------------------------------------------

pub async fn get_article_references(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<LawFileQuery>,
) -> AppResult<Json<ArticleReferencesResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, true)?;
    let (file_name, file_path) = validate_article_file(&law_dir, &params.file, true)?;

    let state_bg = Arc::clone(&state);
    let lp_clone = law_path.clone();
    let fn_clone = file_name.clone();
    let (_raw_md, parsed, incoming) = tokio::task::spawn_blocking(move || {
        state_bg.parse_and_same_law_incoming_blocking(&lp_clone, &law_dir, &fn_clone, &file_path)
    })
    .await
    .map_err(|e| AppError::Internal(format!("References worker failed: {e}")))??;

    // Combine definitions declared in this article + unique definitions referenced in this article
    let mut combined_defs: Vec<DefinitionInfo> = Vec::new();
    let mut seen_defs: HashSet<(String, String, String)> = HashSet::new();

    for d in &parsed.definitions_in_article {
        let key = (d.term.clone(), d.def_law.clone(), d.def_file.clone());
        if seen_defs.insert(key) {
            combined_defs.push(d.clone());
        }
    }

    for para in &parsed.paragraphs {
        for span in &para.spans {
            if let ArticleSpan::Definition(ds) = span {
                let key = (ds.term.clone(), ds.def_law.clone(), ds.def_file.clone());
                if seen_defs.insert(key) {
                    combined_defs.push(DefinitionInfo {
                        term: ds.term.clone(),
                        def_kind: ds.def_kind.clone(),
                        def_law: ds.def_law.clone(),
                        def_file: ds.def_file.clone(),
                        def_article_num: ds.def_article_num.clone(),
                        def_para: ds.def_para,
                        def_text: ds.def_text.clone(),
                        scope: "law".to_string(),
                    });
                }
            }
        }
    }

    let (health_res, cross_res) = tokio::join!(
        lawide_db::get_health_stats(&state.pool),
        lawide_db::get_cross_law_incoming(&state.pool, &law_path, &file_name, 50)
    );

    let crossref_index_ready = health_res.map(|h| h.crossref_index_ready).unwrap_or(false);
    let (cross_law_incoming, cross_law_incoming_total, cross_law_law_level_total) =
        if crossref_index_ready {
            cross_res.unwrap_or_default()
        } else {
            (Vec::new(), 0, 0)
        };

    Ok(Json(ArticleReferencesResponse {
        law_path,
        file: file_name,
        incoming,
        outgoing: parsed.outgoing_refs,
        definitions: combined_defs,
        cross_law_incoming,
        cross_law_incoming_total,
        cross_law_law_level_total,
        crossref_index_ready,
    }))
}

// ---------------------------------------------------------------------------
// 9. GET /api/article/graph
// ---------------------------------------------------------------------------

pub async fn get_article_graph(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<ArticleGraphQuery>,
) -> AppResult<Json<ArticleGraphResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, true)?;
    let (file_name, file_path) = validate_article_file(&law_dir, &params.file, true)?;
    let max_incoming =
        parse_opt_i64_with_default(params.max_incoming, 18, 1, 50, "max_incoming")? as usize;
    let max_outgoing =
        parse_opt_i64_with_default(params.max_outgoing, 18, 1, 50, "max_outgoing")? as usize;
    let max_cases = parse_opt_i64_with_default(params.max_cases, 10, 0, 30, "max_cases")? as usize;

    let state_bg = Arc::clone(&state);
    let lp_clone = law_path.clone();
    let fn_clone = file_name.clone();
    let (raw_md, parsed, incoming) = tokio::task::spawn_blocking(move || {
        state_bg.parse_and_same_law_incoming_blocking(&lp_clone, &law_dir, &fn_clone, &file_path)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Graph worker failed: {e}")))??;

    let graph_params = ArticleGraphParams {
        law_path: &law_path,
        file: &file_name,
        same_law_incoming: &incoming,
        outgoing_refs: &parsed.outgoing_refs,
        center_raw_markdown: Some(&raw_md),
        max_incoming,
        max_outgoing,
        max_cases,
    };
    let resp = lawide_db::build_article_graph(&state.pool, &graph_params).await?;
    Ok(Json(resp))
}
