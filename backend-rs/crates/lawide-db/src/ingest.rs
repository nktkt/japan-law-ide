//! Dual-Mode High-Speed PostgreSQL Bulk `COPY` Ingester.
//!
//! - **Mode 1 (`ingest_from_sqlite_cache`)**: Streams verified rows from `backend/cache/*.db`
//!   + `data/japan-law/data/{laws.json,paths.json}` directly into PostgreSQL via `COPY ... FROM STDIN`.
//! - **Mode 2 (`ingest_from_repos`)**: Pure-Rust, zero-Python parallel ingestion directly from
//!   `data/japan-law/` and `data/japan-law-caselaw/` via `rayon` + PostgreSQL `COPY`.
//!
//! Both modes strip `\x00` NUL bytes before `COPY`, preserve durable `workspace_*` user data,
//! recreate indexes cleanly, and write watermarks + counts to `index_meta`.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use chrono::{DateTime, Utc};
use lawide_models::{AppError, AppResult};
use lawide_parser::{
    build_source_url, extract_cross_law_refs_for_law, extract_decision_type_and_summary,
    infer_case_type, parse_case_rel_path, sanitize_case_text, split_case_number_trailer,
    CaselawCitationResolver, CatalogEntry, CrossRefCatalogIndex, LawCatalogIndex,
};
use rayon::prelude::*;
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use sqlx::postgres::PgPoolCopyExt;
use sqlx::PgPool;
use tracing::info;

use crate::analytics::invalidate_analytics_cache;
use crate::caselaw::invalidate_caselaw_stats_cache;
use crate::diagnostics::{
    assign_severity, build_flag_message, category_label_for, classify_review, clean_snippet,
    format_article_label_from_file, invalidate_diagnostics_cache,
    load_merged_vulnerability_csv_rows, normalize_category_code,
};
use crate::pool::{get_meta_map, set_meta};
use crate::text_utils::{
    article_key_to_kanji, extract_quick_article_header, filename_to_article_key,
    kind_label, push_copy_opt_i32, push_copy_opt_text, push_copy_text, strip_nul,
};

const COPY_FLUSH_BYTES: usize = 4 * 1024 * 1024; // 4 MiB chunks
const NON_ARTICLE_NAMES: &[&str] = &["readme.md", "toc.md", "title.md", "index.md", "acts.md"];

/// Summary report returned after an ingestion run.
#[derive(Debug, Clone, Default)]
pub struct IngestReport {
    pub mode: String,
    pub skipped: bool,
    pub laws_count: i64,
    pub articles_count: i64,
    pub cases_count: i64,
    pub case_citations_count: i64,
    pub statute_refs_count: i64,
    pub diagnostics_count: i64,
    pub diagnostics_reviewed_count: i64,
    pub diagnostics_drafting_error_count: i64,
    pub global_cache_count: i64,
    pub workspace_projects_imported: i64,
    pub workspace_annotations_imported: i64,
    pub repo_head: String,
    pub caselaw_head: String,
    pub elapsed_ms: u128,
}

/// Format a Rust `&[String]` as a PostgreSQL `TEXT[]` literal (before COPY TSV escaping).
pub fn format_pg_text_array(items: &[String]) -> String {
    if items.is_empty() {
        return "{}".to_string();
    }
    let mut out = String::from("{");
    for (idx, raw) in items.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('"');
        for ch in raw.chars() {
            match ch {
                '\0' => {}
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                _ => out.push(ch),
            }
        }
        out.push('"');
    }
    out.push('}');
    out
}

/// Read git HEAD SHA for a ref (`main`, `mishiko`, `HEAD`).
pub fn git_rev_parse(repo_dir: &Path, rev: &str) -> String {
    if !repo_dir.join(".git").exists() {
        return String::new();
    }
    let Ok(out) = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(["rev-parse", rev])
        .output()
    else {
        return String::new();
    };
    if out.status.success() {
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    } else {
        String::new()
    }
}

/// Fast catalog metadata entry parsed directly from `data/japan-law/data/{paths.json,laws.json}`.
#[derive(Debug, Clone)]
struct CatalogLawEntry {
    law_path: String,
    kind: String,
    kind_label: String,
    year: i32,
    number: String,
    law_num: String,
    title: String,
    law_id: String,
    has_mishiko: bool,
    mishiko_article_count: i32,
    revision_count: i32,
    latest_in_force: Option<String>,
}

struct LoadedCatalog {
    laws: Vec<CatalogLawEntry>,
    laws_by_path: HashMap<String, usize>,
    old_to_new_paths: HashMap<String, String>,
    known_all_paths: HashSet<String>,
    mishiko_files: HashSet<(String, String)>,
}

fn kind_from_path(law_path: &str) -> String {
    let first = law_path.split('/').next().unwrap_or("other");
    match first {
        "constitution"
        | "act"
        | "cabinet-order"
        | "imperial-ordinance"
        | "dajokan-proclamation"
        | "dajokan-notice"
        | "ministerial-ordinance"
        | "rule"
        | "regulation"
        | "pm-decision" => first.to_string(),
        _ => "other".to_string(),
    }
}

fn parse_safe_i32(val: Option<&Value>) -> Option<i32> {
    let v = val?;
    if let Some(n) = v.as_i64() {
        return Some(n as i32);
    }
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if let Ok(n) = trimmed.parse::<i32>() {
            return Some(n);
        }
        let digits: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            return digits.parse::<i32>().ok();
        }
    }
    None
}

fn year_and_number_from_path(law_path: &str, kind: &str) -> (i32, String) {
    let parts: Vec<&str> = law_path.split('/').collect();
    if kind == "constitution" {
        let year = parts
            .get(1)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        return (year, String::new());
    }
    if parts.len() >= 3 {
        let year = parts[parts.len() - 2].parse::<i32>().unwrap_or(0);
        let num = parts[parts.len() - 1].to_string();
        return (year, num);
    }
    if parts.len() == 2 {
        let year = parts[1].parse::<i32>().unwrap_or(0);
        return (year, String::new());
    }
    (0, String::new())
}

fn resolve_repo_rel_path(
    rel_path: &str,
    laws_by_path: &HashMap<String, usize>,
    known_all_paths: &HashSet<String>,
) -> Option<(String, String)> {
    let norm = rel_path.trim_matches('/');
    if norm.is_empty() || !norm.contains('/') {
        return None;
    }
    let parts: Vec<&str> = norm.split('/').collect();
    let max_depth = (parts.len() - 1).min(6);
    for depth in (1..=max_depth).rev() {
        let cand = parts[..depth].join("/");
        if laws_by_path.contains_key(&cand) || known_all_paths.contains(&cand) {
            return Some((cand, parts[depth..].join("/")));
        }
    }
    None
}

fn collect_mishiko_changed_files(
    repo_dir: &Path,
    laws_by_path: &HashMap<String, usize>,
    known_all_paths: &HashSet<String>,
    old_to_new: &HashMap<String, String>,
) -> HashSet<(String, String)> {
    let mut out = HashSet::new();
    if !repo_dir.join(".git").exists() {
        return out;
    }
    let mishiko_ref = if !git_rev_parse(repo_dir, "mishiko").is_empty() {
        "mishiko"
    } else if !git_rev_parse(repo_dir, "origin/mishiko").is_empty() {
        "origin/mishiko"
    } else {
        return out;
    };
    let main_ref = if !git_rev_parse(repo_dir, "main").is_empty() {
        "main"
    } else {
        "HEAD"
    };

    let Ok(res) = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args([
            "-c",
            "core.quotePath=false",
            "diff",
            "--name-status",
            &format!("{main_ref}..{mishiko_ref}"),
        ])
        .output()
    else {
        return out;
    };
    if !res.status.success() {
        return out;
    }

    for line in String::from_utf8_lossy(&res.stdout).lines() {
        let mut cols = line.split('\t');
        let Some(status) = cols.next() else {
            continue;
        };
        let Some(path_col) = cols.next() else {
            continue;
        };
        let raw_rel = if status.starts_with('R') {
            cols.next().unwrap_or(path_col)
        } else {
            path_col
        };
        let norm_rel = raw_rel.trim().trim_matches('/');
        if !norm_rel.ends_with(".md") {
            continue;
        }
        let fname_lower = norm_rel
            .rsplit('/')
            .next()
            .unwrap_or(norm_rel)
            .to_ascii_lowercase();
        if NON_ARTICLE_NAMES.contains(&fname_lower.as_str()) {
            continue;
        }
        if let Some((mut lp, rf)) =
            resolve_repo_rel_path(norm_rel, laws_by_path, known_all_paths)
        {
            if let Some(mapped) = old_to_new.get(&lp) {
                lp = mapped.clone();
            }
            out.insert((lp, rf));
        }
    }
    out
}

