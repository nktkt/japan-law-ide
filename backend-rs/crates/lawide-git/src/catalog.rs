//! Law catalog loader (`data/laws.json`, `data/paths.json`), curated featured laws,
//! TOC builder, validated article file reader, and `mishiko` upcoming/calendar engine.
//!
//! 1:1 Rust port of `backend/app/services/catalog.py` and `backend/app/routers/mishiko.py`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use lawide_models::{
    validate_article_file, validate_law_path, AppError, AppResult, ArticleMishikoResponse,
    KindCount, LawSummary, LawTocResponse, LawsResponse, MishikoCalendarDay, MishikoCalendarLaw,
    MishikoCalendarMonth, MishikoCalendarResponse, MishikoChangedFile, MishikoLawItem,
    MishikoSummary, MishikoUpcomingResponse, MonthlyMishikoMetric, RankedLawMetric, TocArticleItem,
    TocChapterItem,
};
use lru::LruCache;
use parking_lot::{Mutex, RwLock};
use rayon::prelude::*;
use regex::Regex;
use serde::Deserialize;

use crate::constants::{
    article_key_from_file, extract_leading_chapters, extract_quick_article_header, is_known_kind,
    is_skip_toc_name, jiten_place, kind_from_path, kind_label, kind_rank, safe_parse_int,
    year_and_number_from_path, FEATURED_LAW_SPECS, KIND_ORDER,
};
use crate::git_service::{GitService, MishikoIndex};

fn md_link_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[([^\]]+)\]\(([^)]+\.md)\)").unwrap())
}

fn md_heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(#{1,6})\s+(.+?)\s*$").unwrap())
}

fn readme_table_row_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\|\s*([^|]+?)\s*\|\s*\[([^\]]+)\]\(([^)]+\.md)\)\s*\|").unwrap())
}

fn iso_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(\d{4})-(\d{2})-(\d{2})$").unwrap())
}

/// Read up to `max_bytes` from the start of a file as lossy UTF-8.
fn read_file_head(path: &Path, max_bytes: usize) -> String {
    let Ok(mut f) = File::open(path) else {
        return String::new();
    };
    let mut buf = vec![0u8; max_bytes];
    let n = f.read(&mut buf).unwrap_or(0);
    buf.truncate(n);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Recursively collect relative paths (with `/` separators) of all `*.md` files under `dir`.
fn collect_md_files_recursive(base_dir: &Path, current_dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(current_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_md_files_recursive(base_dir, &path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            if let Ok(rel) = path.strip_prefix(base_dir) {
                let rel_str = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push(rel_str);
            }
        }
    }
}

/// Upper bound on markdown files listed for a single law's table of contents. The largest law
/// in the corpus has a few thousand files; anything beyond this is a container directory.
const MAX_TOC_MD_FILES: usize = 20_000;

/// Like [`collect_md_files_recursive`] but gives up (returning `false`) once more than `limit`
/// files have been found, so a request can never trigger a walk of the whole corpus.
fn collect_md_files_bounded(
    base_dir: &Path,
    current_dir: &Path,
    out: &mut Vec<String>,
    limit: usize,
) -> bool {
    let Ok(entries) = std::fs::read_dir(current_dir) else {
        return true;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !collect_md_files_bounded(base_dir, &path, out, limit) {
                return false;
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            if let Ok(rel) = path.strip_prefix(base_dir) {
                if out.len() >= limit {
                    return false;
                }
                let rel_str = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push(rel_str);
            }
        }
    }
    true
}

/// Catalog metadata entry shared with `lawide-parser`, `lawide-db`, and `lawide-ai`.
#[derive(Debug, Clone)]
pub struct CatalogEntry {
    pub law_path: String,
    pub title: String,
    pub law_num: String,
    pub kind: String,
    pub law_dir: PathBuf,
}

impl CatalogEntry {
    /// Collect all substantive `.md` relative file paths inside `law_dir`.
    pub fn list_md_files(&self) -> Vec<String> {
        let mut files = Vec::new();
        collect_md_files_recursive(&self.law_dir, &self.law_dir, &mut files);
        files.retain(|rf| {
            let base = Path::new(rf)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(rf);
            !is_skip_toc_name(base)
        });
        files.sort_by(|a, b| jiten_place(a).cmp(&jiten_place(b)).then_with(|| a.cmp(b)));
        files
    }

    /// Collect the set of all `.md` relative file paths inside `law_dir`.
    pub fn md_file_set(&self) -> HashSet<String> {
        let mut files = Vec::new();
        collect_md_files_recursive(&self.law_dir, &self.law_dir, &mut files);
        files.into_iter().collect()
    }
}

struct ReadmeMetadata {
    order: Vec<String>,
    file_to_label: HashMap<String, String>,
    file_to_chapter: HashMap<String, String>,
    chapters: Vec<TocChapterItem>,
}

/// High-level summary counts for the `mishiko` branch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MishikoBranchSummary {
    pub total_laws: usize,
    pub total_articles: usize,
}

