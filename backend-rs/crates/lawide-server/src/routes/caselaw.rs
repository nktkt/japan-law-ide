//! Case Law (裁判例) REST API routes (4 endpoints):
//! `GET /api/cases/stats`, `GET /api/cases`, `GET /api/case`, `GET /api/article/cases`.

use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, OnceLock};

use axum::{extract::State, Json};
use lawide_db::CaseListQuery;
use lawide_git::{run_guarded, LITERAL_PATHSPECS};
use lawide_models::{
    safe_http_url, validate_article_file, validate_case_id, validate_case_path, AppError,
    AppResult, ArticleCasesResponse, CaseDetailResponse, CaseListResponse, CaseSummary,
    CaselawStatsResponse,
};
use lawide_parser::{
    build_source_url, extract_decision_type_and_summary, parse_case_rel_path, sanitize_case_text,
};
use regex::Regex;
use serde::Deserialize;

use crate::query::{
    empty_string_as_none, empty_string_as_none_str, parse_opt_i64_with_default,
    validate_opt_i32_range, AppQuery,
};
use crate::state::AppState;

fn source_file_trailer_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?mi)^Source-file:\s*(\S+)").unwrap())
}

#[derive(Debug, Deserialize)]
pub struct CasesQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub court: String,
    #[serde(default)]
    pub court_group: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub year: Option<i32>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub year_from: Option<i32>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub year_to: Option<i32>,
    #[serde(default)]
    pub case_type: String,
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub sort: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub limit: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub offset: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct CaseDetailQuery {
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "empty_string_as_none_str")]
    pub path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ArticleCasesQuery {
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub file: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub limit: Option<i64>,
}

// ---------------------------------------------------------------------------
// 1. GET /api/cases/stats
// ---------------------------------------------------------------------------

pub async fn get_caselaw_stats(
    State(state): State<Arc<AppState>>,
) -> AppResult<Json<CaselawStatsResponse>> {
    let mut stats = lawide_db::get_caselaw_stats(&state.pool).await?;
    stats.caselaw_ready = state.caselaw_ready;
    Ok(Json(stats))
}

// ---------------------------------------------------------------------------
// 2. GET /api/cases
// ---------------------------------------------------------------------------

pub async fn list_cases(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<CasesQuery>,
) -> AppResult<Json<CaseListResponse>> {
    let sort = if params.sort.trim().is_empty() {
        "date_desc"
    } else {
        params.sort.trim()
    };
    if !matches!(sort, "date_desc" | "date_asc") {
        return Err(AppError::BadRequest(
            "sort must be 'date_desc' or 'date_asc'".into(),
        ));
    }

    let year = validate_opt_i32_range(params.year, 1868, 2100, "year")?;
    let year_from = validate_opt_i32_range(params.year_from, 1868, 2100, "year_from")?;
    let year_to = validate_opt_i32_range(params.year_to, 1868, 2100, "year_to")?;
    let limit = parse_opt_i64_with_default(params.limit, 50, 1, 200, "limit")?;
    let offset = parse_opt_i64_with_default(params.offset, 0, 0, 1_000_000, "offset")?;

    let mut normalized_law = String::new();
    let mut normalized_file = String::new();

    if !params.law.trim().is_empty() {
        let (lp, law_dir) = state.resolve_law(&params.law, false)?;
        normalized_law = lp;
        if !params.file.trim().is_empty() {
            let (fn_norm, _) = validate_article_file(&law_dir, &params.file, false)?;
            normalized_file = fn_norm;
        }
    } else if !params.file.trim().is_empty() {
        let (fn_norm, _) = validate_article_file(state.catalog.repo_dir(), &params.file, false)?;
        normalized_file = fn_norm;
    }

    let query = CaseListQuery {
        q: params.q.trim(),
        court: params.court.trim(),
        court_group: params.court_group.trim(),
        year,
        year_from,
        year_to,
        case_type: params.case_type.trim(),
        law: &normalized_law,
        file: &normalized_file,
        sort,
        limit,
        offset,
    };

    let resp = lawide_db::list_cases(&state.pool, &query).await?;
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// 3. GET /api/case
// ---------------------------------------------------------------------------

fn fetch_caselaw_git_commit_info(
    caselaw_repo_dir: &Path,
    rel_path: &str,
    known_sha: Option<&str>,
) -> (Option<String>, Option<String>) {
    if !caselaw_repo_dir.join(".git").exists() {
        return (known_sha.map(str::to_string), None);
    }

    if let Some(sha) = known_sha.filter(|s| !s.is_empty()) {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(caselaw_repo_dir)
            .args(["show", "-s", "--format=%B", sha]);
        if let Some(out) = run_guarded(cmd, None) {
            if out.status.success() {
                let msg = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return (
                    Some(sha.to_string()),
                    if msg.is_empty() { None } else { Some(msg) },
                );
            }
        }
    }

    // Literal pathspecs: case paths legitimately contain `[`, `]` etc. and must never glob.
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(caselaw_repo_dir)
        .arg(LITERAL_PATHSPECS)
        .args(["log", "-1", "--format=%H\x1f%B", "--", rel_path]);
    if let Some(out) = run_guarded(cmd, None) {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some((sha, body)) = text.split_once('\x1f') {
                let s = sha.trim();
                let b = body.trim();
                return (
                    if s.is_empty() {
                        known_sha.map(str::to_string)
                    } else {
                        Some(s.to_string())
                    },
                    if b.is_empty() {
                        None
                    } else {
                        Some(b.to_string())
                    },
                );
            }
        }
    }

    (known_sha.map(str::to_string), None)
}