fn load_catalog_from_repo(repo_dir: &Path) -> AppResult<LoadedCatalog> {
    let mut old_to_new: HashMap<String, String> = HashMap::new();
    let mut known_all: HashSet<String> = HashSet::new();

    let paths_file = repo_dir.join("data/paths.json");
    if paths_file.is_file() {
        let text = std::fs::read_to_string(&paths_file)?;
        if let Ok(val) = serde_json::from_str::<Value>(&text) {
            if let Some(paths_map) = val.get("paths").and_then(Value::as_object) {
                let law_ids_map = val.get("law_ids").and_then(Value::as_object);
                for (old_k, new_v) in paths_map {
                    let old_s = old_k.trim_matches('/');
                    let new_s = new_v.as_str().unwrap_or("").trim_matches('/');
                    if old_s.is_empty() || new_s.is_empty() {
                        continue;
                    }
                    old_to_new.insert(old_s.to_string(), new_s.to_string());
                    known_all.insert(new_s.to_string());
                    if let Some(lid_map) = law_ids_map {
                        if let Some(lid) = lid_map.get(old_s).and_then(Value::as_str) {
                            if !lid.is_empty() {
                                old_to_new
                                    .entry(lid.to_string())
                                    .or_insert_with(|| new_s.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    let mut laws: Vec<CatalogLawEntry> = Vec::new();
    let mut laws_by_path: HashMap<String, usize> = HashMap::new();

    let laws_file = repo_dir.join("data/laws.json");
    if laws_file.is_file() {
        let text = std::fs::read_to_string(&laws_file)?;
        if let Ok(Value::Array(entries)) = serde_json::from_str::<Value>(&text) {
            for entry in entries {
                let Some(obj) = entry.as_object() else {
                    continue;
                };
                let slug = obj
                    .get("slug")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim_matches('/');
                let law_id = obj
                    .get("law_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();

                let Some(law_path) = old_to_new
                    .get(slug)
                    .or_else(|| old_to_new.get(&law_id))
                    .cloned()
                else {
                    continue;
                };

                if !repo_dir.join(&law_path).is_dir() {
                    continue;
                }
                if laws_by_path.contains_key(&law_path) {
                    continue;
                }

                let kind = kind_from_path(&law_path);
                let kl = kind_label(&kind).to_string();
                let (year, number) = year_and_number_from_path(&law_path, &kind);
                let title = obj
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&law_path)
                    .to_string();
                let law_num = obj
                    .get("num")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("")
                    .to_string();
                let revision_count = parse_safe_i32(obj.get("versions")).unwrap_or(0);
                let latest_in_force = obj
                    .get("last_in_force")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);

                let idx = laws.len();
                laws_by_path.insert(law_path.clone(), idx);
                laws.push(CatalogLawEntry {
                    law_path,
                    kind,
                    kind_label: kl,
                    year,
                    number,
                    law_num,
                    title,
                    law_id,
                    has_mishiko: false,
                    mishiko_article_count: 0,
                    revision_count,
                    latest_in_force,
                });
            }
        }
    }

    let mishiko_files =
        collect_mishiko_changed_files(repo_dir, &laws_by_path, &known_all, &old_to_new);

    let mut mishiko_counts_by_law: HashMap<String, i32> = HashMap::new();
    for (lp, _) in &mishiko_files {
        *mishiko_counts_by_law.entry(lp.clone()).or_insert(0) += 1;
    }
    for (lp, cnt) in mishiko_counts_by_law {
        if let Some(&idx) = laws_by_path.get(&lp) {
            laws[idx].has_mishiko = cnt > 0;
            laws[idx].mishiko_article_count = cnt;
        }
    }

    Ok(LoadedCatalog {
        laws,
        laws_by_path,
        old_to_new_paths: old_to_new,
        known_all_paths: known_all,
        mishiko_files,
    })
}

fn section_type_for_file(rel_file: &str) -> &'static str {
    if rel_file.starts_with("suppl/") {
        "suppl"
    } else if rel_file.starts_with("appdx/") || rel_file.starts_with("main-appdx/") {
        "appdx"
    } else {
        let fname = rel_file.rsplit('/').next().unwrap_or(rel_file);
        if fname.starts_with("art-") || rel_file == "main.md" {
            "main"
        } else {
            "other"
        }
    }
}

fn article_key_for_file(rel_file: &str) -> String {
    if let Some((key, is_suppl)) = filename_to_article_key(rel_file) {
        if is_suppl {
            format!("suppl-{key}")
        } else {
            key
        }
    } else {
        rel_file.strip_suffix(".md").unwrap_or(rel_file).to_string()
    }
}

fn build_courts_source_url(case_id: &str) -> Option<String> {
    if !case_id.is_empty() && case_id.chars().all(|c| c.is_ascii_digit()) {
        Some(format!(
            "https://www.courts.go.jp/assets/hanrei/hanrei-pdf-{case_id}.pdf"
        ))
    } else {
        None
    }
}

/// Drop heavy secondary & PGroonga indexes before bulk COPY for 3x-5x faster loading.
async fn drop_bulk_indexes(pool: &PgPool) -> AppResult<()> {
    let stmts = [
        "DROP INDEX IF EXISTS idx_laws_kind",
        "DROP INDEX IF EXISTS idx_laws_has_mishiko",
        "DROP INDEX IF EXISTS idx_laws_pgroonga",
        "DROP INDEX IF EXISTS idx_articles_law_path",
        "DROP INDEX IF EXISTS idx_articles_pgroonga",
        "DROP INDEX IF EXISTS idx_cases_court_group_date",
        "DROP INDEX IF EXISTS idx_cases_court_date",
        "DROP INDEX IF EXISTS idx_cases_case_type",
        "DROP INDEX IF EXISTS idx_cases_year",
        "DROP INDEX IF EXISTS idx_cases_decision_date",
        "DROP INDEX IF EXISTS idx_cases_cited_laws_gin",
        "DROP INDEX IF EXISTS idx_cases_pgroonga",
        "DROP INDEX IF EXISTS idx_case_citations_law_file",
        "DROP INDEX IF EXISTS idx_case_citations_law",
        "DROP INDEX IF EXISTS idx_case_citations_case_id",
        "DROP INDEX IF EXISTS idx_statute_refs_target_article",
        "DROP INDEX IF EXISTS idx_statute_refs_target_law",
        "DROP INDEX IF EXISTS idx_statute_refs_source_article",
        "DROP INDEX IF EXISTS idx_diagnostics_law_file",
        "DROP INDEX IF EXISTS idx_diagnostics_category",
        "DROP INDEX IF EXISTS idx_diagnostics_reviewed",
        "DROP INDEX IF EXISTS idx_diagnostics_severity",
        "DROP INDEX IF EXISTS idx_diagnostics_drafting",
        "DROP INDEX IF EXISTS idx_diagnostics_pgroonga",
    ];
    for sql in stmts {
        sqlx::query(sql)
            .execute(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Drop index failed ({sql}): {e}")))?;
    }
    Ok(())
}

/// Recreate all secondary, GIN, and PGroonga indexes matching `db/migrations/001_init.sql` in parallel batches.
async fn rebuild_bulk_indexes(pool: &PgPool) -> AppResult<()> {
    let run_stmt = |sql: &'static str| async move {
        sqlx::query(sql)
            .execute(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Create index failed ({sql}): {e}")))?;
        Ok::<(), AppError>(())
    };

    // Build independent table indexes concurrently across pool connections!
    let laws_fut = async {
        run_stmt("CREATE INDEX IF NOT EXISTS idx_laws_kind ON laws (kind)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_laws_has_mishiko ON laws (has_mishiko) WHERE has_mishiko = TRUE").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_laws_pgroonga ON laws USING pgroonga (title, law_num)").await?;
        Ok::<(), AppError>(())
    };

    let articles_fut = async {
        run_stmt("CREATE INDEX IF NOT EXISTS idx_articles_law_path ON articles (law_path)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_articles_pgroonga ON articles USING pgroonga (caption, article_num, body_text)").await?;
        Ok::<(), AppError>(())
    };

    let cases_fut = async {
        run_stmt("CREATE INDEX IF NOT EXISTS idx_cases_court_group_date ON cases (court_group, decision_date DESC)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_cases_court_date ON cases (court, decision_date DESC)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_cases_case_type ON cases (case_type)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_cases_year ON cases (year)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_cases_decision_date ON cases (decision_date DESC)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_cases_cited_laws_gin ON cases USING GIN (cited_laws)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_cases_pgroonga ON cases USING pgroonga (case_name, case_no, court, summary, body_text)").await?;
        Ok::<(), AppError>(())
    };

    let citations_fut = async {
        run_stmt("CREATE INDEX IF NOT EXISTS idx_case_citations_law_file ON case_citations (law_path, file)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_case_citations_law ON case_citations (law_path)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_case_citations_case_id ON case_citations (case_id)").await?;
        Ok::<(), AppError>(())
    };

    let refs_fut = async {
        run_stmt("CREATE INDEX IF NOT EXISTS idx_statute_refs_target_article ON statute_refs (target_law, target_file)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_statute_refs_target_law ON statute_refs (target_law)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_statute_refs_source_article ON statute_refs (source_law, source_file)").await?;
        Ok::<(), AppError>(())
    };

    let diag_fut = async {
        run_stmt("CREATE INDEX IF NOT EXISTS idx_diagnostics_law_file ON diagnostics (law_path, file)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_diagnostics_category ON diagnostics (category)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_diagnostics_reviewed ON diagnostics (reviewed)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_diagnostics_severity ON diagnostics (severity)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_diagnostics_drafting ON diagnostics (is_drafting_error)").await?;
        run_stmt("CREATE INDEX IF NOT EXISTS idx_diagnostics_pgroonga ON diagnostics USING pgroonga (law_title, message, snippet)").await?;
        Ok::<(), AppError>(())
    };

    tokio::try_join!(
        laws_fut,
        articles_fut,
        cases_fut,
        citations_fut,
        refs_fut,
        diag_fut
    )?;

    sqlx::query("ANALYZE laws, articles, cases, case_citations, statute_refs, diagnostics")
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("ANALYZE failed: {e}")))?;

    Ok(())
}

async fn copy_laws(pool: &PgPool, laws: &[CatalogLawEntry]) -> AppResult<i64> {
    let mut copy = pool
        .copy_in_raw(
            "COPY laws (law_path, kind, kind_label, year, number, law_num, title, law_id, has_mishiko, mishiko_article_count, revision_count, latest_in_force) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY laws start failed: {e}")))?;

    let mut buf = Vec::with_capacity(1024 * 1024);
    for l in laws {
        push_copy_text(&mut buf, &l.law_path);
        buf.push(b'\t');
        push_copy_text(&mut buf, &l.kind);
        buf.push(b'\t');
        push_copy_text(&mut buf, &l.kind_label);
        buf.push(b'\t');
        let _ = write!(&mut buf, "{}\t", l.year);
        push_copy_text(&mut buf, &l.number);
        buf.push(b'\t');
        push_copy_text(&mut buf, &l.law_num);
        buf.push(b'\t');
        push_copy_text(&mut buf, &l.title);
        buf.push(b'\t');
        push_copy_text(&mut buf, &l.law_id);
        buf.push(b'\t');
        let _ = write!(
            &mut buf,
            "{}\t{}\t{}\t",
            if l.has_mishiko { "t" } else { "f" },
            l.mishiko_article_count,
            l.revision_count
        );
        push_copy_opt_text(&mut buf, l.latest_in_force.as_deref());
        buf.push(b'\n');

        if buf.len() >= COPY_FLUSH_BYTES {
            copy.send(buf.as_slice())
                .await
                .map_err(|e| AppError::Internal(format!("COPY laws chunk failed: {e}")))?;
            buf.clear();
        }
    }
    if !buf.is_empty() {
        copy.send(buf.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY laws final chunk failed: {e}")))?;
    }
    let copied = copy
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY laws finish failed: {e}")))?;
    Ok(copied as i64)
}

fn open_sqlite_readonly(path: &Path) -> AppResult<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| AppError::Internal(format!("Failed to open SQLite {:?}: {e}", path)))
}

async fn write_index_meta_report(pool: &PgPool, report: &IngestReport) -> AppResult<()> {
    let entries = [
        ("schema_version", "1".to_string()),
        ("ingest_mode", report.mode.clone()),
        ("repo_head", report.repo_head.clone()),
        ("caselaw_head", report.caselaw_head.clone()),
        ("laws_count", report.laws_count.to_string()),
        ("articles_count", report.articles_count.to_string()),
        ("cases_count", report.cases_count.to_string()),
        (
            "case_citations_count",
            report.case_citations_count.to_string(),
        ),
        ("statute_refs_count", report.statute_refs_count.to_string()),
        ("diagnostics_count", report.diagnostics_count.to_string()),
        (
            "diagnostics_reviewed_count",
            report.diagnostics_reviewed_count.to_string(),
        ),
        (
            "diagnostics_drafting_error_count",
            report.diagnostics_drafting_error_count.to_string(),
        ),
        ("ingested_at", Utc::now().to_rfc3339()),
    ];
    for (k, v) in entries {
        set_meta(pool, k, &v).await?;
    }
    invalidate_caselaw_stats_cache();
    invalidate_diagnostics_cache();
    invalidate_analytics_cache();
    Ok(())
}

/// Check if PostgreSQL already has up-to-date data matching current `repo_head` & `caselaw_head`.
pub async fn check_already_synced(
    pool: &PgPool,
    law_repo_dir: &Path,
    caselaw_repo_dir: &Path,
) -> AppResult<Option<IngestReport>> {
    let meta = get_meta_map(pool).await?;
    let cur_law_head = git_rev_parse(law_repo_dir, "main");
    let cur_case_head = git_rev_parse(caselaw_repo_dir, "HEAD");

    let stored_law = meta.get("repo_head").map(String::as_str).unwrap_or("");
    let stored_case = meta.get("caselaw_head").map(String::as_str).unwrap_or("");
    let laws_count: i64 = meta
        .get("laws_count")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let articles_count: i64 = meta
        .get("articles_count")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let cases_count: i64 = meta
        .get("cases_count")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    let law_match = !cur_law_head.is_empty()
        && !stored_law.is_empty()
        && (stored_law == cur_law_head
            || cur_law_head.starts_with(stored_law)
            || stored_law.starts_with(&cur_law_head));
    let case_match = cur_case_head.is_empty()
        || (!stored_case.is_empty()
            && (stored_case == cur_case_head
                || cur_case_head.starts_with(stored_case)
                || stored_case.starts_with(&cur_case_head)));

    if law_match && case_match && laws_count > 0 && articles_count > 0 {
        return Ok(Some(IngestReport {
            mode: meta
                .get("ingest_mode")
                .cloned()
                .unwrap_or_else(|| "cached".to_string()),
            skipped: true,
            laws_count,
            articles_count,
            cases_count,
            case_citations_count: meta
                .get("case_citations_count")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            statute_refs_count: meta
                .get("statute_refs_count")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            diagnostics_count: meta
                .get("diagnostics_count")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            diagnostics_reviewed_count: meta
                .get("diagnostics_reviewed_count")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            diagnostics_drafting_error_count: meta
                .get("diagnostics_drafting_error_count")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            global_cache_count: 0,
            workspace_projects_imported: 0,
            workspace_annotations_imported: 0,
            repo_head: cur_law_head,
            caselaw_head: cur_case_head,
            elapsed_ms: 0,
        }));
    }

    Ok(None)
}

// ===========================================================================
// MODE 1: High-Speed Bulk Migration from Verified SQLite Caches (`COPY`)
// ===========================================================================

/// Stream all ~1,000,000 rows from `backend/cache/*.db` + `data/japan-law`
/// catalog into PostgreSQL using `COPY ... FROM STDIN` in under 60 seconds.
pub async fn ingest_from_sqlite_cache(
    pool: &PgPool,
    cache_dir: &Path,
    law_repo_dir: &Path,
    caselaw_repo_dir: &Path,
    force: bool,
) -> AppResult<IngestReport> {
    let started = Instant::now();

    if !force {
        if let Some(mut skipped) =
            check_already_synced(pool, law_repo_dir, caselaw_repo_dir).await?
        {
            skipped.elapsed_ms = started.elapsed().as_millis();
            return Ok(skipped);
        }
    }

    let repo_head = git_rev_parse(law_repo_dir, "main");
    let caselaw_head = git_rev_parse(caselaw_repo_dir, "HEAD");

    info!("Loading law catalog from {:?}...", law_repo_dir);
    let catalog = load_catalog_from_repo(law_repo_dir)?;
    info!(
        "Catalog loaded: {} laws, {} mishiko files",
        catalog.laws.len(),
        catalog.mishiko_files.len()
    );

    info!("Dropping secondary/PGroonga indexes and truncating corpus tables...");
    drop_bulk_indexes(pool).await?;
    sqlx::query(
        "TRUNCATE TABLE laws, articles, cases, case_citations, statute_refs, diagnostics RESTART IDENTITY",
    )
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("TRUNCATE failed: {e}")))?;

    // 1. COPY laws
    let laws_count = copy_laws(pool, &catalog.laws).await?;
    info!("Copied {laws_count} laws");

    // 2. COPY articles from index.db
    let index_db = cache_dir.join("index.db");
    let articles_count = if index_db.is_file() {
        copy_articles_from_sqlite(pool, &index_db, &catalog.mishiko_files).await?
    } else {
        0
    };
    info!("Copied {articles_count} articles");

    // 3. COPY cases + case_citations from caselaw_index.db
    let caselaw_db = cache_dir.join("caselaw_index.db");
    let (cases_count, case_citations_count) = if caselaw_db.is_file() {
        copy_caselaw_from_sqlite(pool, &caselaw_db).await?
    } else {
        (0, 0)
    };
    info!("Copied {cases_count} cases and {case_citations_count} case_citations");

    // 4. COPY statute_refs from crossref_index.db
    let crossref_db = cache_dir.join("crossref_index.db");
    let statute_refs_count = if crossref_db.is_file() {
        copy_statute_refs_from_sqlite(pool, &crossref_db).await?
    } else {
        0
    };
    info!("Copied {statute_refs_count} statute_refs");

    // 5. COPY diagnostics from diagnostics_index.db
    let diag_db = cache_dir.join("diagnostics_index.db");
    let (diagnostics_count, diagnostics_reviewed_count, diagnostics_drafting_error_count) =
        if diag_db.is_file() {
            copy_diagnostics_from_sqlite(pool, &diag_db).await?
        } else {
            (0, 0, 0)
        };
    info!(
        "Copied {diagnostics_count} diagnostics ({diagnostics_reviewed_count} reviewed, {diagnostics_drafting_error_count} drafting errors)"
    );

    // 6. Import pre-warmed global_law_cache.db (upsert, non-destructive)
    let gcache_db = cache_dir.join("global_law_cache.db");
    let global_cache_count = if gcache_db.is_file() {
        import_global_cache_from_sqlite(pool, &gcache_db).await?
    } else {
        0
    };
    info!("Imported {global_cache_count} global_law_cache entries");

    // 7. Merge workspace.db (non-destructive ON CONFLICT DO NOTHING)
    let ws_db = cache_dir.join("workspace.db");
    let (workspace_projects_imported, workspace_annotations_imported) = if ws_db.is_file() {
        import_workspace_from_sqlite(pool, &ws_db).await?
    } else {
        (0, 0)
    };
    info!(
        "Merged workspace: +{workspace_projects_imported} projects, +{workspace_annotations_imported} annotations"
    );

    // 8. Rebuild all B-tree, GIN, and PGroonga indexes in parallel + ANALYZE
    info!("Rebuilding B-tree, GIN, and PGroonga indexes...");
    rebuild_bulk_indexes(pool).await?;

    let mut report = IngestReport {
        mode: "sqlite".to_string(),
        skipped: false,
        laws_count,
        articles_count,
        cases_count,
        case_citations_count,
        statute_refs_count,
        diagnostics_count,
        diagnostics_reviewed_count,
        diagnostics_drafting_error_count,
        global_cache_count,
        workspace_projects_imported,
        workspace_annotations_imported,
        repo_head,
        caselaw_head,
        elapsed_ms: 0,
    };

    write_index_meta_report(pool, &report).await?;
    report.elapsed_ms = started.elapsed().as_millis();
    info!("SQLite -> PostgreSQL migration finished in {}ms", report.elapsed_ms);
    Ok(report)
}