// ---------------------------------------------------------------------------
// JSON Deserialization Shapes for data/paths.json and data/laws.json
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct PathsJsonFile {
    #[serde(default)]
    paths: HashMap<String, String>,
    #[serde(default)]
    law_ids: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct LawsJsonEntry {
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    law_id: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    num: Option<String>,
    #[serde(default)]
    versions: Option<serde_json::Value>,
    #[serde(default)]
    last_in_force: Option<String>,
}

// ---------------------------------------------------------------------------
// Internal Catalog State
// ---------------------------------------------------------------------------

#[derive(Default)]
struct CatalogData {
    loaded: bool,
    laws_by_path: HashMap<String, LawSummary>,
    laws_list: Vec<LawSummary>,
    parser_catalog: HashMap<String, CatalogEntry>,
    old_to_new_paths: HashMap<String, String>,
    known_all_paths: HashSet<String>,
    /// Directories that only group laws (`act`, `act/1947`, ...) and are not laws themselves.
    container_dirs: HashSet<String>,
    paths_history: HashMap<String, Vec<String>>,
    featured_paths: Vec<String>,
    loaded_head: Option<String>,
}

struct CatalogCaches {
    toc: LruCache<(String, String, String), LawTocResponse>,
    upcoming: Option<(String, String, Arc<Vec<MishikoLawItem>>)>,
}

impl CatalogCaches {
    fn new() -> Self {
        Self {
            toc: LruCache::new(NonZeroUsize::new(128).unwrap()),
            upcoming: None,
        }
    }

    fn clear(&mut self) {
        self.toc.clear();
        self.upcoming = None;
    }
}

// ---------------------------------------------------------------------------
// LawCatalog
// ---------------------------------------------------------------------------

/// Thread-safe in-memory Japanese law metadata catalog, TOC builder, historical path mapper,
/// and `mishiko` upcoming/calendar engine.
pub struct LawCatalog {
    repo_dir: PathBuf,
    git: Arc<GitService>,
    data: RwLock<CatalogData>,
    caches: Mutex<CatalogCaches>,
}

impl LawCatalog {
    /// Construct a new `LawCatalog` (call `reload()` or `ensure_loaded()` to populate,
    /// or use `LawCatalog::load(...)` to construct and load immediately).
    pub fn new(repo_dir: impl Into<PathBuf>, git: Arc<GitService>) -> Self {
        let raw = repo_dir.into();
        let resolved = std::fs::canonicalize(&raw).unwrap_or(raw);
        Self {
            repo_dir: resolved,
            git,
            data: RwLock::new(CatalogData::default()),
            caches: Mutex::new(CatalogCaches::new()),
        }
    }

    /// Construct a `LawCatalog` and eagerly load `data/paths.json`, `data/laws.json`,
    /// `data/day-laws.csv`, and the `mishiko` index.
    pub fn load(repo_dir: impl Into<PathBuf>, git: Arc<GitService>) -> Self {
        let catalog = Self::new(repo_dir, git);
        catalog.reload();
        catalog
    }

    pub fn repo_dir(&self) -> &Path {
        &self.repo_dir
    }

    pub fn git(&self) -> &Arc<GitService> {
        &self.git
    }

    pub fn ensure_loaded(&self) {
        if !self.data.read().loaded && self.repo_dir.exists() {
            self.reload();
        }
    }

    /// Load (or reload) catalog from `data/laws.json` + `data/paths.json` (with synthetic-repo fallbacks).
    pub fn reload(&self) {
        let mut next = CatalogData {
            loaded: true,
            ..Default::default()
        };

        if self.repo_dir.exists() {
            self.load_paths_json_into(&mut next);
            self.load_laws_json_into(&mut next);

            if next.laws_by_path.is_empty() {
                self.load_laws_csv_fallback_into(&mut next);
            }
            if next.laws_by_path.is_empty() {
                self.scan_repo_fallback_into(&mut next);
            }

            // Build CatalogEntry map for parser / DB / AI
            for (lp, summary) in &next.laws_by_path {
                next.parser_catalog.insert(
                    lp.clone(),
                    CatalogEntry {
                        law_path: lp.clone(),
                        title: summary.title.clone(),
                        law_num: summary.law_num.clone(),
                        kind: summary.kind.clone(),
                        law_dir: self.repo_dir.join(lp),
                    },
                );
            }

            // Warm day-laws.csv index & build mishiko index
            self.git.load_day_laws_index();
            let mishiko_idx = self.git.build_mishiko_index(
                |rel_p| Self::resolve_repo_rel_path_from(&next, rel_p),
                &next.old_to_new_paths,
            );

            for (lp, m_entry) in &mishiko_idx.by_law {
                if let Some(law) = next.laws_by_path.get_mut(lp) {
                    let count = m_entry.files.len() as i32;
                    law.has_mishiko = count > 0;
                    law.mishiko_article_count = count;
                }
            }

            let mut laws_list: Vec<LawSummary> = next.laws_by_path.values().cloned().collect();
            laws_list.sort_by(|a, b| {
                kind_rank(&a.kind)
                    .cmp(&kind_rank(&b.kind))
                    .then_with(|| Reverse(a.year.unwrap_or(0)).cmp(&Reverse(b.year.unwrap_or(0))))
                    .then_with(|| a.title.cmp(&b.title))
            });
            next.laws_list = laws_list;

            Self::resolve_featured_laws_into(&mut next);
            next.container_dirs = Self::container_dirs_of(&next.laws_by_path);
            next.loaded_head = self.git.get_head_sha("main");
        }

        *self.data.write() = next;
        self.caches.lock().clear();
    }

    fn load_paths_json_into(&self, data: &mut CatalogData) {
        let paths_file = self.repo_dir.join("data").join("paths.json");
        if !paths_file.is_file() {
            return;
        }
        let Ok(raw) = std::fs::read_to_string(&paths_file) else {
            return;
        };
        let Ok(parsed) = serde_json::from_str::<PathsJsonFile>(&raw) else {
            return;
        };

        for (old_name, new_path) in parsed.paths {
            let old_s = old_name.trim_matches('/').to_string();
            let new_s = new_path.trim_matches('/').to_string();
            if old_s.is_empty() || new_s.is_empty() {
                continue;
            }
            data.old_to_new_paths.insert(old_s.clone(), new_s.clone());
            data.known_all_paths.insert(new_s.clone());
            if old_s != new_s {
                let hist = data.paths_history.entry(new_s.clone()).or_default();
                if !hist.contains(&old_s) {
                    hist.push(old_s.clone());
                }
                if let Some(lid) = parsed.law_ids.get(&old_s) {
                    if !lid.is_empty() {
                        if !hist.contains(lid) {
                            hist.push(lid.clone());
                        }
                        data.old_to_new_paths
                            .entry(lid.clone())
                            .or_insert_with(|| new_s.clone());
                    }
                }
            }
        }
    }

    fn load_laws_json_into(&self, data: &mut CatalogData) {
        let laws_file = self.repo_dir.join("data").join("laws.json");
        if !laws_file.is_file() {
            return;
        }
        let Ok(raw) = std::fs::read_to_string(&laws_file) else {
            return;
        };
        let Ok(entries) = serde_json::from_str::<Vec<LawsJsonEntry>>(&raw) else {
            return;
        };

        for entry in entries {
            let slug = entry
                .slug
                .as_deref()
                .unwrap_or("")
                .trim_matches('/')
                .to_string();
            let law_id = entry.law_id.as_deref().unwrap_or("").trim().to_string();

            let law_path = data
                .old_to_new_paths
                .get(&slug)
                .or_else(|| data.old_to_new_paths.get(&law_id))
                .cloned();
            let Some(law_path) = law_path else {
                continue;
            };

            // Exclude expired laws whose folders have been removed from main tip
            if !self.repo_dir.join(&law_path).is_dir() {
                continue;
            }

            let kind = kind_from_path(&law_path);
            let k_label = kind_label(kind);
            let (year, number) = year_and_number_from_path(&law_path, kind);

            let hist = data.paths_history.entry(law_path.clone()).or_default();
            for cand in [&slug, &law_id] {
                if !cand.is_empty() && cand != &law_path && !hist.contains(cand) {
                    hist.push(cand.clone());
                }
            }

            let revision_count = entry
                .versions
                .as_ref()
                .and_then(|v| match v {
                    serde_json::Value::Number(n) => n.as_i64().map(|x| x as i32),
                    serde_json::Value::String(s) => safe_parse_int(s),
                    _ => None,
                })
                .unwrap_or(0);

            let latest_in_force = entry
                .last_in_force
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            let title = entry
                .title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&law_path)
                .to_string();

            let law_num = entry.num.as_deref().unwrap_or("").trim().to_string();

            data.laws_by_path.insert(
                law_path.clone(),
                LawSummary {
                    law_path,
                    kind: kind.to_string(),
                    kind_label: k_label.to_string(),
                    year,
                    number,
                    law_num,
                    title,
                    law_id,
                    has_mishiko: false,
                    mishiko_article_count: 0,
                    revision_count,
                    latest_in_force,
                },
            );
        }
    }

    fn load_laws_csv_fallback_into(&self, data: &mut CatalogData) {
        let csv_path = self.repo_dir.join("laws.csv");
        if !csv_path.is_file() {
            return;
        }
        let Ok(raw_bytes) = std::fs::read(&csv_path) else {
            return;
        };
        let slice = raw_bytes
            .strip_prefix(b"\xEF\xBB\xBF")
            .unwrap_or(&raw_bytes);

        let mut reader = csv::ReaderBuilder::new()
            .has_headers(true)
            .flexible(true)
            .from_reader(slice);
        let Ok(headers) = reader.headers().cloned() else {
            return;
        };

        let lower_fields: Vec<String> = headers
            .iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .collect();
        let has_path_col = lower_fields
            .iter()
            .any(|f| matches!(f.as_str(), "path" | "law_path" | "dir" | "directory"));
        if !has_path_col {
            return;
        }

        for rec in reader.records().flatten() {
            let mut row: HashMap<&str, &str> = HashMap::new();
            for (k, v) in lower_fields.iter().zip(rec.iter()) {
                row.insert(k.as_str(), v.trim());
            }
            let law_path = row
                .get("path")
                .or_else(|| row.get("law_path"))
                .or_else(|| row.get("dir"))
                .or_else(|| row.get("directory"))
                .copied()
                .unwrap_or("")
                .trim_matches('/')
                .to_string();
            if law_path.is_empty() {
                continue;
            }
            let raw_kind = row.get("kind").copied().unwrap_or("");
            let kind = if !raw_kind.is_empty() && is_known_kind(raw_kind) {
                raw_kind.to_string()
            } else {
                kind_from_path(&law_path).to_string()
            };
            let (p_year, p_num) = year_and_number_from_path(&law_path, &kind);
            let year = row
                .get("year")
                .and_then(|s| safe_parse_int(s))
                .or(p_year);
            let number = row
                .get("number")
                .copied()
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or(p_num);
            let revision_count = row
                .get("revisions")
                .or_else(|| row.get("revision_count"))
                .and_then(|s| safe_parse_int(s))
                .unwrap_or(0);
            let latest_in_force = row
                .get("latest_in_force")
                .or_else(|| row.get("in_force"))
                .copied()
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            data.laws_by_path.insert(
                law_path.clone(),
                LawSummary {
                    law_path: law_path.clone(),
                    kind_label: kind_label(&kind).to_string(),
                    kind,
                    year,
                    number,
                    law_num: row.get("law_num").copied().unwrap_or("").to_string(),
                    title: row
                        .get("title")
                        .copied()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&law_path)
                        .to_string(),
                    law_id: row.get("law_id").copied().unwrap_or("").to_string(),
                    has_mishiko: false,
                    mishiko_article_count: 0,
                    revision_count,
                    latest_in_force,
                },
            );
        }
    }

    fn scan_repo_fallback_into(&self, data: &mut CatalogData) {
        for &kind in KIND_ORDER {
            let kind_dir = self.repo_dir.join(kind);
            if !kind_dir.is_dir() {
                continue;
            }
            let mut md_files = Vec::new();
            collect_md_files_recursive(&self.repo_dir, &kind_dir, &mut md_files);
            let mut seen_dirs = HashSet::new();

            for rel_md in md_files {
                let p = Path::new(&rel_md);
                let file_name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if !file_name.starts_with("art-") && file_name != "main.md" {
                    continue;
                }
                let Some(parent) = p.parent() else {
                    continue;
                };
                if parent
                    .components()
                    .any(|c| c.as_os_str().to_string_lossy() == "suppl")
                {
                    continue;
                }
                let rel_law = parent
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                if !seen_dirs.insert(rel_law.clone()) {
                    continue;
                }

                let (year, number) = year_and_number_from_path(&rel_law, kind);
                let mut title = rel_law.clone();
                let readme = self.repo_dir.join(&rel_law).join("README.md");
                if readme.is_file() {
                    let head = read_file_head(&readme, 1024);
                    for ln in head.lines().take(5) {
                        if let Some(hm) = md_heading_re().captures(ln.trim()) {
                            title = hm[2].trim().to_string();
                            break;
                        }
                    }
                }
                data.laws_by_path.insert(
                    rel_law.clone(),
                    LawSummary {
                        law_path: rel_law,
                        kind: kind.to_string(),
                        kind_label: kind_label(kind).to_string(),
                        year,
                        number,
                        title,
                        ..Default::default()
                    },
                );
            }
        }
    }

    fn resolve_featured_laws_into(data: &mut CatalogData) {
        let mut by_title: HashMap<&str, Vec<&LawSummary>> = HashMap::new();
        for law in data.laws_by_path.values() {
            by_title.entry(law.title.as_str()).or_default().push(law);
        }

        let mut featured = Vec::new();
        let mut seen = HashSet::new();

        for &(_display, titles, path_hints) in FEATURED_LAW_SPECS {
            let mut chosen: Option<String> = None;
            for &hint in path_hints {
                if data.laws_by_path.contains_key(hint) {
                    chosen = Some(hint.to_string());
                    break;
                }
            }
            if chosen.is_none() {
                for &t in titles {
                    if let Some(cands) = by_title.get(t) {
                        let mut sorted = cands.clone();
                        sorted.sort_by_key(|c| {
                            (
                                if c.kind == "constitution" || c.kind == "act" {
                                    0
                                } else {
                                    1
                                },
                                c.year.unwrap_or(9999),
                            )
                        });
                        if let Some(first) = sorted.first() {
                            chosen = Some(first.law_path.clone());
                            break;
                        }
                    }
                }
            }
            if let Some(lp) = chosen {
                if seen.insert(lp.clone()) {
                    featured.push(lp);
                }
            }
        }
        data.featured_paths = featured;
    }

    fn resolve_repo_rel_path_from(data: &CatalogData, rel_path: &str) -> Option<(String, String)> {
        let norm = rel_path.trim_matches('/');
        if norm.is_empty() || !norm.contains('/') {
            return None;
        }
        let parts: Vec<&str> = norm.split('/').collect();
        let max_depth = (parts.len() - 1).min(6);
        for depth in (1..=max_depth).rev() {
            let candidate = parts[..depth].join("/");
            if data.laws_by_path.contains_key(&candidate)
                || data.known_all_paths.contains(&candidate)
            {
                return Some((candidate, parts[depth..].join("/")));
            }
        }

        // Fallback heuristic for brand-new laws on mishiko not yet in main paths.json
        if !is_known_kind(parts[0]) {
            return None;
        }
        for (idx, &seg) in parts.iter().enumerate() {
            if matches!(
                seg,
                "suppl"
                    | "appdx"
                    | "main-appdx"
                    | "main.md"
                    | "preamble.md"
                    | "enact.md"
                    | "README.md"
                    | "title.md"
                    | "toc.md"
            ) || seg.starts_with("art-")
            {
                if idx >= 2 {
                    return Some((parts[..idx].join("/"), parts[idx..].join("/")));
                }
                break;
            }
        }
        None
    }

    // -----------------------------------------------------------------------
    // Public Catalog Query Methods
    // -----------------------------------------------------------------------

    pub fn total_laws(&self) -> usize {
        self.ensure_loaded();
        self.data.read().laws_by_path.len()
    }

    pub fn resolve_repo_rel_path(&self, rel_path: &str) -> Option<(String, String)> {
        self.ensure_loaded();
        Self::resolve_repo_rel_path_from(&self.data.read(), rel_path)
    }

    /// Every proper ancestor directory of a catalogued law that is not itself a law.
    fn container_dirs_of(laws_by_path: &HashMap<String, LawSummary>) -> HashSet<String> {
        let mut dirs = HashSet::new();
        for law_path in laws_by_path.keys() {
            let mut cur = law_path.as_str();
            while let Some((parent, _)) = cur.rsplit_once('/') {
                if !dirs.insert(parent.to_string()) {
                    break;
                }
                cur = parent;
            }
        }
        dirs.retain(|d| !laws_by_path.contains_key(d));
        dirs
    }

    /// `true` when `law_path` is a grouping directory (`act`, `act/1947`, a ministry folder,
    /// ...) rather than a law. Treating one as a law would make TOC / history / analysis
    /// requests walk tens or hundreds of thousands of files.
    pub fn is_law_container(&self, law_path: &str) -> bool {
        self.ensure_loaded();
        self.data.read().container_dirs.contains(law_path)
    }

    pub fn get_law(&self, law_path: &str) -> Option<LawSummary> {
        self.ensure_loaded();
        self.data.read().laws_by_path.get(law_path).cloned()
    }

    pub fn all_laws(&self) -> Vec<LawSummary> {
        self.ensure_loaded();
        self.data.read().laws_list.clone()
    }

    pub fn laws_by_path_snapshot(&self) -> HashMap<String, LawSummary> {
        self.ensure_loaded();
        self.data.read().laws_by_path.clone()
    }

    pub fn get_historical_paths(&self, law_path: &str) -> Vec<String> {
        self.ensure_loaded();
        self.data
            .read()
            .paths_history
            .get(law_path)
            .cloned()
            .unwrap_or_default()
    }

    pub fn old_to_new_paths(&self) -> HashMap<String, String> {
        self.ensure_loaded();
        self.data.read().old_to_new_paths.clone()
    }

    /// Return catalog entries map (`law_path -> CatalogEntry`) for `lawide-parser`, `lawide-db`, and `lawide-ai`.
    pub fn catalog_entries_map(&self) -> HashMap<String, CatalogEntry> {
        self.ensure_loaded();
        self.data.read().parser_catalog.clone()
    }

    /// Validate and read an article markdown file from `main` working tree using strict security checks.
    pub fn read_article_file(&self, law_path: &str, file: &str) -> AppResult<String> {
        let (_norm_law, law_dir) = validate_law_path(law_path, &self.repo_dir, true)?;
        let (_norm_file, file_path) = validate_article_file(&law_dir, file, true)?;
        let bytes = std::fs::read(&file_path)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Query laws with exact Python parity (`featured`, `q`, `kind`, `has_mishiko`, preserved category counts).
    pub fn list_laws(
        &self,
        q: &str,
        kind: &str,
        has_mishiko: bool,
        featured: bool,
        limit: usize,
        offset: usize,
    ) -> LawsResponse {
        self.ensure_loaded();
        let data = self.data.read();
        let q_norm = q.trim().to_lowercase();
        let kind_trim = kind.trim();

        let matches_q = |law: &LawSummary| -> bool {
            if q_norm.is_empty() {
                return true;
            }
            law.title.to_lowercase().contains(&q_norm)
                || law.law_num.to_lowercase().contains(&q_norm)
                || law.law_path.to_lowercase().contains(&q_norm)
                || (!law.law_id.is_empty() && law.law_id.to_lowercase().contains(&q_norm))
        };

        let base_items: Vec<&LawSummary> = if featured {
            data.featured_paths
                .iter()
                .filter_map(|lp| data.laws_by_path.get(lp))
                .filter(|l| matches_q(l))
                .filter(|l| kind_trim.is_empty() || l.kind == kind_trim)
                .filter(|l| !has_mishiko || l.has_mishiko)
                .collect()
        } else {
            data.laws_list
                .iter()
                .filter(|l| matches_q(l))
                .filter(|l| !has_mishiko || l.has_mishiko)
                .collect()
        };

        // Preserve category counts across all kinds when `kind` filters a non-featured listing
        let mut counts_by_kind: HashMap<&str, i64> = HashMap::new();
        for l in &base_items {
            *counts_by_kind.entry(l.kind.as_str()).or_insert(0) += 1;
        }

        let mut kinds_list = Vec::new();
        for &k in KIND_ORDER {
            if let Some(&cnt) = counts_by_kind.get(k) {
                if cnt > 0 {
                    kinds_list.push(KindCount {
                        kind: k.to_string(),
                        label: kind_label(k).to_string(),
                        count: cnt,
                    });
                }
            }
        }
        for (&k, &cnt) in &counts_by_kind {
            if !KIND_ORDER.contains(&k) && cnt > 0 {
                kinds_list.push(KindCount {
                    kind: k.to_string(),
                    label: kind_label(k).to_string(),
                    count: cnt,
                });
            }
        }

        let mut filtered: Vec<&LawSummary> = if !kind_trim.is_empty() && !featured {
            base_items
                .into_iter()
                .filter(|l| l.kind == kind_trim)
                .collect()
        } else {
            base_items
        };

        if !q_norm.is_empty() && !featured {
            fn rank_of<'a>(l: &'a LawSummary, q_norm: &str) -> (u8, u8, usize, &'a str) {
                let tl = l.title.to_lowercase();
                let match_rank = if tl == q_norm {
                    0u8
                } else if tl.starts_with(q_norm) {
                    1
                } else if tl.contains(q_norm) {
                    2
                } else {
                    3
                };
                let kind_prio = if l.kind == "constitution" || l.kind == "act" {
                    0u8
                } else {
                    1
                };
                (match_rank, kind_prio, l.title.chars().count(), l.title.as_str())
            }
            filtered.sort_by(|a, b| rank_of(a, &q_norm).cmp(&rank_of(b, &q_norm)));
        }

        let total = filtered.len() as i64;
        let start = offset.min(filtered.len());
        let end = start.saturating_add(limit).min(filtered.len());
        let items: Vec<LawSummary> = filtered[start..end].iter().map(|&l| l.clone()).collect();

        LawsResponse {
            total,
            kinds: kinds_list,
            items,
        }
    }

    // -----------------------------------------------------------------------
    // Law TOC Builder (README / order.txt / jiten_place / LRU-cached)
    // -----------------------------------------------------------------------

    fn parse_readme_metadata(law_dir: &Path) -> ReadmeMetadata {
        let mut readme_order = Vec::new();
        let mut file_to_label: HashMap<String, String> = HashMap::new();
        let mut file_to_chapter: HashMap<String, String> = HashMap::new();
        let mut chapters_ordered: Vec<TocChapterItem> = Vec::new();
        let mut chapter_idx_map: HashMap<String, usize> = HashMap::new();

        let toc_file = ["README.md", "index.md"]
            .iter()
            .map(|c| law_dir.join(c))
            .find(|p| p.is_file());
        let Some(toc_file) = toc_file else {
            return ReadmeMetadata {
                order: readme_order,
                file_to_label,
                file_to_chapter,
                chapters: chapters_ordered,
            };
        };

        let Ok(raw_bytes) = std::fs::read(&toc_file) else {
            return ReadmeMetadata {
                order: readme_order,
                file_to_label,
                file_to_chapter,
                chapters: chapters_ordered,
            };
        };
        let content = String::from_utf8_lossy(&raw_bytes);
        let mut current_chapter = String::new();

        for line in content.lines() {
            let s = line.trim();
            if s.is_empty() {
                continue;
            }

            // Real japan-law README table: `| 第一条 | [art-001.md](art-001.md) | 0 |  |`
            if let Some(tm) = readme_table_row_re().captures(s) {
                let label = tm[1].trim().to_string();
                let target = tm[3].trim().trim_start_matches("./").to_string();
                if target.ends_with(".md") && !target.starts_with("http") {
                    if !file_to_label.contains_key(&target) {
                        readme_order.push(target.clone());
                    }
                    file_to_label.insert(target, label);
                }
                continue;
            }

            if let Some(hm) = md_heading_re().captures(s) {
                if hm[1].len() >= 2 {
                    current_chapter = hm[2].trim().to_string();
                }
                continue;
            }

            if let Some(lm) = md_link_re().captures(s) {
                let link_label = lm[1].trim().to_string();
                let link_target = lm[2].trim().trim_start_matches("./").to_string();
                if link_target.ends_with(".md") && !link_target.starts_with("http") {
                    if !file_to_label.contains_key(&link_target) {
                        readme_order.push(link_target.clone());
                    }
                    file_to_label.insert(link_target.clone(), link_label);
                    if !current_chapter.is_empty() {
                        file_to_chapter.insert(link_target.clone(), current_chapter.clone());
                        let ch_idx = if let Some(&idx) = chapter_idx_map.get(&current_chapter) {
                            idx
                        } else {
                            let idx = chapters_ordered.len();
                            chapters_ordered.push(TocChapterItem {
                                title: current_chapter.clone(),
                                articles: Vec::new(),
                            });
                            chapter_idx_map.insert(current_chapter.clone(), idx);
                            idx
                        };
                        if !chapters_ordered[ch_idx].articles.contains(&link_target) {
                            chapters_ordered[ch_idx].articles.push(link_target);
                        }
                    }
                }
            }
        }

        ReadmeMetadata {
            order: readme_order,
            file_to_label,
            file_to_chapter,
            chapters: chapters_ordered,
        }
    }

    /// Build (and LRU-cache) full `LawTocResponse` for a law directory.
    ///
    /// Pass `mishiko_files = None` and `mishiko_next_date = None` to automatically pull
    /// from the catalog's `MishikoIndex`, or supply explicit overrides.
    pub fn get_law_toc(
        &self,
        law_path: &str,
        definitions_count: i64,
        mishiko_files: Option<&[String]>,
        mishiko_next_date: Option<&str>,
    ) -> AppResult<LawTocResponse> {
        self.ensure_loaded();
        let (norm_law_path, law_dir) = validate_law_path(law_path, &self.repo_dir, true)?;
        if self.is_law_container(&norm_law_path) {
            return Err(AppError::NotFound(format!("Law not found: {norm_law_path}")));
        }

        let main_head = self.git.get_head_sha("main").unwrap_or_default();
        let mishiko_head = self.git.get_head_sha("mishiko").unwrap_or_default();
        let cache_key = (norm_law_path.clone(), main_head, mishiko_head);

        let use_default_mishiko = mishiko_files.is_none() && mishiko_next_date.is_none();
        if use_default_mishiko {
            if let Some(mut cached) = self.caches.lock().toc.get(&cache_key).cloned() {
                cached.definitions_count = definitions_count;
                return Ok(cached);
            }
        }

        let law = self.get_law(&norm_law_path).unwrap_or_else(|| {
            let kind = kind_from_path(&norm_law_path);
            let (year, number) = year_and_number_from_path(&norm_law_path, kind);
            LawSummary {
                law_path: norm_law_path.clone(),
                kind: kind.to_string(),
                kind_label: kind_label(kind).to_string(),
                year,
                number,
                title: norm_law_path.clone(),
                ..Default::default()
            }
        });

        let (mishiko_files_set, resolved_next_date): (HashSet<String>, Option<String>) =
            if let Some(explicit_files) = mishiko_files {
                (
                    explicit_files.iter().cloned().collect(),
                    mishiko_next_date.map(str::to_string),
                )
            } else {
                let mishiko_idx = self.get_mishiko_index();
                if let Some(m_law) = mishiko_idx.by_law.get(&norm_law_path) {
                    (
                        m_law.files.keys().cloned().collect(),
                        mishiko_next_date
                            .map(str::to_string)
                            .or_else(|| m_law.earliest_in_force.clone()),
                    )
                } else {
                    (HashSet::new(), mishiko_next_date.map(str::to_string))
                }
            };

        let ReadmeMetadata {
            order: readme_order,
            file_to_label,
            file_to_chapter: readme_file_to_ch,
            chapters: readme_chapters,
        } = Self::parse_readme_metadata(&law_dir);

        // Respect explicit order.txt if present (153 laws), else README order / jiten_place
        let mut explicit_rank: HashMap<String, usize> = HashMap::new();
        let order_txt = law_dir.join("order.txt");
        if order_txt.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&order_txt) {
                for (i, tok) in raw.split_whitespace().enumerate() {
                    explicit_rank.insert(tok.trim().to_string(), i);
                }
            }
        } else if !readme_order.is_empty() {
            for (i, name) in readme_order.into_iter().enumerate() {
                explicit_rank.insert(name, i);
            }
        }

        // Collect all substantive markdown files on disk
        let mut rel_files = Vec::new();
        if !collect_md_files_bounded(&law_dir, &law_dir, &mut rel_files, MAX_TOC_MD_FILES) {
            return Err(AppError::BadRequest(format!(
                "Not a single law directory (more than {MAX_TOC_MD_FILES} files): {norm_law_path}"
            )));
        }
        rel_files.retain(|rf| {
            let base = Path::new(rf)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(rf);
            !is_skip_toc_name(base)
        });

        let fallback_rank = explicit_rank.len() + 1;
        rel_files.sort_by(|a, b| {
            let ra = explicit_rank.get(a).copied().unwrap_or(fallback_rank);
            let rb = explicit_rank.get(b).copied().unwrap_or(fallback_rank);
            ra.cmp(&rb)
                .then_with(|| jiten_place(a).cmp(&jiten_place(b)))
                .then_with(|| a.cmp(b))
        });

        let mut items = Vec::with_capacity(rel_files.len());
        let mut current_chapter = String::new();

        for rel_file in rel_files {
            let md_path = law_dir.join(&rel_file);
            let base_name = Path::new(&rel_file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&rel_file);
            let section_type = if rel_file.starts_with("suppl/") {
                "suppl"
            } else if rel_file.starts_with("appdx/") || rel_file.starts_with("main-appdx/") {
                "appdx"
            } else if base_name.starts_with("art-") || rel_file == "main.md" {
                "main"
            } else {
                "other"
            };

            // Read ~3KB (~1000 Japanese UTF-8 chars, matching Python's 900-char read)
            let head_text = read_file_head(&md_path, 3072);

            let chapter = if section_type == "main" {
                let leading_chs = extract_leading_chapters(&head_text);
                if !leading_chs.is_empty() {
                    current_chapter = leading_chs.join(" / ");
                }
                readme_file_to_ch
                    .get(&rel_file)
                    .cloned()
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        if current_chapter.is_empty() {
                            None
                        } else {
                            Some(current_chapter.clone())
                        }
                    })
                    .unwrap_or_else(|| "本則".to_string())
            } else if section_type == "suppl" {
                "附則".to_string()
            } else if section_type == "appdx" {
                "別表・様式".to_string()
            } else {
                readme_file_to_ch
                    .get(&rel_file)
                    .cloned()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "前文・その他".to_string())
            };

            let (quick_num, caption) = extract_quick_article_header(&head_text, &rel_file);
            let article_num = file_to_label
                .get(&rel_file)
                .cloned()
                .filter(|s| !s.is_empty())
                .unwrap_or(quick_num);

            let has_mishiko = mishiko_files_set.contains(&rel_file);
            let article_key = article_key_from_file(&rel_file);

            items.push(TocArticleItem {
                file: rel_file,
                section_type: section_type.to_string(),
                article_num,
                article_key,
                caption,
                chapter,
                has_mishiko,
            });
        }

        // Build chapter tree preserving official article order
        let mut chapters: Vec<TocChapterItem> = Vec::new();
        if !readme_chapters.is_empty() {
            let valid_files: HashSet<&str> = items.iter().map(|a| a.file.as_str()).collect();
            let mut assigned: HashSet<String> = HashSet::new();
            for ch in readme_chapters {
                let arts: Vec<String> = ch
                    .articles
                    .into_iter()
                    .filter(|f| valid_files.contains(f.as_str()))
                    .collect();
                if !arts.is_empty() {
                    for f in &arts {
                        assigned.insert(f.clone());
                    }
                    chapters.push(TocChapterItem {
                        title: ch.title,
                        articles: arts,
                    });
                }
            }
            let mut rem_order: Vec<String> = Vec::new();
            let mut rem_map: HashMap<String, Vec<String>> = HashMap::new();
            for art in &items {
                if !assigned.contains(&art.file) {
                    let ch_title = if art.chapter.is_empty() {
                        "その他".to_string()
                    } else {
                        art.chapter.clone()
                    };
                    if !rem_map.contains_key(&ch_title) {
                        rem_order.push(ch_title.clone());
                    }
                    rem_map
                        .entry(ch_title)
                        .or_default()
                        .push(art.file.clone());
                }
            }
            for title in rem_order {
                if let Some(arts) = rem_map.remove(&title) {
                    chapters.push(TocChapterItem { title, articles: arts });
                }
            }
        } else {
            let mut grp_order: Vec<String> = Vec::new();
            let mut grp_map: HashMap<String, Vec<String>> = HashMap::new();
            for art in &items {
                let ch_title = if art.chapter.is_empty() {
                    "本則".to_string()
                } else {
                    art.chapter.clone()
                };
                if !grp_map.contains_key(&ch_title) {
                    grp_order.push(ch_title.clone());
                }
                grp_map
                    .entry(ch_title)
                    .or_default()
                    .push(art.file.clone());
            }
            for title in grp_order {
                if let Some(arts) = grp_map.remove(&title) {
                    chapters.push(TocChapterItem { title, articles: arts });
                }
            }
        }

        let mut mishiko_files_sorted: Vec<String> = mishiko_files_set.into_iter().collect();
        mishiko_files_sorted
            .sort_by(|a, b| jiten_place(a).cmp(&jiten_place(b)).then_with(|| a.cmp(b)));

        let response = LawTocResponse {
            law,
            articles: items,
            chapters,
            definitions_count,
            mishiko_files: mishiko_files_sorted,
            mishiko_next_date: resolved_next_date,
        };

        if use_default_mishiko {
            self.caches.lock().toc.put(cache_key, response.clone());
        }

        Ok(response)
    }

    // -----------------------------------------------------------------------
    // Mishiko Upcoming, Calendar & Article Diff Engine
    // -----------------------------------------------------------------------

    /// Return cached `Arc<MishikoIndex>` (707 laws / ~9,548 articles, <1.5s cold, <1ms warm).
    pub fn get_mishiko_index(&self) -> Arc<MishikoIndex> {
        self.ensure_loaded();
        let data = self.data.read();
        self.git.build_mishiko_index(
            |rel_p| Self::resolve_repo_rel_path_from(&data, rel_p),
            &data.old_to_new_paths,
        )
    }

    pub fn get_mishiko_summary(&self) -> MishikoBranchSummary {
        let idx = self.get_mishiko_index();
        MishikoBranchSummary {
            total_laws: idx.total_laws,
            total_articles: idx.total_articles,
        }
    }

    pub fn get_mishiko_summary_for_file(
        &self,
        law_path: &str,
        file_name: &str,
    ) -> Option<MishikoSummary> {
        let idx = self.get_mishiko_index();
        self.git
            .get_mishiko_summary_for_file(law_path, file_name, &idx)
    }

    /// Validated `GET /api/article/mishiko` response including structured diff.
    pub fn get_article_mishiko(
        &self,
        law_path: &str,
        file: &str,
    ) -> AppResult<ArticleMishikoResponse> {
        self.ensure_loaded();
        let (norm_law, law_dir) = validate_law_path(law_path, &self.repo_dir, false)?;
        let (norm_file, _) = validate_article_file(&law_dir, file, false)?;
        let idx = self.get_mishiko_index();
        Ok(self.git.get_article_mishiko(&norm_law, &norm_file, &idx))
    }

    fn build_upcoming_items(&self) -> Arc<Vec<MishikoLawItem>> {
        let mishiko_idx = self.get_mishiko_index();
        {
            let caches = self.caches.lock();
            if let Some((ref mh, ref msh, ref items)) = caches.upcoming {
                if *mh == mishiko_idx.main_head && *msh == mishiko_idx.mishiko_head {
                    return Arc::clone(items);
                }
            }
        }

        let mishiko_ref = self.git.get_mishiko_ref();

        // Batch-read all newly added files on mishiko in a single git cat-file --batch call
        let added_rel_paths: Vec<String> = mishiko_idx
            .by_law
            .values()
            .flat_map(|entry| entry.files.values())
            .filter(|ch| ch.status == "A")
            .map(|ch| ch.repo_rel_path.clone())
            .collect();

        let added_headers: HashMap<String, String> = match (&mishiko_ref, added_rel_paths.is_empty())
        {
            (Some(m_ref), false) => self.git.read_files_at_ref_batch(m_ref, &added_rel_paths, 2048),
            _ => HashMap::new(),
        };

        let data = self.data.read();
        let entries_vec: Vec<(&String, &crate::git_service::MishikoLawEntry)> =
            mishiko_idx.by_law.iter().collect();

        let mut items: Vec<MishikoLawItem> = entries_vec
            .into_par_iter()
            .map(|(law_path, entry)| {
                let (law_title, law_num, k_label) =
                    if let Some(law) = data.laws_by_path.get(law_path) {
                        (
                            law.title.clone(),
                            law.law_num.clone(),
                            law.kind_label.clone(),
                        )
                    } else {
                        let first_seg = law_path.split('/').next().unwrap_or("other");
                        (
                            law_path.clone(),
                            String::new(),
                            kind_label(first_seg).to_string(),
                        )
                    };

                let mut sorted_files: Vec<(&String, &crate::git_service::MishikoFileChange)> =
                    entry.files.iter().collect();
                sorted_files.sort_by_key(|(a, _)| *a);

                let mut changed_files = Vec::with_capacity(sorted_files.len());
                for (rel_file, ch) in sorted_files {
                    let head_text = if ch.status != "A" {
                        let disk_path = self.repo_dir.join(law_path).join(rel_file);
                        if disk_path.is_file() {
                            read_file_head(&disk_path, 2048)
                        } else {
                            String::new()
                        }
                    } else {
                        added_headers
                            .get(&ch.repo_rel_path)
                            .cloned()
                            .unwrap_or_default()
                    };

                    let (article_num, caption) = if !head_text.is_empty() {
                        extract_quick_article_header(&head_text, rel_file)
                    } else {
                        let stem = Path::new(rel_file)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(rel_file)
                            .to_string();
                        (stem, String::new())
                    };

                    changed_files.push(MishikoChangedFile {
                        file: rel_file.clone(),
                        status: ch.status.clone(),
                        article_num,
                        caption,
                    });
                }

                MishikoLawItem {
                    law_path: law_path.clone(),
                    law_title,
                    law_num,
                    kind_label: k_label,
                    in_force_date: entry.earliest_in_force.clone(),
                    date_note: entry.date_note.clone(),
                    amending_law: entry.amending_law.clone(),
                    changed_files,
                }
            })
            .collect();

        // Sort soonest scheduled in_force_date first; entries without concrete date at bottom
        fn upcoming_sort_key(x: &MishikoLawItem) -> (u8, &str, &str) {
            let has_date = if x.in_force_date.is_some() { 0u8 } else { 1u8 };
            let date_str = x.in_force_date.as_deref().unwrap_or("9999-99-99");
            (has_date, date_str, x.law_title.as_str())
        }
        items.sort_by(|a, b| upcoming_sort_key(a).cmp(&upcoming_sort_key(b)));

        let arc_items = Arc::new(items);
        self.caches.lock().upcoming = Some((
            mishiko_idx.main_head.clone(),
            mishiko_idx.mishiko_head.clone(),
            Arc::clone(&arc_items),
        ));
        arc_items
    }

    /// Return filtered `MishikoUpcomingResponse` matching `GET /api/mishiko/upcoming`.
    pub fn get_mishiko_upcoming(&self, q: &str, limit: usize) -> MishikoUpcomingResponse {
        self.ensure_loaded();
        let all_items = self.build_upcoming_items();
        let q_norm = q.trim().to_lowercase();

        let filtered: Vec<&MishikoLawItem> = if q_norm.is_empty() {
            all_items.iter().collect()
        } else {
            all_items
                .iter()
                .filter(|it| {
                    it.law_title.to_lowercase().contains(&q_norm)
                        || it.law_num.to_lowercase().contains(&q_norm)
                        || it.law_path.to_lowercase().contains(&q_norm)
                        || it
                            .amending_law
                            .as_deref()
                            .map(|s| s.to_lowercase().contains(&q_norm))
                            .unwrap_or(false)
                        || it
                            .date_note
                            .as_deref()
                            .map(|s| s.to_lowercase().contains(&q_norm))
                            .unwrap_or(false)
                })
                .collect()
        };

        let total_laws = filtered.len() as i64;
        let total_articles: i64 = filtered
            .iter()
            .map(|it| it.changed_files.len() as i64)
            .sum();
        let items: Vec<MishikoLawItem> = filtered
            .into_iter()
            .take(limit)
            .cloned()
            .collect();

        MishikoUpcomingResponse {
            total_laws,
            total_articles,
            items,
        }
    }

    fn pick_sample_file(changed_files: &[MishikoChangedFile]) -> Option<String> {
        if changed_files.is_empty() {
            return None;
        }
        for ch in changed_files {
            let name = Path::new(&ch.file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&ch.file);
            if name.starts_with("art-") && !ch.file.starts_with("suppl/") {
                return Some(ch.file.clone());
            }
        }
        for ch in changed_files {
            if ch.file == "main.md" {
                return Some(ch.file.clone());
            }
        }
        Some(changed_files[0].file.clone())
    }

    /// Group all upcoming `mishiko` changes by `YYYY-MM` and `YYYY-MM-DD` matching `GET /api/mishiko/calendar`.
    pub fn get_mishiko_calendar(
        &self,
        year: Option<i32>,
        month: Option<i32>,
    ) -> MishikoCalendarResponse {
        self.ensure_loaded();
        let all_items = self.build_upcoming_items();

        let mut by_month_day: BTreeMap<(i32, i32), BTreeMap<String, Vec<MishikoCalendarLaw>>> =
            BTreeMap::new();
        let mut undated_count = 0i64;

        for it in all_items.iter() {
            let raw_date = it.in_force_date.as_deref().unwrap_or("").trim();
            let Some(cap) = iso_date_re().captures(raw_date) else {
                undated_count += 1;
                continue;
            };
            let y: i32 = cap[1].parse().unwrap_or(0);
            let mo: i32 = cap[2].parse().unwrap_or(0);
            if let Some(filter_y) = year {
                if y != filter_y {
                    continue;
                }
            }
            if let Some(filter_m) = month {
                if mo != filter_m {
                    continue;
                }
            }
            let cal_law = MishikoCalendarLaw {
                law_path: it.law_path.clone(),
                law_title: it.law_title.clone(),
                law_num: it.law_num.clone(),
                kind_label: it.kind_label.clone(),
                amending_law: it.amending_law.clone(),
                date_note: it.date_note.clone(),
                article_count: it.changed_files.len() as i64,
                sample_file: Self::pick_sample_file(&it.changed_files),
            };
            by_month_day
                .entry((y, mo))
                .or_default()
                .entry(raw_date.to_string())
                .or_default()
                .push(cal_law);
        }

        let mut months = Vec::with_capacity(by_month_day.len());
        for ((y, mo), day_map) in by_month_day {
            let mut days = Vec::with_capacity(day_map.len());
            let mut month_laws = 0i64;
            let mut month_articles = 0i64;

            for (date_str, mut day_laws) in day_map {
                day_laws.sort_by(|a, b| {
                    b.article_count
                        .cmp(&a.article_count)
                        .then_with(|| a.law_title.cmp(&b.law_title))
                });
                let d_law_count = day_laws.len() as i64;
                let d_art_count: i64 = day_laws.iter().map(|l| l.article_count).sum();
                days.push(MishikoCalendarDay {
                    date: date_str,
                    law_count: d_law_count,
                    article_count: d_art_count,
                    laws: day_laws,
                });
                month_laws += d_law_count;
                month_articles += d_art_count;
            }

            months.push(MishikoCalendarMonth {
                ym: format!("{y:04}-{mo:02}"),
                year: y,
                month: mo,
                law_count: month_laws,
                article_count: month_articles,
                days,
            });
        }

        let (total_laws, total_articles, out_undated) = if year.is_none() && month.is_none() {
            let total_l = all_items.len() as i64;
            let total_a: i64 = all_items
                .iter()
                .map(|it| it.changed_files.len() as i64)
                .sum();
            (total_l, total_a, undated_count)
        } else {
            let total_l: i64 = months.iter().map(|m| m.law_count).sum();
            let total_a: i64 = months.iter().map(|m| m.article_count).sum();
            (total_l, total_a, 0)
        };

        MishikoCalendarResponse {
            total_laws,
            total_articles,
            undated_count: out_undated,
            months,
        }
    }

    /// Convenience helper returning monthly mishiko counts for Analytics Overview.
    pub fn mishiko_monthly_metrics(&self) -> Vec<MonthlyMishikoMetric> {
        let cal = self.get_mishiko_calendar(None, None);
        cal.months
            .into_iter()
            .map(|m| MonthlyMishikoMetric {
                ym: m.ym,
                year: m.year,
                month: m.month,
                law_count: m.law_count,
                article_count: m.article_count,
            })
            .collect()
    }

    /// Convenience helper returning top amended laws for Analytics Overview.
    pub fn top_amended_laws(&self, limit: usize) -> Vec<RankedLawMetric> {
        self.ensure_loaded();
        let data = self.data.read();
        let mut candidates: Vec<&LawSummary> = data
            .laws_by_path
            .values()
            .filter(|l| l.revision_count > 0)
            .collect();
        candidates.sort_by(|a, b| {
            b.revision_count
                .cmp(&a.revision_count)
                .then_with(|| a.title.cmp(&b.title))
        });
        candidates
            .into_iter()
            .take(limit)
            .map(|law| RankedLawMetric {
                law_path: law.law_path.clone(),
                law_title: law.title.clone(),
                kind_label: law.kind_label.clone(),
                count: law.revision_count as i64,
                extra: law
                    .latest_in_force
                    .as_ref()
                    .map(|d| format!("最終施行 {d}")),
            })
            .collect()
    }

    /// Async `spawn_blocking` wrapper for `get_law_toc`.
    pub async fn get_law_toc_async(
        self: &Arc<Self>,
        law_path: String,
        definitions_count: i64,
        mishiko_files: Option<Vec<String>>,
        mishiko_next_date: Option<String>,
    ) -> AppResult<LawTocResponse> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            this.get_law_toc(
                &law_path,
                definitions_count,
                mishiko_files.as_deref(),
                mishiko_next_date.as_deref(),
            )
        })
        .await
        .map_err(|e| AppError::Internal(format!("TOC task failed: {e}")))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn law(path: &str) -> (String, LawSummary) {
        (
            path.to_string(),
            LawSummary {
                law_path: path.to_string(),
                ..Default::default()
            },
        )
    }

    #[test]
    fn container_dirs_are_ancestors_that_are_not_laws() {
        let laws: HashMap<String, LawSummary> = [
            law("act/1896/089"),
            law("act/1947/049"),
            law("ministerial-ordinance/labour/1972/032"),
            law("constitution"),
        ]
        .into_iter()
        .collect();

        let dirs = LawCatalog::container_dirs_of(&laws);
        for container in [
            "act",
            "act/1896",
            "act/1947",
            "ministerial-ordinance",
            "ministerial-ordinance/labour",
            "ministerial-ordinance/labour/1972",
        ] {
            assert!(dirs.contains(container), "{container} must be a container");
        }
        for not_container in ["act/1896/089", "constitution", "act/1999", "data"] {
            assert!(!dirs.contains(not_container), "{not_container} is not a container");
        }
    }

    #[test]
    fn bounded_md_walk_stops_at_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        for sub in ["a", "b", "c"] {
            let d = dir.path().join(sub);
            std::fs::create_dir_all(&d).unwrap();
            for i in 0..4 {
                std::fs::write(d.join(format!("art-{i:03}.md")), "x").unwrap();
            }
        }

        let mut all = Vec::new();
        assert!(collect_md_files_bounded(dir.path(), dir.path(), &mut all, 12));
        assert_eq!(all.len(), 12);

        let mut capped = Vec::new();
        assert!(!collect_md_files_bounded(dir.path(), dir.path(), &mut capped, 5));
        assert!(capped.len() <= 5);
    }
}