pub async fn get_case_detail(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<CaseDetailQuery>,
) -> AppResult<Json<CaseDetailResponse>> {
    if params.id.is_none() && params.path.is_none() {
        return Err(AppError::BadRequest(
            "Either 'id' or 'path' query parameter is required".into(),
        ));
    }

    let norm_id = match params.id.as_deref() {
        Some(id) => Some(validate_case_id(id)?),
        None => None,
    };
    let norm_path = match params.path.as_deref() {
        Some(p) => {
            let (np, _) = validate_case_path(p, &state.caselaw_repo_dir, false)?;
            Some(np)
        }
        None => None,
    };

    // 1. Look up case metadata in PostgreSQL (with disk fallback when `path` is given)
    let mut case_summary_opt = lawide_db::get_case_row_by_id_or_path(
        &state.pool,
        norm_id.as_deref(),
        norm_path.as_deref(),
    )
    .await?;

    if case_summary_opt.is_none() {
        if let Some(ref rel_path) = norm_path {
            let repo_dir = state.caselaw_repo_dir.clone();
            let rp = rel_path.clone();
            case_summary_opt = tokio::task::spawn_blocking(move || -> Option<CaseSummary> {
                let canon_base = std::fs::canonicalize(&repo_dir).ok()?;
                let disk_file = std::fs::canonicalize(canon_base.join(&rp)).ok()?;
                if !disk_file.starts_with(&canon_base) || !disk_file.is_file() {
                    return None;
                }
                let meta = parse_case_rel_path(&rp);
                let raw = sanitize_case_text(&std::fs::read_to_string(&disk_file).ok()?);
                let (decision_type, case_name, summary) =
                    extract_decision_type_and_summary(&raw, &meta.case_name, &meta.case_no, 220);
                Some(CaseSummary {
                    case_id: meta.case_id,
                    path: rp,
                    court: meta.court,
                    court_group: meta.court_group,
                    court_group_label: meta.court_group_label,
                    year: meta.year,
                    month: meta.month,
                    decision_date: meta.decision_date,
                    case_no: meta.case_no,
                    case_name,
                    case_type: meta.case_type,
                    decision_type,
                    summary,
                    cited_laws: Vec::new(),
                    cited_law_titles: Vec::new(),
                    cited_count: 0,
                    commit_sha: None,
                })
            })
            .await
            .ok()
            .flatten();
        }
    }

    let case_summary =
        case_summary_opt.ok_or_else(|| AppError::NotFound("Case not found".into()))?;

    let caselaw_head = state.caselaw_head.clone().unwrap_or_default();
    let law_head = state.git.repo_head().unwrap_or_default();

    if let Some(cached) =
        state.get_cached_case_detail(&caselaw_head, &law_head, &case_summary.path)
    {
        return Ok(Json(cached));
    }

    // 2. Read raw judgment file, extract live inline RefSpans, git trailer Source-file URL,
    //    and batched post-judgment `amended_since` Time-Travel Sync metadata!
    let state_bg = Arc::clone(&state);
    let summary_for_bg = case_summary.clone();
    let (
        raw_text,
        source_url,
        commit_message,
        sections,
        lines,
        cited_statutes,
        enriched_summary,
        cited_pairs,
        cited_laws_ordered,
    ) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let canon_base = std::fs::canonicalize(&state_bg.caselaw_repo_dir)
            .map_err(|_| AppError::NotFound("Case repository unavailable".into()))?;
        let disk_file = std::fs::canonicalize(canon_base.join(&summary_for_bg.path))
            .map_err(|_| AppError::NotFound("Case file not found".into()))?;
        if !disk_file.starts_with(&canon_base) || !disk_file.is_file() {
            return Err(AppError::NotFound("Case file not found".into()));
        }

        let raw_bytes = std::fs::read_to_string(&disk_file)
            .map_err(|_| AppError::NotFound("Case file not found".into()))?;
        let raw_text = sanitize_case_text(&raw_bytes);

        let (commit_sha, commit_message) = fetch_caselaw_git_commit_info(
            &state_bg.caselaw_repo_dir,
            &summary_for_bg.path,
            summary_for_bg.commit_sha.as_deref(),
        );

        let mut source_url = build_source_url(&summary_for_bg.case_id);
        if let Some(ref msg) = commit_message {
            if let Some(caps) = source_file_trailer_re().captures(msg) {
                if let Some(m) = caps.get(1) {
                    // Commit trailers are repository data: only accept http(s) link targets.
                    if let Some(url) = safe_http_url(m.as_str()) {
                        source_url = Some(url);
                    }
                }
            }
        }

        let (sections, lines, mut cited_statutes) =
            state_bg.citation_resolver.parse_case_detail(&raw_text);

        // Feature 1 (Time-Travel Sync): fast batched amendment check as of decision_date
        if let Some(ref decision_date) = summary_for_bg.decision_date {
            if !decision_date.is_empty()
                && !cited_statutes.is_empty()
                && state_bg.git.is_repo_ready()
            {
                let mut check_items: Vec<(String, String, Vec<String>)> = Vec::new();
                let mut seen_pairs: HashSet<(String, String)> = HashSet::new();
                for cs in &cited_statutes {
                    if cs.resolved {
                        if let (Some(tl), Some(tf)) = (&cs.target_law, &cs.target_file) {
                            let pair = (tl.clone(), tf.clone());
                            if seen_pairs.insert(pair) {
                                let hist = state_bg.catalog.get_historical_paths(tl);
                                check_items.push((tl.clone(), tf.clone(), hist));
                                if check_items.len() >= 40 {
                                    break;
                                }
                            }
                        }
                    }
                }

                if !check_items.is_empty() {
                    let status_map = state_bg
                        .git
                        .get_articles_amendment_status_batch(&check_items, decision_date);
                    for cs in &mut cited_statutes {
                        if cs.resolved {
                            if let (Some(tl), Some(tf)) = (&cs.target_law, &cs.target_file) {
                                if let Some(st) = status_map.get(&(tl.clone(), tf.clone())) {
                                    cs.amended_since = st.amended_since;
                                    cs.amendment_count_since = st.amendment_count_since;
                                    cs.latest_in_force_date = st.latest_in_force_date.clone();
                                    cs.predates_history = st.predates_history;
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut cited_laws_ordered: Vec<String> = Vec::new();
        let mut cited_titles_ordered: Vec<String> = Vec::new();
        let mut seen_lp: HashSet<String> = HashSet::new();
        let mut cited_pairs: Vec<(String, String)> = Vec::new();

        for cs in &cited_statutes {
            if let Some(ref tl) = cs.target_law {
                if seen_lp.insert(tl.clone()) {
                    cited_laws_ordered.push(tl.clone());
                    cited_titles_ordered.push(
                        cs.target_law_title
                            .clone()
                            .unwrap_or_else(|| tl.clone()),
                    );
                }
                if let Some(ref tf) = cs.target_file {
                    cited_pairs.push((tl.clone(), tf.clone()));
                }
            }
        }

        let mut enriched_summary = summary_for_bg;
        if let Some(sha) = commit_sha {
            enriched_summary.commit_sha = Some(sha);
        }
        if !cited_laws_ordered.is_empty() {
            enriched_summary.cited_laws = cited_laws_ordered.iter().take(12).cloned().collect();
            enriched_summary.cited_law_titles =
                cited_titles_ordered.iter().take(12).cloned().collect();
        }
        if !cited_statutes.is_empty() {
            enriched_summary.cited_count = cited_statutes.len() as i32;
        }

        Ok((
            raw_text,
            source_url,
            commit_message,
            sections,
            lines,
            cited_statutes,
            enriched_summary,
            cited_pairs,
            cited_laws_ordered,
        ))
    })
    .await
    .map_err(|e| AppError::Internal(format!("Case detail worker failed: {e}")))??;

    // 3. Related cases from PostgreSQL
    let related_cases = lawide_db::get_related_cases(
        &state.pool,
        &enriched_summary.case_id,
        &cited_pairs,
        &cited_laws_ordered,
        10,
    )
    .await
    .unwrap_or_default();

    let detail = CaseDetailResponse {
        case: enriched_summary,
        raw_text,
        source_url,
        commit_message,
        sections,
        lines,
        cited_statutes,
        related_cases,
    };

    state.set_cached_case_detail(&caselaw_head, &law_head, &case_summary.path, detail.clone());
    Ok(Json(detail))
}

// ---------------------------------------------------------------------------
// 4. GET /api/article/cases
// ---------------------------------------------------------------------------

pub async fn get_article_cases(
    State(state): State<Arc<AppState>>,
    AppQuery(params): AppQuery<ArticleCasesQuery>,
) -> AppResult<Json<ArticleCasesResponse>> {
    let (law_path, law_dir) = state.resolve_law(&params.law, false)?;
    let (file_name, _) = validate_article_file(&law_dir, &params.file, false)?;
    let limit = parse_opt_i64_with_default(params.limit, 30, 1, 100, "limit")?;

    let resp = lawide_db::get_article_cases(&state.pool, &law_path, &file_name, None, limit).await?;
    Ok(Json(resp))
}