async fn copy_articles_from_sqlite(
    pool: &PgPool,
    db_path: &Path,
    mishiko_files: &HashSet<(String, String)>,
) -> AppResult<i64> {
    let db_path = db_path.to_path_buf();
    let mishiko = mishiko_files.clone();

    let (tx, mut rx) = tokio::sync::mpsc::channel::<Result<Vec<u8>, AppError>>(8);

    let reader_handle = tokio::task::spawn_blocking(move || {
        let res = (|| -> AppResult<()> {
            let conn = open_sqlite_readonly(&db_path)?;
            let mut stmt = conn
                .prepare("SELECT law_path, file, article_num, caption, body FROM articles")
                .map_err(|e| AppError::Internal(format!("SQLite articles prepare failed: {e}")))?;

            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Internal(format!("SQLite articles query failed: {e}")))?;

            let mut seen: HashSet<(String, String)> = HashSet::with_capacity(450_000);
            let mut buf = Vec::with_capacity(COPY_FLUSH_BYTES + 65536);

            while let Some(row) = rows
                .next()
                .map_err(|e| AppError::Internal(format!("SQLite articles row error: {e}")))?
            {
                let law_path: String = row.get(0).unwrap_or_default();
                let file: String = row.get(1).unwrap_or_default();
                if !seen.insert((law_path.clone(), file.clone())) {
                    continue;
                }
                let article_num: String = row.get(2).unwrap_or_default();
                let caption: String = row.get(3).unwrap_or_default();
                let body: String = row.get(4).unwrap_or_default();

                let section_type = section_type_for_file(&file);
                let article_key = article_key_for_file(&file);
                let has_mishiko = mishiko.contains(&(law_path.clone(), file.clone()));

                push_copy_text(&mut buf, &law_path);
                buf.push(b'\t');
                push_copy_text(&mut buf, &file);
                buf.push(b'\t');
                push_copy_text(&mut buf, section_type);
                buf.push(b'\t');
                push_copy_text(&mut buf, &article_num);
                buf.push(b'\t');
                push_copy_text(&mut buf, &article_key);
                buf.push(b'\t');
                push_copy_text(&mut buf, &caption);
                buf.push(b'\t');
                // chapter empty string (TOC computes chapter dynamically)
                buf.push(b'\t');
                push_copy_text(&mut buf, &body);
                buf.push(b'\t');
                buf.extend_from_slice(if has_mishiko { b"t\n" } else { b"f\n" });

                if buf.len() >= COPY_FLUSH_BYTES {
                    let chunk = std::mem::replace(
                        &mut buf,
                        Vec::with_capacity(COPY_FLUSH_BYTES + 65536),
                    );
                    if tx.blocking_send(Ok(chunk)).is_err() {
                        return Ok(());
                    }
                }
            }
            if !buf.is_empty() {
                let _ = tx.blocking_send(Ok(buf));
            }
            Ok(())
        })();

        if let Err(e) = res {
            let _ = tx.blocking_send(Err(e));
        }
    });

    let mut copy = pool
        .copy_in_raw(
            "COPY articles (law_path, file, section_type, article_num, article_key, caption, chapter, body_text, has_mishiko) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY articles start failed: {e}")))?;

    while let Some(chunk_res) = rx.recv().await {
        let chunk = chunk_res?;
        copy.send(chunk.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY articles send failed: {e}")))?;
    }

    let copied = copy
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY articles finish failed: {e}")))?;

    let _ = reader_handle.await;
    Ok(copied as i64)
}

async fn copy_caselaw_from_sqlite(pool: &PgPool, db_path: &Path) -> AppResult<(i64, i64)> {
    // Pass A: Stream cases (joining cases_fts for compacted body_text)
    let db_path_a = db_path.to_path_buf();
    let (tx_a, mut rx_a) = tokio::sync::mpsc::channel::<Result<Vec<u8>, AppError>>(8);

    let reader_a = tokio::task::spawn_blocking(move || {
        let res = (|| -> AppResult<()> {
            let conn = open_sqlite_readonly(&db_path_a)?;
            let mut stmt = conn
                .prepare(
                    r#"
                    SELECT
                        c.case_id, c.path, c.court, c.court_group, c.court_group_label,
                        c.year, c.month, c.decision_date, c.case_no, c.case_name,
                        c.case_type, c.decision_type, c.summary,
                        COALESCE(f.body, ''),
                        c.cited_laws_json, c.cited_law_titles_json,
                        c.cited_count, c.commit_sha
                    FROM cases c
                    LEFT JOIN cases_fts f ON f.rowid = c.id
                    "#,
                )
                .map_err(|e| AppError::Internal(format!("SQLite cases prepare failed: {e}")))?;

            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Internal(format!("SQLite cases query failed: {e}")))?;

            let mut buf = Vec::with_capacity(COPY_FLUSH_BYTES + 65536);

            while let Some(row) = rows
                .next()
                .map_err(|e| AppError::Internal(format!("SQLite cases row error: {e}")))?
            {
                let case_id: String = row.get(0).unwrap_or_default();
                let path: String = row.get(1).unwrap_or_default();
                let court: String = row.get(2).unwrap_or_default();
                let court_group: String = row.get(3).unwrap_or_default();
                let court_group_lbl: String = row.get(4).unwrap_or_default();
                let year: i32 = row.get::<_, Option<i32>>(5).unwrap_or(None).unwrap_or(0);
                let month: i32 = row.get::<_, Option<i32>>(6).unwrap_or(None).unwrap_or(0);
                let decision_date: String = row
                    .get::<_, Option<String>>(7)
                    .unwrap_or(None)
                    .unwrap_or_default();
                let case_no: String = row.get(8).unwrap_or_default();
                let case_name: String = row.get(9).unwrap_or_default();
                let case_type: String = row.get(10).unwrap_or_default();
                let decision_type: String = row.get(11).unwrap_or_default();
                let summary: String = row.get(12).unwrap_or_default();
                let body_text: String = row.get(13).unwrap_or_default();
                let cited_laws_json: String = row.get(14).unwrap_or_default();
                let cited_titles_json: String = row.get(15).unwrap_or_default();
                let cited_count: i32 = row.get(16).unwrap_or(0);
                let commit_sha: Option<String> = row.get(17).unwrap_or(None);

                let cited_laws: Vec<String> =
                    serde_json::from_str(&cited_laws_json).unwrap_or_default();
                let cited_titles: Vec<String> =
                    serde_json::from_str(&cited_titles_json).unwrap_or_default();
                let source_url = build_courts_source_url(&case_id);

                push_copy_text(&mut buf, &case_id);
                buf.push(b'\t');
                push_copy_text(&mut buf, &path);
                buf.push(b'\t');
                push_copy_text(&mut buf, &court);
                buf.push(b'\t');
                push_copy_text(&mut buf, &court_group);
                buf.push(b'\t');
                push_copy_text(&mut buf, &court_group_lbl);
                buf.push(b'\t');
                let _ = write!(&mut buf, "{year}\t{month}\t");
                push_copy_text(&mut buf, &decision_date);
                buf.push(b'\t');
                push_copy_text(&mut buf, &case_no);
                buf.push(b'\t');
                push_copy_text(&mut buf, &case_name);
                buf.push(b'\t');
                push_copy_text(&mut buf, &case_type);
                buf.push(b'\t');
                push_copy_text(&mut buf, &decision_type);
                buf.push(b'\t');
                push_copy_text(&mut buf, &summary);
                buf.push(b'\t');
                push_copy_text(&mut buf, &body_text);
                buf.push(b'\t');
                push_copy_opt_text(&mut buf, source_url.as_deref());
                buf.push(b'\t');
                push_copy_opt_text(&mut buf, commit_sha.as_deref());
                buf.push(b'\t');
                push_copy_text(&mut buf, &format_pg_text_array(&cited_laws));
                buf.push(b'\t');
                push_copy_text(&mut buf, &format_pg_text_array(&cited_titles));
                buf.push(b'\t');
                let _ = writeln!(&mut buf, "{cited_count}");

                if buf.len() >= COPY_FLUSH_BYTES {
                    let chunk = std::mem::replace(
                        &mut buf,
                        Vec::with_capacity(COPY_FLUSH_BYTES + 65536),
                    );
                    if tx_a.blocking_send(Ok(chunk)).is_err() {
                        return Ok(());
                    }
                }
            }
            if !buf.is_empty() {
                let _ = tx_a.blocking_send(Ok(buf));
            }
            Ok(())
        })();

        if let Err(e) = res {
            let _ = tx_a.blocking_send(Err(e));
        }
    });

    let mut copy_a = pool
        .copy_in_raw(
            "COPY cases (case_id, path, court, court_group, court_group_label, year, month, decision_date, case_no, case_name, case_type, decision_type, summary, body_text, source_url, commit_sha, cited_laws, cited_law_titles, cited_count) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY cases start failed: {e}")))?;

    while let Some(chunk_res) = rx_a.recv().await {
        let chunk = chunk_res?;
        copy_a
            .send(chunk.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY cases send failed: {e}")))?;
    }
    let cases_copied = copy_a
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY cases finish failed: {e}")))?
        as i64;
    let _ = reader_a.await;

    // Pass B: Stream case_citations
    let db_path_b = db_path.to_path_buf();
    let (tx_b, mut rx_b) = tokio::sync::mpsc::channel::<Result<Vec<u8>, AppError>>(8);

    let reader_b = tokio::task::spawn_blocking(move || {
        let res = (|| -> AppResult<()> {
            let conn = open_sqlite_readonly(&db_path_b)?;
            let mut stmt = conn
                .prepare(
                    r#"
                    SELECT c.case_id, cc.law_path, cc.target_file, cc.occurrences
                    FROM case_citations cc
                    JOIN cases c ON c.id = cc.case_row_id
                    "#,
                )
                .map_err(|e| {
                    AppError::Internal(format!("SQLite case_citations prepare failed: {e}"))
                })?;

            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Internal(format!("SQLite case_citations query failed: {e}")))?;

            let mut buf = Vec::with_capacity(COPY_FLUSH_BYTES + 65536);

            while let Some(row) = rows
                .next()
                .map_err(|e| AppError::Internal(format!("SQLite case_citations row error: {e}")))?
            {
                let case_id: String = row.get(0).unwrap_or_default();
                let law_path: String = row.get(1).unwrap_or_default();
                let target_file: String = row.get(2).unwrap_or_default();
                let occurrences: i32 = row.get(3).unwrap_or(1);

                let art_num = if target_file.is_empty() {
                    String::new()
                } else {
                    filename_to_article_key(&target_file)
                        .map(|(k, is_s)| article_key_to_kanji(&k, is_s))
                        .unwrap_or_default()
                };

                push_copy_text(&mut buf, &case_id);
                buf.push(b'\t');
                push_copy_text(&mut buf, &law_path);
                buf.push(b'\t');
                push_copy_text(&mut buf, &target_file);
                buf.push(b'\t');
                push_copy_text(&mut buf, &art_num);
                buf.push(b'\t');
                // citation_text empty string
                buf.push(b'\t');
                let _ = writeln!(&mut buf, "{occurrences}");

                if buf.len() >= COPY_FLUSH_BYTES {
                    let chunk = std::mem::replace(
                        &mut buf,
                        Vec::with_capacity(COPY_FLUSH_BYTES + 65536),
                    );
                    if tx_b.blocking_send(Ok(chunk)).is_err() {
                        return Ok(());
                    }
                }
            }
            if !buf.is_empty() {
                let _ = tx_b.blocking_send(Ok(buf));
            }
            Ok(())
        })();

        if let Err(e) = res {
            let _ = tx_b.blocking_send(Err(e));
        }
    });

    let mut copy_b = pool
        .copy_in_raw(
            "COPY case_citations (case_id, law_path, file, article_num, citation_text, occurrences) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY case_citations start failed: {e}")))?;

    while let Some(chunk_res) = rx_b.recv().await {
        let chunk = chunk_res?;
        copy_b
            .send(chunk.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY case_citations send failed: {e}")))?;
    }
    let cits_copied = copy_b
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY case_citations finish failed: {e}")))?
        as i64;
    let _ = reader_b.await;

    Ok((cases_copied, cits_copied))
}

async fn copy_statute_refs_from_sqlite(pool: &PgPool, db_path: &Path) -> AppResult<i64> {
    let db_path = db_path.to_path_buf();
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Result<Vec<u8>, AppError>>(8);

    let reader = tokio::task::spawn_blocking(move || {
        let res = (|| -> AppResult<()> {
            let conn = open_sqlite_readonly(&db_path)?;
            let mut stmt = conn
                .prepare(
                    r#"
                    SELECT
                        source_law, source_law_title, source_kind_label, source_file,
                        source_article_num, source_caption, source_line_no,
                        target_law, target_file, target_article_num,
                        ref_text, snippet, is_junyo
                    FROM statute_refs
                    "#,
                )
                .map_err(|e| AppError::Internal(format!("SQLite statute_refs prepare failed: {e}")))?;

            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Internal(format!("SQLite statute_refs query failed: {e}")))?;

            let mut buf = Vec::with_capacity(COPY_FLUSH_BYTES + 65536);

            while let Some(row) = rows
                .next()
                .map_err(|e| AppError::Internal(format!("SQLite statute_refs row error: {e}")))?
            {
                let source_law: String = row.get(0).unwrap_or_default();
                let source_law_title: String = row.get(1).unwrap_or_default();
                let source_kind_label: String = row.get(2).unwrap_or_default();
                let source_file: String = row.get(3).unwrap_or_default();
                let source_article_num: String = row.get(4).unwrap_or_default();
                let source_caption: String = row.get(5).unwrap_or_default();
                let source_line_no: i32 = row.get(6).unwrap_or(1);
                let target_law: String = row.get(7).unwrap_or_default();
                let target_file: String = row.get(8).unwrap_or_default();
                let target_article_num: String = row.get(9).unwrap_or_default();
                let ref_text: String = row.get(10).unwrap_or_default();
                let snippet: String = row.get(11).unwrap_or_default();
                let is_junyo: i32 = row.get(12).unwrap_or(0);

                push_copy_text(&mut buf, &source_law);
                buf.push(b'\t');
                push_copy_text(&mut buf, &source_law_title);
                buf.push(b'\t');
                push_copy_text(&mut buf, &source_kind_label);
                buf.push(b'\t');
                push_copy_text(&mut buf, &source_file);
                buf.push(b'\t');
                push_copy_text(&mut buf, &source_article_num);
                buf.push(b'\t');
                push_copy_text(&mut buf, &source_caption);
                buf.push(b'\t');
                let _ = write!(&mut buf, "{source_line_no}\t");
                push_copy_text(&mut buf, &target_law);
                buf.push(b'\t');
                push_copy_text(&mut buf, &target_file);
                buf.push(b'\t');
                push_copy_text(&mut buf, &target_article_num);
                buf.push(b'\t');
                push_copy_text(&mut buf, &ref_text);
                buf.push(b'\t');
                push_copy_text(&mut buf, &snippet);
                buf.push(b'\t');
                buf.extend_from_slice(if is_junyo != 0 { b"t\n" } else { b"f\n" });

                if buf.len() >= COPY_FLUSH_BYTES {
                    let chunk = std::mem::replace(
                        &mut buf,
                        Vec::with_capacity(COPY_FLUSH_BYTES + 65536),
                    );
                    if tx.blocking_send(Ok(chunk)).is_err() {
                        return Ok(());
                    }
                }
            }
            if !buf.is_empty() {
                let _ = tx.blocking_send(Ok(buf));
            }
            Ok(())
        })();

        if let Err(e) = res {
            let _ = tx.blocking_send(Err(e));
        }
    });

    let mut copy = pool
        .copy_in_raw(
            "COPY statute_refs (source_law, source_law_title, source_kind_label, source_file, source_article_num, source_caption, source_line_no, target_law, target_file, target_article_num, ref_text, snippet, is_junyo) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY statute_refs start failed: {e}")))?;

    while let Some(chunk_res) = rx.recv().await {
        let chunk = chunk_res?;
        copy.send(chunk.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY statute_refs send failed: {e}")))?;
    }
    let copied = copy
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY statute_refs finish failed: {e}")))?
        as i64;
    let _ = reader.await;
    Ok(copied)
}

async fn copy_diagnostics_from_sqlite(pool: &PgPool, db_path: &Path) -> AppResult<(i64, i64, i64)> {
    let db_path = db_path.to_path_buf();
    let (buf, reviewed_cnt, drafting_cnt) = tokio::task::spawn_blocking(move || -> AppResult<(Vec<u8>, i64, i64)> {
        let conn = open_sqlite_readonly(&db_path)?;
        let mut stmt = conn
            .prepare(
                r#"
                SELECT
                    id, law_path, law_title, kind_label, file, file_exists, article_num,
                    severity, category, category_label, message, snippet,
                    reviewed, review_verdict, review_note, is_drafting_error
                FROM diagnostics_flags
                ORDER BY row_num ASC
                "#,
            )
            .map_err(|e| AppError::Internal(format!("SQLite diagnostics prepare failed: {e}")))?;

        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Internal(format!("SQLite diagnostics query failed: {e}")))?;

        let mut buf = Vec::with_capacity(4 * 1024 * 1024);
        let mut reviewed_cnt = 0i64;
        let mut drafting_cnt = 0i64;

        while let Some(row) = rows
            .next()
            .map_err(|e| AppError::Internal(format!("SQLite diagnostics row error: {e}")))?
        {
            let id: String = row.get(0).unwrap_or_default();
            let law_path: String = row.get(1).unwrap_or_default();
            let law_title: String = row.get(2).unwrap_or_default();
            let kind_lbl: String = row.get(3).unwrap_or_default();
            let raw_file: String = row.get(4).unwrap_or_default();
            let file_exists: i32 = row.get(5).unwrap_or(0);
            let raw_art: String = row.get(6).unwrap_or_default();
            let severity: String = row.get(7).unwrap_or_else(|_| "info".into());
            let category: String = row.get(8).unwrap_or_default();
            let category_label: String = row.get(9).unwrap_or_default();
            let message: String = row.get(10).unwrap_or_default();
            let snippet: String = row.get(11).unwrap_or_default();
            let reviewed: i32 = row.get(12).unwrap_or(0);
            let review_verdict: Option<String> = row.get(13).unwrap_or(None);
            let review_note: Option<String> = row.get(14).unwrap_or(None);
            let is_drafting: i32 = row.get(15).unwrap_or(0);

            if reviewed != 0 {
                reviewed_cnt += 1;
            }
            if is_drafting != 0 {
                drafting_cnt += 1;
            }

            let clickable_file: Option<&str> = if file_exists != 0 && !raw_file.is_empty() {
                Some(raw_file.as_str())
            } else {
                None
            };

            let art_label: Option<String> = if raw_art.is_empty() {
                None
            } else if clickable_file.is_none()
                && raw_file.ends_with(".md")
                && !raw_art.ends_with("（削除済）")
            {
                Some(format!("{raw_art}（現行本文なし）"))
            } else {
                Some(raw_art)
            };

            let snip_opt = if snippet.is_empty() {
                None
            } else {
                Some(snippet.as_str())
            };

            push_copy_text(&mut buf, &id);
            buf.push(b'\t');
            push_copy_text(&mut buf, &law_path);
            buf.push(b'\t');
            push_copy_text(&mut buf, &law_title);
            buf.push(b'\t');
            push_copy_text(&mut buf, &kind_lbl);
            buf.push(b'\t');
            push_copy_opt_text(&mut buf, clickable_file);
            buf.push(b'\t');
            push_copy_opt_text(&mut buf, art_label.as_deref());
            buf.push(b'\t');
            push_copy_text(&mut buf, &severity);
            buf.push(b'\t');
            push_copy_text(&mut buf, &category);
            buf.push(b'\t');
            push_copy_text(&mut buf, &category_label);
            buf.push(b'\t');
            push_copy_text(&mut buf, &message);
            buf.push(b'\t');
            push_copy_opt_i32(&mut buf, None); // line_no computed dynamically for active articles
            buf.push(b'\t');
            push_copy_opt_text(&mut buf, snip_opt);
            buf.push(b'\t');
            buf.extend_from_slice(if reviewed != 0 { b"t\t" } else { b"f\t" });
            push_copy_opt_text(&mut buf, review_verdict.as_deref());
            buf.push(b'\t');
            push_copy_opt_text(&mut buf, review_note.as_deref());
            buf.push(b'\t');
            buf.extend_from_slice(if is_drafting != 0 { b"t\n" } else { b"f\n" });
        }

        Ok((buf, reviewed_cnt, drafting_cnt))
    })
    .await
    .map_err(|e| AppError::Internal(format!("Diagnostics reader join error: {e}")))??;

    let mut copy = pool
        .copy_in_raw(
            "COPY diagnostics (id, law_path, law_title, kind_label, file, article_num, severity, category, category_label, message, line_no, snippet, reviewed, review_verdict, review_note, is_drafting_error) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY diagnostics start failed: {e}")))?;

    if !buf.is_empty() {
        copy.send(buf.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY diagnostics send failed: {e}")))?;
    }
    let copied = copy
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY diagnostics finish failed: {e}")))?
        as i64;

    Ok((copied, reviewed_cnt, drafting_cnt))
}

async fn import_global_cache_from_sqlite(pool: &PgPool, db_path: &Path) -> AppResult<i64> {
    let db_path = db_path.to_path_buf();
    type GlobalCacheEntry = (String, String, Value, DateTime<Utc>);
    let entries = tokio::task::spawn_blocking(
        move || -> AppResult<Vec<GlobalCacheEntry>> {
            let conn = open_sqlite_readonly(&db_path)?;
            let mut stmt = conn
                .prepare("SELECT cache_key, endpoint, payload_json, fetched_at, ttl_seconds FROM api_cache")
                .map_err(|e| AppError::Internal(format!("SQLite api_cache prepare failed: {e}")))?;

            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Internal(format!("SQLite api_cache query failed: {e}")))?;
            let mut out = Vec::new();
            while let Some(row) = rows
                .next()
                .map_err(|e| AppError::Internal(format!("SQLite api_cache row error: {e}")))?
            {
                let key: String = row.get(0).unwrap_or_default();
                let endpoint: String = row.get(1).unwrap_or_default();
                let payload_str: String = row.get(2).unwrap_or_default();
                let fetched_at: f64 = row.get(3).unwrap_or(0.0);
                let ttl_secs: i64 = row.get(4).unwrap_or(86400);

                let clean_payload = strip_nul(&payload_str);
                let Ok(payload_val) = serde_json::from_str::<Value>(&clean_payload) else {
                    continue;
                };
                let exp_ts = (fetched_at as i64).saturating_add(ttl_secs);
                let expires_at =
                    DateTime::from_timestamp(exp_ts, 0).unwrap_or_else(Utc::now);
                out.push((key, endpoint, payload_val, expires_at));
            }
            Ok(out)
        },
    )
    .await
    .map_err(|e| AppError::Internal(format!("global_law_cache reader join error: {e}")))??;

    let mut count = 0i64;
    for (key, endpoint, payload, expires_at) in entries {
        sqlx::query(
            r#"
            INSERT INTO global_law_cache (cache_key, endpoint, payload, expires_at, updated_at)
            VALUES ($1, $2, $3, $4, now())
            ON CONFLICT (cache_key) DO UPDATE SET
                endpoint   = EXCLUDED.endpoint,
                payload    = EXCLUDED.payload,
                expires_at = EXCLUDED.expires_at,
                updated_at = now()
            "#,
        )
        .bind(&key)
        .bind(&endpoint)
        .bind(&payload)
        .bind(expires_at)
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("global_law_cache upsert failed: {e}")))?;
        count += 1;
    }
    Ok(count)
}

async fn import_workspace_from_sqlite(pool: &PgPool, db_path: &Path) -> AppResult<(i64, i64)> {
    let db_path = db_path.to_path_buf();
    type ProjRow = (String, String, String, String, String, String);
    type AnnRow = (
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        i32,
        Option<i32>,
        String,
        String,
        String,
        Vec<String>,
        String,
        String,
    );

    let (projects, annotations) =
        tokio::task::spawn_blocking(move || -> AppResult<(Vec<ProjRow>, Vec<AnnRow>)> {
            let conn = open_sqlite_readonly(&db_path)?;
            let mut projects = Vec::new();
            if let Ok(mut stmt) = conn.prepare(
                "SELECT id, name, description, color, created_at, updated_at FROM projects",
            ) {
                if let Ok(mut rows) = stmt.query([]) {
                    while let Ok(Some(r)) = rows.next() {
                        projects.push((
                            r.get(0).unwrap_or_default(),
                            r.get(1).unwrap_or_default(),
                            r.get(2).unwrap_or_default(),
                            r.get(3).unwrap_or_else(|_| "sky".into()),
                            r.get(4).unwrap_or_default(),
                            r.get(5).unwrap_or_default(),
                        ));
                    }
                }
            }

            let mut anns = Vec::new();
            if let Ok(mut stmt) = conn.prepare(
                r#"
                SELECT id, project_id, target_kind, law_path, file, case_id,
                       target_title, line_no, para_num, quote_text, memo, color,
                       tags_json, created_at, updated_at
                FROM annotations
                "#,
            ) {
                if let Ok(mut rows) = stmt.query([]) {
                    while let Ok(Some(r)) = rows.next() {
                        let tags_json: String = r.get(12).unwrap_or_else(|_| "[]".into());
                        let tags: Vec<String> =
                            serde_json::from_str(&tags_json).unwrap_or_default();
                        anns.push((
                            r.get(0).unwrap_or_default(),
                            r.get(1).unwrap_or_default(),
                            r.get(2).unwrap_or_else(|_| "article".into()),
                            r.get(3).unwrap_or(None),
                            r.get(4).unwrap_or(None),
                            r.get(5).unwrap_or(None),
                            r.get(6).unwrap_or_default(),
                            r.get(7).unwrap_or(1),
                            r.get(8).unwrap_or(None),
                            r.get(9).unwrap_or_default(),
                            r.get(10).unwrap_or_default(),
                            r.get(11).unwrap_or_else(|_| "amber".into()),
                            tags,
                            r.get(13).unwrap_or_default(),
                            r.get(14).unwrap_or_default(),
                        ));
                    }
                }
            }
            Ok((projects, anns))
        })
        .await
        .map_err(|e| AppError::Internal(format!("workspace.db reader join error: {e}")))??;

    let mut p_cnt = 0i64;
    for (id, name, desc, color, created_at, updated_at) in projects {
        let res = sqlx::query(
            r#"
            INSERT INTO workspace_projects (id, name, description, color, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (id) DO NOTHING
            "#,
        )
        .bind(strip_nul(&id).as_ref())
        .bind(strip_nul(&name).as_ref())
        .bind(strip_nul(&desc).as_ref())
        .bind(strip_nul(&color).as_ref())
        .bind(&created_at)
        .bind(&updated_at)
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("workspace_projects merge failed: {e}")))?;
        p_cnt += res.rows_affected() as i64;
    }

    let mut a_cnt = 0i64;
    for (
        id,
        pid,
        tk,
        lp,
        fl,
        cid,
        title,
        lno,
        pnum,
        quote,
        memo,
        color,
        tags,
        created_at,
        updated_at,
    ) in annotations
    {
        let res = sqlx::query(
            r#"
            INSERT INTO workspace_annotations (
                id, project_id, target_kind, law_path, file, case_id,
                target_title, line_no, para_num, quote_text, memo, color,
                tags, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
            ON CONFLICT (id) DO NOTHING
            "#,
        )
        .bind(strip_nul(&id).as_ref())
        .bind(strip_nul(&pid).as_ref())
        .bind(&tk)
        .bind(&lp)
        .bind(&fl)
        .bind(&cid)
        .bind(strip_nul(&title).as_ref())
        .bind(lno)
        .bind(pnum)
        .bind(strip_nul(&quote).as_ref())
        .bind(strip_nul(&memo).as_ref())
        .bind(&color)
        .bind(&tags)
        .bind(&created_at)
        .bind(&updated_at)
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("workspace_annotations merge failed: {e}")))?;
        a_cnt += res.rows_affected() as i64;
    }

    Ok((p_cnt, a_cnt))
}

// ===========================================================================
// MODE 2: Pure-Rust Native Parallel Ingestion from Git Repositories (`--sync`)
// ===========================================================================

fn walk_law_md_files(law_dir: &Path) -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let mut stack = vec![law_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if !entry.file_name().to_string_lossy().starts_with('.') {
                    stack.push(path);
                }
            } else if ft.is_file() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.ends_with(".md") {
                    continue;
                }
                if NON_ARTICLE_NAMES.contains(&name.to_ascii_lowercase().as_str()) {
                    continue;
                }
                if let Ok(rel) = path.strip_prefix(law_dir) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    results.push((rel_str, path));
                }
            }
        }
    }
    results.sort_by(|a, b| a.0.cmp(&b.0));
    results
}

fn collect_caselaw_txt_files(caselaw_repo_dir: &Path) -> Vec<(String, PathBuf)> {
    let root = {
        let jp = caselaw_repo_dir.join("裁判例");
        if jp.is_dir() {
            jp
        } else {
            caselaw_repo_dir.to_path_buf()
        }
    };
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if !entry.file_name().to_string_lossy().starts_with('.') {
                    stack.push(path);
                }
            } else if ft.is_file() {
                let fname = entry.file_name();
                let name = fname.to_string_lossy();
                if name.ends_with(".txt") {
                    if let Ok(rel) = path.strip_prefix(caselaw_repo_dir) {
                        out.push((rel.to_string_lossy().replace('\\', "/"), path));
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn load_caselaw_git_metadata_map(
    caselaw_repo_dir: &Path,
) -> HashMap<String, (String, String, String, Option<String>)> {
    let mut out = HashMap::new();
    if !caselaw_repo_dir.join(".git").exists() {
        return out;
    }
    let Ok(res) = Command::new("git")
        .arg("-C")
        .arg(caselaw_repo_dir)
        .args(["log", "--no-merges", "--format=%H%x1f%B%x1e"])
        .output()
    else {
        return out;
    };
    if !res.status.success() {
        return out;
    }

    static SOURCE_ID_RE: OnceLock<Regex> = OnceLock::new();
    let id_re = SOURCE_ID_RE.get_or_init(|| {
        Regex::new(r"(?m)^Source-file:\s*https?://\S+/hanrei-pdf-(\d+)\.pdf\s*$").unwrap()
    });
    static CASE_NUM_RE: OnceLock<Regex> = OnceLock::new();
    let cn_re = CASE_NUM_RE.get_or_init(|| Regex::new(r"(?m)^Case-number:\s*(.+?)\s*$").unwrap());
    static JDATE_RE: OnceLock<Regex> = OnceLock::new();
    let jd_re = JDATE_RE
        .get_or_init(|| Regex::new(r"(?m)^Judgment-date:\s*(\d{4}-\d{2}-\d{2})\s*$").unwrap());

    let stdout = String::from_utf8_lossy(&res.stdout);
    for rec in stdout.split('\x1e') {
        let rec = rec.trim();
        let Some((sha, body)) = rec.split_once('\x1f') else {
            continue;
        };
        let Some(cid) = id_re.captures(body).and_then(|c| c.get(1)).map(|m| m.as_str()) else {
            continue;
        };
        if out.contains_key(cid) {
            continue;
        }
        let (case_no, case_name) = cn_re
            .captures(body)
            .and_then(|c| c.get(1))
            .map(|m| split_case_number_trailer(m.as_str()))
            .unwrap_or_default();
        let jdate = jd_re
            .captures(body)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string());
        out.insert(cid.to_string(), (sha.trim().to_string(), case_no, case_name, jdate));
    }
    out
}

fn compact_case_body_for_pgroonga(raw_text: &str) -> String {
    static PAGE_MARKER_RE: OnceLock<Regex> = OnceLock::new();
    let pm_re = PAGE_MARKER_RE.get_or_init(|| Regex::new(r"^-?\s*\d+\s*-?$").unwrap());
    static MULTI_WS_RE: OnceLock<Regex> = OnceLock::new();
    let ws_re = MULTI_WS_RE.get_or_init(|| Regex::new(r"[ \t\u{3000}]{2,}").unwrap());

    let mut lines = Vec::new();
    for ln in raw_text.lines() {
        let s = ln.trim();
        if s.is_empty() || pm_re.is_match(s) {
            continue;
        }
        lines.push(ws_re.replace_all(s, " ").into_owned());
    }
    let joined = lines.join("\n");
    let chars: Vec<char> = joined.chars().collect();
    if chars.len() > 8000 {
        let head: String = chars[..6500].iter().collect();
        let tail: String = chars[chars.len() - 1500..].iter().collect();
        format!("{head}\n…\n{tail}")
    } else {
        joined
    }
}

/// Pure-Rust zero-Python parallel ingestion straight from `data/japan-law/` and `data/japan-law-caselaw/`.
///
/// Populates ALL 6 corpus tables (`laws`, `articles`, `statute_refs`, `diagnostics`,
/// `cases`, `case_citations`) natively via `lawide-parser` + `rayon` + PostgreSQL `COPY`.
pub async fn ingest_from_repos(
    pool: &PgPool,
    law_repo_dir: &Path,
    caselaw_repo_dir: &Path,
    force: bool,
) -> AppResult<IngestReport> {
    let started = Instant::now();

    if !force {
        if let Some(mut skipped) =
            check_already_synced(pool, law_repo_dir, caselaw_repo_dir).await?
        {
            skipped.elapsed_ms = started.elapsed().as_millis();
            return Ok(skipped);
        }
    }

    let repo_head = git_rev_parse(law_repo_dir, "main");
    let caselaw_head = git_rev_parse(caselaw_repo_dir, "HEAD");

    let catalog = load_catalog_from_repo(law_repo_dir)?;
    info!(
        "Native repo ingest starting: {} laws in {:?}",
        catalog.laws.len(),
        law_repo_dir
    );

    drop_bulk_indexes(pool).await?;
    sqlx::query(
        "TRUNCATE TABLE laws, articles, cases, case_citations, statute_refs, diagnostics RESTART IDENTITY",
    )
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("TRUNCATE failed: {e}")))?;

    // 1. COPY laws
    let laws_count = copy_laws(pool, &catalog.laws).await?;

    // 2. Parallel pre-scan file lists per law & build shared `lawide-parser` catalog indexes
    let repo_dir_owned = law_repo_dir.to_path_buf();
    let catalog_laws = catalog.laws.clone();
    let mishiko_set = catalog.mishiko_files.clone();

    let (articles_chunks, refs_chunks, parser_catalog) =
        tokio::task::spawn_blocking(move || {
            // Walk file lists per law in parallel
            let law_file_lists: Vec<(String, Vec<(String, PathBuf)>)> = catalog_laws
                .par_iter()
                .map(|l| {
                    let ld = repo_dir_owned.join(&l.law_path);
                    (l.law_path.clone(), walk_law_md_files(&ld))
                })
                .collect();

            let mut files_by_law: HashMap<String, Vec<String>> =
                HashMap::with_capacity(law_file_lists.len());
            let mut catalog_entries: Vec<CatalogEntry> = Vec::with_capacity(catalog_laws.len());

            for (l, (_, flist)) in catalog_laws.iter().zip(law_file_lists.iter()) {
                let rels: Vec<String> = flist.iter().map(|(rf, _)| rf.clone()).collect();
                catalog_entries.push(CatalogEntry {
                    law_path: l.law_path.clone(),
                    title: l.title.clone(),
                    law_num: l.law_num.clone(),
                    kind: l.kind.clone(),
                    law_dir: Some(repo_dir_owned.join(&l.law_path)),
                    files: Some(rels.clone()),
                });
                files_by_law.insert(l.law_path.clone(), rels);
            }

            let parser_catalog = Arc::new(LawCatalogIndex::new(&catalog_entries));
            let cross_idx = CrossRefCatalogIndex::build(&parser_catalog, files_by_law);

            // Single-pass parallel read: emit BOTH `articles` TSV and `statute_refs` TSV per law!
            let pairs: Vec<(Vec<u8>, Vec<u8>)> = catalog_laws
                .par_iter()
                .zip(law_file_lists.par_iter())
                .map(|(law, (_, files))| {
                    let mut art_buf = Vec::with_capacity(files.len() * 512);
                    let mut law_articles_for_xref: Vec<(String, String, String, String)> =
                        Vec::with_capacity(files.len());

                    for (rel_file, fpath) in files {
                        let Ok(raw) = std::fs::read_to_string(fpath) else {
                            continue;
                        };
                        let (article_num, caption) =
                            extract_quick_article_header(&raw, rel_file);
                        let section_type = section_type_for_file(rel_file);
                        let article_key = article_key_for_file(rel_file);
                        let has_mishiko =
                            mishiko_set.contains(&(law.law_path.clone(), rel_file.clone()));

                        push_copy_text(&mut art_buf, &law.law_path);
                        art_buf.push(b'\t');
                        push_copy_text(&mut art_buf, rel_file);
                        art_buf.push(b'\t');
                        push_copy_text(&mut art_buf, section_type);
                        art_buf.push(b'\t');
                        push_copy_text(&mut art_buf, &article_num);
                        art_buf.push(b'\t');
                        push_copy_text(&mut art_buf, &article_key);
                        art_buf.push(b'\t');
                        push_copy_text(&mut art_buf, &caption);
                        art_buf.push(b'\t');
                        art_buf.push(b'\t'); // chapter
                        push_copy_text(&mut art_buf, &raw);
                        art_buf.push(b'\t');
                        art_buf.extend_from_slice(if has_mishiko { b"t\n" } else { b"f\n" });

                        if rel_file == "main.md"
                            || rel_file == "enact.md"
                            || rel_file.starts_with("art-")
                            || rel_file.starts_with("suppl/")
                        {
                            law_articles_for_xref.push((
                                rel_file.clone(),
                                article_num,
                                caption,
                                raw,
                            ));
                        }
                    }

                    let mut ref_buf = Vec::new();
                    if !law_articles_for_xref.is_empty() {
                        let xrefs = extract_cross_law_refs_for_law(
                            &law.law_path,
                            &law.title,
                            &law.kind,
                            &law_articles_for_xref,
                            &cross_idx,
                        );
                        ref_buf.reserve(xrefs.len() * 200);
                        for xr in xrefs {
                            push_copy_text(&mut ref_buf, &xr.source_law);
                            ref_buf.push(b'\t');
                            push_copy_text(&mut ref_buf, &law.title);
                            ref_buf.push(b'\t');
                            push_copy_text(&mut ref_buf, &law.kind_label);
                            ref_buf.push(b'\t');
                            push_copy_text(&mut ref_buf, &xr.source_file);
                            ref_buf.push(b'\t');
                            push_copy_text(&mut ref_buf, &xr.source_article_num);
                            ref_buf.push(b'\t');
                            push_copy_text(&mut ref_buf, &xr.source_caption);
                            ref_buf.push(b'\t');
                            let _ = write!(&mut ref_buf, "{}\t", xr.line_no);
                            push_copy_text(&mut ref_buf, &xr.target_law);
                            ref_buf.push(b'\t');
                            push_copy_text(&mut ref_buf, &xr.target_file);
                            ref_buf.push(b'\t');
                            push_copy_text(&mut ref_buf, &xr.target_article_num);
                            ref_buf.push(b'\t');
                            push_copy_text(&mut ref_buf, &xr.ref_text);
                            ref_buf.push(b'\t');
                            push_copy_text(&mut ref_buf, &xr.snippet);
                            ref_buf.push(b'\t');
                            ref_buf.extend_from_slice(if xr.is_junyo {
                                b"t\n"
                            } else {
                                b"f\n"
                            });
                        }
                    }

                    (art_buf, ref_buf)
                })
                .collect();

            let mut art_chunks = Vec::with_capacity(pairs.len());
            let mut ref_chunks = Vec::with_capacity(pairs.len());
            for (ab, rb) in pairs {
                if !ab.is_empty() {
                    art_chunks.push(ab);
                }
                if !rb.is_empty() {
                    ref_chunks.push(rb);
                }
            }
            (art_chunks, ref_chunks, parser_catalog)
        })
        .await
        .map_err(|e| AppError::Internal(format!("Parallel article+crossref scan failed: {e}")))?;

    // Stream articles via COPY
    let mut copy_art = pool
        .copy_in_raw(
            "COPY articles (law_path, file, section_type, article_num, article_key, caption, chapter, body_text, has_mishiko) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY articles start failed: {e}")))?;

    let mut pending = Vec::with_capacity(COPY_FLUSH_BYTES + 65536);
    for chunk in articles_chunks {
        pending.extend_from_slice(&chunk);
        if pending.len() >= COPY_FLUSH_BYTES {
            copy_art
                .send(pending.as_slice())
                .await
                .map_err(|e| AppError::Internal(format!("COPY articles send failed: {e}")))?;
            pending.clear();
        }
    }
    if !pending.is_empty() {
        copy_art
            .send(pending.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY articles final send failed: {e}")))?;
    }
    let articles_count = copy_art
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY articles finish failed: {e}")))?
        as i64;
    info!("Native ingest copied {articles_count} articles");

    // Stream statute_refs via COPY
    let mut copy_refs = pool
        .copy_in_raw(
            "COPY statute_refs (source_law, source_law_title, source_kind_label, source_file, source_article_num, source_caption, source_line_no, target_law, target_file, target_article_num, ref_text, snippet, is_junyo) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY statute_refs start failed: {e}")))?;

    pending.clear();
    for chunk in refs_chunks {
        pending.extend_from_slice(&chunk);
        if pending.len() >= COPY_FLUSH_BYTES {
            copy_refs
                .send(pending.as_slice())
                .await
                .map_err(|e| AppError::Internal(format!("COPY statute_refs send failed: {e}")))?;
            pending.clear();
        }
    }
    if !pending.is_empty() {
        copy_refs
            .send(pending.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY statute_refs final send failed: {e}")))?;
    }
    let statute_refs_count = copy_refs
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY statute_refs finish failed: {e}")))?
        as i64;
    info!("Native ingest copied {statute_refs_count} statute_refs");

    // 3. Diagnostics from vulnerabilities/data/{flags.csv, reviewed.csv}
    let (diagnostics_count, diagnostics_reviewed_count, diagnostics_drafting_error_count) =
        ingest_diagnostics_from_csv(pool, law_repo_dir, &catalog).await?;
    info!("Native ingest copied {diagnostics_count} diagnostics");

    // 4. Case law + case_citations from data/japan-law-caselaw/ (git log + rayon + CaselawCitationResolver)
    let (cases_count, case_citations_count) = if caselaw_repo_dir.is_dir() {
        ingest_cases_from_repo(pool, caselaw_repo_dir, parser_catalog).await?
    } else {
        (0, 0)
    };
    info!("Native ingest copied {cases_count} cases and {case_citations_count} case_citations");

    // 5. Rebuild indexes + ANALYZE
    rebuild_bulk_indexes(pool).await?;

    let mut report = IngestReport {
        mode: "repos".to_string(),
        skipped: false,
        laws_count,
        articles_count,
        cases_count,
        case_citations_count,
        statute_refs_count,
        diagnostics_count,
        diagnostics_reviewed_count,
        diagnostics_drafting_error_count,
        global_cache_count: 0,
        workspace_projects_imported: 0,
        workspace_annotations_imported: 0,
        repo_head,
        caselaw_head,
        elapsed_ms: 0,
    };

    write_index_meta_report(pool, &report).await?;
    report.elapsed_ms = started.elapsed().as_millis();
    info!("Native repo ingest finished in {}ms", report.elapsed_ms);
    Ok(report)
}

async fn ingest_diagnostics_from_csv(
    pool: &PgPool,
    law_repo_dir: &Path,
    catalog: &LoadedCatalog,
) -> AppResult<(i64, i64, i64)> {
    let vdir = law_repo_dir.join("vulnerabilities/data");
    if !vdir.is_dir() {
        return Ok((0, 0, 0));
    }
    let raw_rows = load_merged_vulnerability_csv_rows(&vdir)?;
    if raw_rows.is_empty() {
        return Ok((0, 0, 0));
    }

    let mut title_to_lp: HashMap<String, String> = HashMap::new();
    for l in &catalog.laws {
        title_to_lp
            .entry(l.title.clone())
            .or_insert_with(|| l.law_path.clone());
    }

    static JAPAN_TITLE_RE: OnceLock<Regex> = OnceLock::new();
    let jtitle_re =
        JAPAN_TITLE_RE.get_or_init(|| Regex::new(r"Japan:\s*([^:：\n]+?)(?:\s*:|$)").unwrap());

    let mut buf = Vec::with_capacity(4 * 1024 * 1024);
    let mut reviewed_cnt = 0i64;
    let mut drafting_cnt = 0i64;

    for (idx_zero, row) in raw_rows.iter().enumerate() {
        let idx = idx_zero + 1;
        let get = |k: &str| row.get(k).map(|s| s.trim()).unwrap_or("");
        let cat_en = get("category");
        let cat_ja = get("category_ja");
        let detector = get("detector");
        let raw_path = get("path");
        let flag_date = get("date");
        let reference = get("reference");
        let summary = get("summary");

        let category = normalize_category_code(cat_en, detector);
        let cat_label = category_label_for(&category, cat_ja, cat_en);

        let review_raw = get("review");
        let survives_raw = get("survives_rebuttal");
        let review_note_raw = get("review_note");
        let review_note = if review_note_raw.is_empty() {
            None
        } else {
            Some(review_note_raw)
        };

        let (reviewed, review_verdict, is_drafting_error) =
            classify_review(review_raw, survives_raw);
        let severity = assign_severity(
            &category,
            reviewed,
            review_verdict.as_deref(),
            is_drafting_error,
        );

        if reviewed {
            reviewed_cnt += 1;
        }
        if is_drafting_error {
            drafting_cnt += 1;
        }

        // Normalize target law_path & rel_file
        let norm_path = raw_path.replace('\\', "/");
        let norm_path = norm_path.trim_matches('/');

        let (law_path, rel_file, law_title, kind_lbl, file_exists) = if norm_path.is_empty() {
            if let Some(m) = jtitle_re.captures(summary).and_then(|c| c.get(1)) {
                let cand = m.as_str().trim();
                if let Some(lp) = title_to_lp.get(cand) {
                    let l = &catalog.laws[catalog.laws_by_path[lp]];
                    (
                        lp.clone(),
                        String::new(),
                        l.title.clone(),
                        l.kind_label.clone(),
                        false,
                    )
                } else {
                    (
                        String::new(),
                        String::new(),
                        cand.to_string(),
                        "その他".to_string(),
                        false,
                    )
                }
            } else {
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    "その他".to_string(),
                    false,
                )
            }
        } else {
            let mut lp = String::new();
            let mut rf = String::new();
            if let Some((a, b)) = resolve_repo_rel_path(
                norm_path,
                &catalog.laws_by_path,
                &catalog.known_all_paths,
            ) {
                lp = a;
                rf = b;
            } else {
                let parts: Vec<&str> = norm_path.split('/').collect();
                for depth in (1..=parts.len().min(5)).rev() {
                    let prefix = parts[..depth].join("/");
                    if let Some(mapped) = catalog.old_to_new_paths.get(&prefix) {
                        lp = mapped.clone();
                        rf = if depth < parts.len() {
                            parts[depth..].join("/")
                        } else {
                            String::new()
                        };
                        break;
                    }
                }
            }

            if lp.is_empty() {
                (
                    String::new(),
                    norm_path.to_string(),
                    norm_path.to_string(),
                    "その他".to_string(),
                    false,
                )
            } else {
                if !catalog.laws_by_path.contains_key(&lp) {
                    if let Some(mapped) = catalog.old_to_new_paths.get(&lp) {
                        lp = mapped.clone();
                    }
                }
                if let Some(&l_idx) = catalog.laws_by_path.get(&lp) {
                    let l = &catalog.laws[l_idx];
                    let exists = rf.ends_with(".md") && law_repo_dir.join(&lp).join(&rf).is_file();
                    (lp, rf, l.title.clone(), l.kind_label.clone(), exists)
                } else {
                    let first = lp.split('/').next().unwrap_or("other");
                    let kl = kind_label(first).to_string();
                    let title_fb = lp.clone();
                    (lp, rf, title_fb, kl, false)
                }
            }
        };

        let clickable_file: Option<&str> = if file_exists && !rel_file.is_empty() {
            Some(rel_file.as_str())
        } else {
            None
        };

        let raw_art = format_article_label_from_file(&rel_file);
        let art_label: Option<String> = if raw_art.is_empty() {
            None
        } else if clickable_file.is_none()
            && rel_file.ends_with(".md")
            && !raw_art.ends_with("（削除済）")
        {
            Some(format!("{raw_art}（現行本文なし）"))
        } else {
            Some(raw_art)
        };

        let snippet = clean_snippet(summary, 240);
        let message = build_flag_message(
            &category,
            &cat_label,
            flag_date,
            reference,
            summary,
            is_drafting_error,
            review_verdict.as_deref(),
        );
        let id = format!("vuln:{idx}");

        push_copy_text(&mut buf, &id);
        buf.push(b'\t');
        push_copy_text(&mut buf, &law_path);
        buf.push(b'\t');
        push_copy_text(&mut buf, &law_title);
        buf.push(b'\t');
        push_copy_text(&mut buf, &kind_lbl);
        buf.push(b'\t');
        push_copy_opt_text(&mut buf, clickable_file);
        buf.push(b'\t');
        push_copy_opt_text(&mut buf, art_label.as_deref());
        buf.push(b'\t');
        push_copy_text(&mut buf, severity.as_str());
        buf.push(b'\t');
        push_copy_text(&mut buf, &category);
        buf.push(b'\t');
        push_copy_text(&mut buf, &cat_label);
        buf.push(b'\t');
        push_copy_text(&mut buf, &message);
        buf.push(b'\t');
        push_copy_opt_i32(&mut buf, None);
        buf.push(b'\t');
        push_copy_opt_text(
            &mut buf,
            if snippet.is_empty() {
                None
            } else {
                Some(snippet.as_str())
            },
        );
        buf.push(b'\t');
        buf.extend_from_slice(if reviewed { b"t\t" } else { b"f\t" });
        push_copy_opt_text(&mut buf, review_verdict.as_deref());
        buf.push(b'\t');
        push_copy_opt_text(&mut buf, review_note);
        buf.push(b'\t');
        buf.extend_from_slice(if is_drafting_error { b"t\n" } else { b"f\n" });
    }

    let mut copy = pool
        .copy_in_raw(
            "COPY diagnostics (id, law_path, law_title, kind_label, file, article_num, severity, category, category_label, message, line_no, snippet, reviewed, review_verdict, review_note, is_drafting_error) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY diagnostics start failed: {e}")))?;

    if !buf.is_empty() {
        copy.send(buf.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY diagnostics send failed: {e}")))?;
    }
    let copied = copy
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY diagnostics finish failed: {e}")))?
        as i64;

    Ok((copied, reviewed_cnt, drafting_cnt))
}

async fn ingest_cases_from_repo(
    pool: &PgPool,
    caselaw_repo_dir: &Path,
    parser_catalog: Arc<LawCatalogIndex>,
) -> AppResult<(i64, i64)> {
    let repo_owned = caselaw_repo_dir.to_path_buf();

    // Pre-deduplicate case_ids deterministically before parallel parsing
    let parsed_pairs: Vec<(Vec<u8>, Vec<u8>)> = tokio::task::spawn_blocking(move || {
        let files = collect_caselaw_txt_files(&repo_owned);
        let git_meta = load_caselaw_git_metadata_map(&repo_owned);
        let resolver = CaselawCitationResolver::new(parser_catalog);

        let mut seen_ids: HashSet<String> = HashSet::with_capacity(files.len());
        let prepared: Vec<(String, String, PathBuf, String)> = files
            .into_iter()
            .enumerate()
            .map(|(idx, (rel_path, fpath))| {
                let parsed = parse_case_rel_path(&rel_path);
                let raw_cid = parsed.case_id;
                let mut cid = raw_cid.clone();
                if !seen_ids.insert(cid.clone()) {
                    cid = format!("{cid}_{}", idx + 1);
                    seen_ids.insert(cid.clone());
                }
                (cid, raw_cid, fpath, rel_path)
            })
            .collect();

        prepared
            .par_iter()
            .filter_map(|(cid, raw_cid, fpath, rel_path)| {
                let raw_bytes = std::fs::read(fpath).ok()?;
                let raw_text = sanitize_case_text(&String::from_utf8_lossy(&raw_bytes));
                let meta = parse_case_rel_path(rel_path);

                let mut commit_sha: Option<String> = None;
                let mut case_no = meta.case_no;
                let mut case_name = meta.case_name;
                let mut dec_date = meta.decision_date.unwrap_or_default();
                let mut year = meta.year.unwrap_or(0);
                let mut month = meta.month.unwrap_or(0);

                if let Some((sha, gm_no, gm_name, gm_date)) = git_meta.get(raw_cid) {
                    commit_sha = Some(sha.clone());
                    if !gm_no.is_empty() {
                        case_no = gm_no.clone();
                    }
                    if !gm_name.is_empty() {
                        case_name = gm_name.clone();
                    }
                    if let Some(jd) = gm_date {
                        dec_date = jd.clone();
                        if year == 0 && jd.len() >= 7 {
                            year = jd[..4].parse().unwrap_or(0);
                            month = jd[5..7].parse().unwrap_or(0);
                        }
                    }
                }

                let (decision_type, detected_name, summary) =
                    extract_decision_type_and_summary(&raw_text, &case_name, &case_no, 240);
                if case_name.is_empty() && !detected_name.is_empty() {
                    case_name = detected_name;
                }
                let case_type = infer_case_type(&case_no, &case_name, &meta.court_group);

                // Extract citations (bounded to head 250k + tail 50k chars matching Python)
                let cit_text_owned: String;
                let cit_text: &str = if raw_text.chars().count() > 300_000 {
                    let chars: Vec<char> = raw_text.chars().collect();
                    let head: String = chars[..250_000].iter().collect();
                    let tail: String = chars[chars.len() - 50_000..].iter().collect();
                    cit_text_owned = format!("{head}\n{tail}");
                    &cit_text_owned
                } else {
                    &raw_text
                };
                let cit_counts = resolver.extract_citations_for_index(cit_text);

                let mut law_totals: HashMap<&str, i32> = HashMap::new();
                let mut cit_buf = Vec::with_capacity(cit_counts.len() * 64);
                for ((lp, tf), occ) in &cit_counts {
                    *law_totals.entry(lp.as_str()).or_insert(0) += *occ;
                    let art_num = if tf.is_empty() {
                        String::new()
                    } else {
                        filename_to_article_key(tf)
                            .map(|(k, is_s)| article_key_to_kanji(&k, is_s))
                            .unwrap_or_default()
                    };
                    push_copy_text(&mut cit_buf, cid);
                    cit_buf.push(b'\t');
                    push_copy_text(&mut cit_buf, lp);
                    cit_buf.push(b'\t');
                    push_copy_text(&mut cit_buf, tf);
                    cit_buf.push(b'\t');
                    push_copy_text(&mut cit_buf, &art_num);
                    cit_buf.push(b'\t');
                    cit_buf.push(b'\t'); // citation_text
                    let _ = writeln!(&mut cit_buf, "{occ}");
                }

                let mut law_ranked: Vec<(&str, i32)> = law_totals.into_iter().collect();
                law_ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
                let top_laws: Vec<String> = law_ranked
                    .into_iter()
                    .take(12)
                    .map(|(lp, _)| lp.to_string())
                    .collect();
                let top_titles: Vec<String> = top_laws
                    .iter()
                    .map(|lp| resolver.get_law_title(lp))
                    .collect();
                let cited_count = cit_counts.len() as i32;

                let body_text = compact_case_body_for_pgroonga(&raw_text);
                let source_url = build_source_url(raw_cid);

                let mut case_buf = Vec::with_capacity(body_text.len() + 512);
                push_copy_text(&mut case_buf, cid);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, rel_path);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &meta.court);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &meta.court_group);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &meta.court_group_label);
                case_buf.push(b'\t');
                let _ = write!(&mut case_buf, "{year}\t{month}\t");
                push_copy_text(&mut case_buf, &dec_date);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &case_no);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &case_name);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, case_type);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &decision_type);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &summary);
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &body_text);
                case_buf.push(b'\t');
                push_copy_opt_text(&mut case_buf, source_url.as_deref());
                case_buf.push(b'\t');
                push_copy_opt_text(&mut case_buf, commit_sha.as_deref());
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &format_pg_text_array(&top_laws));
                case_buf.push(b'\t');
                push_copy_text(&mut case_buf, &format_pg_text_array(&top_titles));
                case_buf.push(b'\t');
                let _ = writeln!(&mut case_buf, "{cited_count}");

                Some((case_buf, cit_buf))
            })
            .collect()
    })
    .await
    .map_err(|e| AppError::Internal(format!("Parallel case parsing failed: {e}")))?;

    let mut copy_cases = pool
        .copy_in_raw(
            "COPY cases (case_id, path, court, court_group, court_group_label, year, month, decision_date, case_no, case_name, case_type, decision_type, summary, body_text, source_url, commit_sha, cited_laws, cited_law_titles, cited_count) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY cases start failed: {e}")))?;

    let mut pending = Vec::with_capacity(COPY_FLUSH_BYTES + 65536);
    for (case_bytes, _) in &parsed_pairs {
        pending.extend_from_slice(case_bytes);
        if pending.len() >= COPY_FLUSH_BYTES {
            copy_cases
                .send(pending.as_slice())
                .await
                .map_err(|e| AppError::Internal(format!("COPY cases send failed: {e}")))?;
            pending.clear();
        }
    }
    if !pending.is_empty() {
        copy_cases
            .send(pending.as_slice())
            .await
            .map_err(|e| AppError::Internal(format!("COPY cases final send failed: {e}")))?;
    }
    let cases_copied = copy_cases
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY cases finish failed: {e}")))?
        as i64;

    let mut copy_cits = pool
        .copy_in_raw(
            "COPY case_citations (case_id, law_path, file, article_num, citation_text, occurrences) FROM STDIN",
        )
        .await
        .map_err(|e| AppError::Internal(format!("COPY case_citations start failed: {e}")))?;

    pending.clear();
    for (_, cit_bytes) in parsed_pairs {
        if cit_bytes.is_empty() {
            continue;
        }
        pending.extend_from_slice(&cit_bytes);
        if pending.len() >= COPY_FLUSH_BYTES {
            copy_cits
                .send(pending.as_slice())
                .await
                .map_err(|e| AppError::Internal(format!("COPY case_citations send failed: {e}")))?;
            pending.clear();
        }
    }
    if !pending.is_empty() {
        copy_cits
            .send(pending.as_slice())
            .await
            .map_err(|e| {
                AppError::Internal(format!("COPY case_citations final send failed: {e}"))
            })?;
    }
    let cits_copied = copy_cits
        .finish()
        .await
        .map_err(|e| AppError::Internal(format!("COPY case_citations finish failed: {e}")))?
        as i64;

    Ok((cases_copied, cits_copied))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_pg_text_array() {
        assert_eq!(format_pg_text_array(&[]), "{}");
        assert_eq!(
            format_pg_text_array(&["act/1896/089".to_string(), "a\"b\\c\0".to_string()]),
            r#"{"act/1896/089","a\"b\\c"}"#
        );
    }
}
