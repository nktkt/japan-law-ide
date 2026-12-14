//! Safe, cached Git + `data/day-laws.csv` interface over the `lexifina/japan-law` repository.
//!
//! 1:1 Rust port of `backend/app/services/git_service.py` with zero shell invocation
//! (`std::process::Command` only), deadlock-free piped `git cat-file --batch`,
//! chronological blame replay, exact `tools/jiten.py` time-travel resolution,
//! and single-pass `main..mishiko` indexing.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, OnceLock};

use chrono::Utc;
use lawide_models::{
    validate_article_file, validate_branch, validate_law_path, AppError, AppResult,
    ArticleBlameResponse, ArticleHistoryResponse, ArticleMishikoResponse, BlameLine,
    MishikoSummary, RevisionEntry,
};
use lru::LruCache;
use parking_lot::{Mutex, RwLock};
use regex::Regex;
use similar::{DiffOp as SimDiffOp, TextDiff};

use crate::constants::is_skip_toc_name;
use crate::diff::compute_article_diff;
use crate::git_exec::{run_guarded, LITERAL_PATHSPECS};

const RECORD_SEP: char = '\x1e';
const FIELD_SEP: char = '\x1f';

fn trailer_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^([A-Za-z][A-Za-z0-9-]*):\s*(.+?)\s*$").unwrap())
}

fn date_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d{4}-\d{2}-\d{2})").unwrap())
}

fn paren_law_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"[（(]([^）)]*(?:法律|政令|勅令|省令|府令|規則|憲法|太政官)[^）)]*)[）)]")
            .unwrap()
    })
}

fn egov_id_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9A-Z]{8,20}\s+").unwrap())
}

fn rev_id_suffix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+[0-9A-Z]{8,20}_\d{8}_[0-9A-Z]+$").unwrap())
}

fn en_suffix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"\s*\((?:Act|Cabinet Order|Ministerial Ordinance|Imperial Ordinance|Rule|Regulation|Law|Constitution|Dajokan)[^)]*\)\s*$",
        )
        .unwrap()
    })
}

fn jp_law_author_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^([^\s(（]+(?:法律|政令|勅令|省令|府令|規則|憲法|太政官)[^\s(（]*)").unwrap()
    })
}

fn amending_split_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[;、,]").unwrap())
}

fn concrete_sha_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9a-fA-F]{7,40}$").unwrap())
}

fn hex_str_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9a-fA-F]+$").unwrap())
}

fn blame_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^([0-9a-f]{40})\s+\d+\s+(\d+)(?:\s+\d+)?$").unwrap())
}

fn brace_rename_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\{[^{}]*? => ([^{}]*?)\}").unwrap())
}

fn multi_slash_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"//+").unwrap())
}

// ---------------------------------------------------------------------------
// Data Structures
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct CommitMetadata {
    pub sha: String,
    pub author: String,
    pub author_date: String,
    pub subject: String,
    pub body: String,
    pub in_force: Option<String>,
    pub promulgated: Option<String>,
    pub amending_laws: Vec<String>,
    pub revision: Option<String>,
    pub kind: Option<String>,
    pub stage: Option<String>,
    pub date_note: Option<String>,
    pub corrects: Option<String>,
    pub label: Option<String>,
    pub day_law_author: String,
}

impl CommitMetadata {
    pub fn is_documentation(&self) -> bool {
        self.kind
            .as_deref()
            .map(|k| k.trim().eq_ignore_ascii_case("documentation"))
            .unwrap_or(false)
    }

    pub fn is_initial_egov(&self) -> bool {
        if self.day_law_author.eq_ignore_ascii_case("e-gov") {
            return true;
        }
        if let Some(k) = self.kind.as_deref() {
            let kl = k.trim().to_ascii_lowercase();
            if matches!(
                kl.as_str(),
                "import" | "initial" | "baseline" | "egov-import"
            ) {
                return true;
            }
        }
        let author_l = self.author.to_ascii_lowercase();
        if author_l.starts_with("e-gov") {
            return true;
        }
        let subj_l = self.subject.to_ascii_lowercase();
        if subj_l.contains("e-gov")
            || subj_l.contains("initial")
            || self.subject.contains("起点")
            || self.subject.contains("利用可能な最古の版")
        {
            return true;
        }
        false
    }
}

#[derive(Debug, Clone)]
pub struct DayLawRow {
    pub commit: String,
    pub branch: String,
    pub kind: String,
    pub in_force: String,
    pub act: String,
    pub revision: String,
    pub author: String,
    pub position: i32,
    pub amending_laws: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct HistoryRecord {
    pub meta: CommitMetadata,
    pub path_at_commit: String,
    pub lines_added: i32,
    pub lines_deleted: i32,
}

#[derive(Debug, Clone)]
pub struct ArticleTimelineEntry {
    pub in_force: String,
    pub commit_sha: String,
    pub path_at_commit: String,
    pub blob_oid: String,
}

#[derive(Debug, Clone, Default)]
pub struct ArticleAmendmentStatus {
    pub resolved_in_force_date: Option<String>,
    pub resolved_commit_sha: Option<String>,
    pub resolved_path_at_commit: Option<String>,
    pub predates_history: bool,
    pub amended_since: bool,
    pub amendment_count_since: i32,
    pub latest_in_force_date: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedFileAtDate {
    pub content: String,
    pub commit_sha: Option<String>,
    pub in_force_date: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedFileWithFallback {
    pub content: String,
    pub status: ArticleAmendmentStatus,
}

#[derive(Debug, Clone)]
pub struct MishikoFileChange {
    pub law_path: String,
    pub file: String,
    pub repo_rel_path: String,
    pub status: String, // "M" | "A" | "D" | "R"
    pub commit_sha: Option<String>,
    pub in_force_date: Option<String>,
    pub promulgated_date: Option<String>,
    pub date_note: Option<String>,
    pub amending_law: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MishikoLawEntry {
    pub law_path: String,
    pub files: HashMap<String, MishikoFileChange>,
    pub earliest_in_force: Option<String>,
    pub date_note: Option<String>,
    pub amending_law: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MishikoIndex {
    pub main_head: String,
    pub mishiko_head: String,
    pub by_law: HashMap<String, MishikoLawEntry>,
    pub total_laws: usize,
    pub total_articles: usize,
}

// ---------------------------------------------------------------------------
// Parsing Helpers
// ---------------------------------------------------------------------------

/// Extract clean Japanese amending law numbers from `data/day-laws.csv`'s `day_laws` column.
pub fn parse_day_laws_field(raw: &str) -> Vec<String> {
    if raw.is_empty() {
        return Vec::new();
    }
    let mut laws = Vec::new();
    for chunk in raw.split(';') {
        let item = chunk.trim();
        if item.is_empty() || item.ends_with("(enacted)") {
            continue;
        }
        let cleaned = egov_id_prefix_re().replace(item, "").trim().to_string();
        if !cleaned.is_empty() && !laws.contains(&cleaned) {
            laws.push(cleaned);
        }
    }
    laws
}

/// Parse git commit metadata and trailers (`In-force:`, `Promulgated:`, `Amending-law:`, etc.).
pub fn parse_commit_metadata(
    sha: &str,
    author: &str,
    author_date: &str,
    subject: &str,
    body: &str,
) -> CommitMetadata {
    let mut meta = CommitMetadata {
        sha: sha.trim().to_string(),
        author: author.trim().to_string(),
        author_date: author_date.trim().to_string(),
        subject: subject.trim().to_string(),
        body: body.trim().to_string(),
        ..Default::default()
    };
    let mut promulgated_law: Option<String> = None;

    for line in body.lines() {
        let trimmed = line.trim();
        let Some(cap) = trailer_re().captures(trimmed) else {
            continue;
        };
        let key = cap[1].to_ascii_lowercase();
        let val = cap[2].trim();

        match key.as_str() {
            "in-force" => {
                meta.in_force = Some(
                    date_prefix_re()
                        .captures(val)
                        .map(|c| c[1].to_string())
                        .unwrap_or_else(|| val.to_string()),
                );
            }
            "promulgated" => {
                meta.promulgated = Some(
                    date_prefix_re()
                        .captures(val)
                        .map(|c| c[1].to_string())
                        .unwrap_or_else(|| val.to_string()),
                );
                if let Some(pm) = paren_law_re().captures(val) {
                    promulgated_law = Some(pm[1].trim().to_string());
                }
            }
            "amending-law" | "amending-laws" => {
                for part in amending_split_re().split(val) {
                    let p = egov_id_prefix_re().replace(part.trim(), "");
                    let p = rev_id_suffix_re().replace(&p, "").trim().to_string();
                    if !p.is_empty() && !meta.amending_laws.contains(&p) {
                        meta.amending_laws.push(p);
                    }
                }
            }
            "revision" => meta.revision = Some(val.to_string()),
            "kind" => meta.kind = Some(val.to_string()),
            "stage" => meta.stage = Some(val.to_string()),
            "date-note" => meta.date_note = Some(val.to_string()),
            "corrects" => meta.corrects = Some(val.to_string()),
            "label" => meta.label = Some(val.to_string()),
            _ => {}
        }
    }

    if meta.amending_laws.is_empty() && !meta.is_initial_egov() {
        if let Some(pl) = promulgated_law {
            meta.amending_laws.push(pl);
        } else if let Some(am) = jp_law_author_re().captures(&meta.author) {
            meta.amending_laws.push(am[1].to_string());
        }
    }

    meta
}

fn extract_new_path_from_numstat(path_expr: &str) -> String {
    if let Some(cap) = brace_rename_re().captures(path_expr) {
        let m = cap.get(0).unwrap();
        let replaced = format!(
            "{}{}{}",
            &path_expr[..m.start()],
            &cap[1],
            &path_expr[m.end()..]
        );
        return multi_slash_re()
            .replace_all(&replaced, "/")
            .trim_matches('/')
            .to_string();
    }
    if let Some((_, right)) = path_expr.split_once(" => ") {
        return right.trim().to_string();
    }
    path_expr.to_string()
}

fn dedup_preserve_order(items: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        if !item.is_empty() && seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

/// Helper to read HEAD SHA for an arbitrary git repo (e.g. `data/japan-law-caselaw`).
pub fn read_repo_head_sha(repo_dir: &Path) -> Option<String> {
    if !repo_dir.join(".git").exists() {
        return None;
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo_dir).args(["rev-parse", "HEAD"]);
    let out = run_guarded(cmd, None)?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Internal Cache State
// ---------------------------------------------------------------------------

#[derive(Default)]
struct DayLawsIndex {
    loaded: bool,
    main: HashMap<String, Vec<DayLawRow>>,
    mishiko: HashMap<String, Vec<DayLawRow>>,
    by_commit: HashMap<String, DayLawRow>,
}

type ChronoEntry = Arc<(Vec<HistoryRecord>, Vec<String>)>;

struct GitCaches {
    blame: LruCache<(String, String, String), ArticleBlameResponse>,
    history: LruCache<(String, String, String), Vec<HistoryRecord>>,
    chrono: LruCache<(String, String, String), ChronoEntry>,
    timeline: LruCache<(String, String, String), Vec<ArticleTimelineEntry>>,
    latest_commit: LruCache<(String, String, String), Option<CommitMetadata>>,
    file: LruCache<(String, String), Option<String>>,
    mishiko_index: Option<Arc<MishikoIndex>>,
    main_ref_name: Option<String>,
    mishiko_ref_name: Option<Option<String>>,
}

impl GitCaches {
    fn new() -> Self {
        Self {
            blame: LruCache::new(NonZeroUsize::new(512).unwrap()),
            history: LruCache::new(NonZeroUsize::new(512).unwrap()),
            chrono: LruCache::new(NonZeroUsize::new(512).unwrap()),
            timeline: LruCache::new(NonZeroUsize::new(2048).unwrap()),
            latest_commit: LruCache::new(NonZeroUsize::new(1024).unwrap()),
            file: LruCache::new(NonZeroUsize::new(512).unwrap()),
            mishiko_index: None,
            main_ref_name: None,
            mishiko_ref_name: None,
        }
    }

    fn clear(&mut self) {
        self.blame.clear();
        self.history.clear();
        self.chrono.clear();
        self.timeline.clear();
        self.latest_commit.clear();
        self.file.clear();
        self.mishiko_index = None;
        self.main_ref_name = None;
        self.mishiko_ref_name = None;
    }
}

// ---------------------------------------------------------------------------
// GitService
// ---------------------------------------------------------------------------

/// Thread-safe, cached Git + `data/day-laws.csv` service over the `japan-law` repo.
pub struct GitService {
    repo_dir: PathBuf,
    caches: Mutex<GitCaches>,
    day_laws: RwLock<DayLawsIndex>,
}

impl GitService {
    pub fn new(repo_dir: impl Into<PathBuf>) -> Self {
        let raw = repo_dir.into();
        let resolved = std::fs::canonicalize(&raw).unwrap_or(raw);
        Self {
            repo_dir: resolved,
            caches: Mutex::new(GitCaches::new()),
            day_laws: RwLock::new(DayLawsIndex::default()),
        }
    }

    pub fn repo_dir(&self) -> &Path {
        &self.repo_dir
    }

    pub fn is_repo_ready(&self) -> bool {
        self.repo_dir.join(".git").exists()
    }

    pub fn clear_caches(&self) {
        self.caches.lock().clear();
        let mut dl = self.day_laws.write();
        dl.loaded = false;
        dl.main.clear();
        dl.mishiko.clear();
        dl.by_commit.clear();
    }

    /// Load `data/day-laws.csv` into memory once for O(1) law revision lookups.
    pub fn load_day_laws_index(&self) {
        if self.day_laws.read().loaded {
            return;
        }
        let mut dl = self.day_laws.write();
        if dl.loaded {
            return;
        }
        dl.loaded = true;

        let csv_path = self.repo_dir.join("data").join("day-laws.csv");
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

        let col_idx = |name: &str| headers.iter().position(|h| h.trim() == name);
        let idx_commit = col_idx("commit");
        let idx_branch = col_idx("branch");
        let idx_kind = col_idx("kind");
        let idx_in_force = col_idx("in_force");
        let idx_act = col_idx("act");
        let idx_revision = col_idx("revision");
        let idx_author = col_idx("author");
        let idx_position = col_idx("position");
        let idx_day_laws = col_idx("day_laws");

        fn get_col(rec: &csv::StringRecord, idx: Option<usize>) -> &str {
            idx.and_then(|i| rec.get(i)).unwrap_or("").trim()
        }

        for rec in reader.records().flatten() {
            let commit = get_col(&rec, idx_commit);
            let act = get_col(&rec, idx_act).trim_matches('/');
            if commit.is_empty() || act.is_empty() {
                continue;
            }
            let in_force = get_col(&rec, idx_in_force).to_string();
            let branch_raw = get_col(&rec, idx_branch);
            let branch = if branch_raw.is_empty() {
                "main".to_string()
            } else {
                branch_raw.to_string()
            };
            let pos = get_col(&rec, idx_position).parse::<i32>().unwrap_or(0);
            let row = DayLawRow {
                commit: commit.to_string(),
                branch: branch.clone(),
                kind: get_col(&rec, idx_kind).to_string(),
                in_force,
                act: act.to_string(),
                revision: get_col(&rec, idx_revision).to_string(),
                author: get_col(&rec, idx_author).to_string(),
                position: pos,
                amending_laws: parse_day_laws_field(get_col(&rec, idx_day_laws)),
            };

            dl.by_commit.insert(row.commit.clone(), row.clone());
            if branch == "mishiko" {
                dl.mishiko.entry(act.to_string()).or_default().push(row);
            } else {
                dl.main.entry(act.to_string()).or_default().push(row);
            }
        }

        for rows in dl.main.values_mut() {
            rows.sort_by(|a, b| a.in_force.cmp(&b.in_force).then(a.position.cmp(&b.position)));
        }
        for rows in dl.mishiko.values_mut() {
            rows.sort_by(|a, b| a.in_force.cmp(&b.in_force).then(a.position.cmp(&b.position)));
        }
    }

    // -----------------------------------------------------------------------
    // Subprocess execution (strictly Command::new("git"), zero shell!)
    // -----------------------------------------------------------------------

    /// Base `git` invocation shared by every subprocess this service starts.
    ///
    /// `--literal-pathspecs` keeps request-derived paths from being interpreted as glob
    /// patterns or `:(magic)` pathspecs; the guarded runner adds a concurrency limit and a
    /// wall-clock timeout so one expensive walk cannot pin the server.
    fn git_command(&self) -> Command {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(&self.repo_dir)
            .arg(LITERAL_PATHSPECS)
            .args(["-c", "core.quotepath=false"]);
        cmd
    }

    fn run_git(&self, args: &[&str]) -> Option<Output> {
        let mut cmd = self.git_command();
        cmd.args(args);
        run_guarded(cmd, None)
    }

    fn run_git_owned(&self, args: &[String]) -> Option<Output> {
        let mut cmd = self.git_command();
        cmd.args(args);
        run_guarded(cmd, None)
    }

    /// Execute git with large stdin payloads without risk of pipe-buffer deadlocks.
    fn run_git_with_stdin(&self, args: &[&str], stdin_bytes: &[u8]) -> Option<Output> {
        let mut cmd = self.git_command();
        cmd.args(args);
        run_guarded(cmd, Some(stdin_bytes))
    }

    // -----------------------------------------------------------------------
    // Branch & Ref Helpers
    // -----------------------------------------------------------------------

    fn resolve_ref_name(&self, candidates: &[&str]) -> Option<String> {
        if !self.is_repo_ready() {
            return None;
        }
        for &cand in candidates {
            if let Some(out) = self.run_git(&["rev-parse", "--verify", "--quiet", cand]) {
                if out.status.success() && !String::from_utf8_lossy(&out.stdout).trim().is_empty() {
                    return Some(cand.to_string());
                }
            }
        }
        None
    }

    pub fn get_main_ref(&self) -> String {
        if let Some(ref r) = self.caches.lock().main_ref_name {
            return r.clone();
        }
        if let Some(r) = self.resolve_ref_name(&["main", "HEAD"]) {
            self.caches.lock().main_ref_name = Some(r.clone());
            return r;
        }
        "HEAD".to_string()
    }

    pub fn get_mishiko_ref(&self) -> Option<String> {
        if let Some(ref cached) = self.caches.lock().mishiko_ref_name {
            return cached.clone();
        }
        let resolved = self.resolve_ref_name(&["mishiko", "refs/remotes/origin/mishiko"]);
        self.caches.lock().mishiko_ref_name = Some(resolved.clone());
        resolved
    }

    /// Return 12-char short SHA for `"main"` or `"mishiko"` (fast loose-ref read, ~0.01ms).
    pub fn get_head_sha(&self, branch: &str) -> Option<String> {
        if !self.is_repo_ready() {
            return None;
        }
        let git_ref = if branch == "main" {
            self.get_main_ref()
        } else {
            self.get_mishiko_ref()?
        };

        let git_dir = self.repo_dir.join(".git");
        if git_dir.is_dir() {
            let mut loose_candidates = Vec::new();
            if git_ref == "HEAD" {
                if let Ok(head_val) = std::fs::read_to_string(git_dir.join("HEAD")) {
                    let trimmed = head_val.trim();
                    if let Some(rest) = trimmed.strip_prefix("ref: ") {
                        loose_candidates.push(git_dir.join(rest.trim()));
                    } else if trimmed.len() >= 12 && hex_str_re().is_match(trimmed) {
                        return Some(trimmed[..12].to_string());
                    }
                }
            } else if git_ref.starts_with("refs/") {
                loose_candidates.push(git_dir.join(&git_ref));
            } else {
                loose_candidates.push(git_dir.join("refs").join("heads").join(&git_ref));
            }

            for cand in loose_candidates {
                if cand.is_file() {
                    if let Ok(sha_val) = std::fs::read_to_string(&cand) {
                        let trimmed = sha_val.trim();
                        if trimmed.len() >= 12 && hex_str_re().is_match(trimmed) {
                            return Some(trimmed[..12].to_string());
                        }
                    }
                }
            }
        }

        let out = self.run_git(&["rev-parse", "--short=12", &git_ref])?;
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }

    /// Convenience alias for `get_head_sha("main")`.
    pub fn repo_head(&self) -> Option<String> {
        self.get_head_sha("main")
    }

    /// Convenience alias for `get_head_sha("mishiko")`.
    pub fn mishiko_head(&self) -> Option<String> {
        self.get_head_sha("mishiko")
    }

    pub fn get_full_sha(&self, git_ref: &str) -> Option<String> {
        if !self.is_repo_ready() {
            return None;
        }
        let out = self.run_git(&["rev-parse", "--verify", "--quiet", git_ref])?;
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }

    // -----------------------------------------------------------------------
    // File & Object Batch Readers
    // -----------------------------------------------------------------------

    /// Read file contents at a specific git ref or commit SHA.
    pub fn read_file_at_ref(&self, git_ref: &str, repo_rel_path: &str) -> Option<String> {
        if !self.is_repo_ready() {
            return None;
        }
        let is_concrete_sha = concrete_sha_re().is_match(git_ref);
        if is_concrete_sha {
            let key = (git_ref.to_string(), repo_rel_path.to_string());
            let mut caches = self.caches.lock();
            if let Some(cached) = caches.file.get(&key) {
                return cached.clone();
            }
        }

        let spec = format!("{git_ref}:{repo_rel_path}");
        let content = self.run_git(&["show", &spec]).and_then(|out| {
            if out.status.success() {
                Some(String::from_utf8_lossy(&out.stdout).into_owned())
            } else {
                None
            }
        });

        if is_concrete_sha {
            let key = (git_ref.to_string(), repo_rel_path.to_string());
            self.caches.lock().file.put(key, content.clone());
        }
        content
    }

    /// Validated read of an article file on a specific branch (`main` or `mishiko`).
    pub fn read_file_on_branch(
        &self,
        branch: &str,
        law_path: &str,
        file_name: &str,
    ) -> AppResult<String> {
        let branch_norm = validate_branch(branch)?;
        let (norm_law, law_dir) = validate_law_path(law_path, &self.repo_dir, false)?;
        let (norm_file, file_path) = validate_article_file(&law_dir, file_name, false)?;

        if branch_norm == "mishiko" {
            let mishiko_ref = self
                .get_mishiko_ref()
                .ok_or_else(|| AppError::NotFound("mishiko branch is not available".into()))?;
            let rel = format!("{norm_law}/{norm_file}");
            self.read_file_at_ref(&mishiko_ref, &rel).ok_or_else(|| {
                AppError::NotFound(format!(
                    "Article not found on mishiko branch: {norm_law}/{norm_file}"
                ))
            })
        } else {
            if file_path.is_file() {
                let bytes = std::fs::read(&file_path)?;
                return Ok(String::from_utf8_lossy(&bytes).into_owned());
            }
            let main_ref = self.get_main_ref();
            let rel = format!("{norm_law}/{norm_file}");
            self.read_file_at_ref(&main_ref, &rel).ok_or_else(|| {
                AppError::NotFound(format!("Article not found: {norm_law}/{norm_file}"))
            })
        }
    }

    /// Check existence + `(oid, size)` of git object specs in ONE `git cat-file --batch-check` call.
    fn cat_file_batch_check(&self, specs: &[String]) -> Vec<Option<(String, usize)>> {
        if !self.is_repo_ready() || specs.is_empty() {
            return Vec::new();
        }
        let mut stdin_bytes = Vec::with_capacity(specs.len() * 48);
        for s in specs {
            stdin_bytes.extend_from_slice(s.as_bytes());
            stdin_bytes.push(b'\n');
        }
        let Some(res) = self.run_git_with_stdin(&["cat-file", "--batch-check"], &stdin_bytes) else {
            return vec![None; specs.len()];
        };
        if !res.status.success() {
            return vec![None; specs.len()];
        }

        let text = String::from_utf8_lossy(&res.stdout);
        let mut out = Vec::with_capacity(specs.len());
        for line in text.lines() {
            if line.ends_with(" missing") || line.contains(" ambiguous") {
                out.push(None);
                continue;
            }
            let mut parts = line.split_whitespace();
            let oid = parts.next();
            let kind = parts.next();
            let size = parts.next().and_then(|s| s.parse::<usize>().ok());
            match (oid, kind, size) {
                (Some(oid), Some("blob"), Some(sz)) => out.push(Some((oid.to_string(), sz))),
                _ => out.push(None),
            }
        }
        while out.len() < specs.len() {
            out.push(None);
        }
        out
    }

    /// Read full contents of git object specs in ONE `git cat-file --batch` call using exact byte framing.
    fn cat_file_batch_blobs(
        &self,
        specs: &[String],
        max_bytes_per_file: usize,
    ) -> Vec<Option<String>> {
        if !self.is_repo_ready() || specs.is_empty() {
            return Vec::new();
        }
        let mut stdin_bytes = Vec::with_capacity(specs.len() * 48);
        for s in specs {
            stdin_bytes.extend_from_slice(s.as_bytes());
            stdin_bytes.push(b'\n');
        }
        let Some(res) = self.run_git_with_stdin(&["cat-file", "--batch"], &stdin_bytes) else {
            return vec![None; specs.len()];
        };
        if !res.status.success() {
            return vec![None; specs.len()];
        }

        let buf = &res.stdout;
        let n = buf.len();
        let mut pos = 0usize;
        let mut results = Vec::with_capacity(specs.len());

        for _ in specs {
            if pos >= n {
                results.push(None);
                continue;
            }
            let Some(rel_nl) = buf[pos..].iter().position(|&b| b == b'\n') else {
                results.push(None);
                break;
            };
            let nl = pos + rel_nl;
            let header = String::from_utf8_lossy(&buf[pos..nl]);
            pos = nl + 1;

            if header.ends_with(" missing") || header.contains(" ambiguous") {
                results.push(None);
                continue;
            }
            let parts: Vec<&str> = header.split_whitespace().collect();
            if parts.len() < 3 {
                results.push(None);
                continue;
            }
            let Ok(size) = parts[2].parse::<usize>() else {
                results.push(None);
                break;
            };
            let end = (pos + size).min(n);
            let blob = &buf[pos..end];
            pos = (pos + size + 1).min(n);

            let slice = if max_bytes_per_file > 0 && blob.len() > max_bytes_per_file {
                &blob[..max_bytes_per_file]
            } else {
                blob
            };
            results.push(Some(String::from_utf8_lossy(slice).into_owned()));
        }

        while results.len() < specs.len() {
            results.push(None);
        }
        results
    }

    /// Batch-read multiple files from a git ref using a single `git cat-file --batch` call.
    pub fn read_files_at_ref_batch(
        &self,
        git_ref: &str,
        repo_rel_paths: &[String],
        max_bytes_per_file: usize,
    ) -> HashMap<String, String> {
        if repo_rel_paths.is_empty() {
            return HashMap::new();
        }
        let specs: Vec<String> = repo_rel_paths
            .iter()
            .map(|p| format!("{git_ref}:{p}"))
            .collect();
        let blobs = self.cat_file_batch_blobs(&specs, max_bytes_per_file);
        repo_rel_paths
            .iter()
            .zip(blobs)
            .filter_map(|(p, text)| text.map(|t| (p.clone(), t)))
            .collect()
    }

    /// Fetch full commit metadata for multiple SHAs in a single `git log --no-walk` invocation.
    pub fn get_commit_metadata_batch(&self, shas: &[String]) -> HashMap<String, CommitMetadata> {
        let unique = dedup_preserve_order(shas.iter().cloned());
        if unique.is_empty() || !self.is_repo_ready() {
            return HashMap::new();
        }
        self.load_day_laws_index();

        let fmt = format!(
            "--format={RECORD_SEP}%H{FIELD_SEP}%an{FIELD_SEP}%aI{FIELD_SEP}%s{FIELD_SEP}%b"
        );
        let mut args = Vec::with_capacity(unique.len() + 3);
        args.push("log".to_string());
        args.push("--no-walk".to_string());
        args.push(fmt);
        args.extend(unique);

        let Some(res) = self.run_git_owned(&args) else {
            return HashMap::new();
        };
        if !res.status.success() {
            return HashMap::new();
        }

        let stdout = String::from_utf8_lossy(&res.stdout);
        let dl = self.day_laws.read();
        let mut result = HashMap::new();

        for raw_chunk in stdout.split(RECORD_SEP) {
            let chunk = raw_chunk.trim_matches('\n');
            if chunk.is_empty() {
                continue;
            }
            let parts: Vec<&str> = chunk.splitn(5, FIELD_SEP).collect();
            if parts.len() < 5 {
                continue;
            }
            let mut meta = parse_commit_metadata(parts[0], parts[1], parts[2], parts[3], parts[4]);
            if let Some(dl_row) = dl.by_commit.get(&meta.sha) {
                meta.day_law_author = dl_row.author.clone();
                if meta.in_force.is_none() && !dl_row.in_force.is_empty() {
                    meta.in_force = Some(dl_row.in_force.clone());
                }
                if meta.kind.is_none() && !dl_row.kind.is_empty() {
                    meta.kind = Some(dl_row.kind.clone());
                }
                if !dl_row.amending_laws.is_empty() && !meta.is_initial_egov() {
                    for al in &dl_row.amending_laws {
                        if !meta.amending_laws.contains(al) {
                            meta.amending_laws.push(al.clone());
                        }
                    }
                }
            }
            result.insert(meta.sha.clone(), meta);
        }
        result
    }

    // -----------------------------------------------------------------------
    // Fast Chronological History & Blame via data/day-laws.csv (~15ms)
    // -----------------------------------------------------------------------

    fn get_chronological_versions_fast(
        &self,
        law_path: &str,
        file_name: &str,
        historical_law_paths: &[String],
    ) -> Option<ChronoEntry> {
        self.load_day_laws_index();
        let rows: Vec<DayLawRow> = self.day_laws.read().main.get(law_path)?.clone();
        if rows.is_empty() {
            return None;
        }

        let main_ref = self.get_main_ref();
        let head_sha = self.get_head_sha("main").unwrap_or(main_ref);
        let cache_key = (law_path.to_string(), file_name.to_string(), head_sha);
        if let Some(cached) = self.caches.lock().chrono.get(&cache_key).cloned() {
            return Some(cached);
        }

        let mut folder_iter = Vec::with_capacity(1 + historical_law_paths.len());
        folder_iter.push(law_path.to_string());
        folder_iter.extend(historical_law_paths.iter().cloned());
        let folders = dedup_preserve_order(folder_iter);
        let n_folders = folders.len();

        // 1. Single git cat-file --batch-check across all commits x candidate folders
        let mut specs = Vec::with_capacity(rows.len() * n_folders);
        for row in &rows {
            for folder in &folders {
                specs.push(format!("{}:{}/{}", row.commit, folder, file_name));
            }
        }
        let checks = self.cat_file_batch_check(&specs);

        // 2. Pick only chronological commits where this article's blob SHA changed
        let mut changed_steps: Vec<(DayLawRow, String, String)> = Vec::new();
        let mut last_oid: Option<String> = None;
        for (idx, row) in rows.into_iter().enumerate() {
            let base = idx * n_folders;
            let mut found_path: Option<String> = None;
            let mut found_oid: Option<String> = None;
            for (f_idx, folder) in folders.iter().enumerate() {
                if let Some((oid, _)) = &checks[base + f_idx] {
                    found_oid = Some(oid.clone());
                    found_path = Some(format!("{folder}/{file_name}"));
                    break;
                }
            }
            let (Some(oid), Some(path_at_commit)) = (found_oid, found_path) else {
                continue;
            };
            if last_oid.as_deref() != Some(oid.as_str()) {
                last_oid = Some(oid.clone());
                changed_steps.push((row, path_at_commit, oid));
            }
        }

        if changed_steps.is_empty() {
            let empty = Arc::new((Vec::new(), Vec::new()));
            return Some(empty);
        }

        // 3. Single batch read of changed blobs + single batch read of commit metadata
        let blob_oids: Vec<String> = changed_steps.iter().map(|(_, _, oid)| oid.clone()).collect();
        let commit_shas: Vec<String> = changed_steps
            .iter()
            .map(|(row, _, _)| row.commit.clone())
            .collect();
        let texts_raw = self.cat_file_batch_blobs(&blob_oids, 0);
        let meta_map = self.get_commit_metadata_batch(&commit_shas);

        let mut records_asc = Vec::with_capacity(changed_steps.len());
        let mut texts_asc = Vec::with_capacity(changed_steps.len());
        let mut prev_lines: Vec<String> = Vec::new();

        for ((row, path_at_commit, _oid), text_opt) in changed_steps.into_iter().zip(texts_raw) {
            let curr_text = text_opt.unwrap_or_default();
            let curr_lines: Vec<String> = curr_text.lines().map(|s| s.to_string()).collect();

            let (added, deleted) = if records_asc.is_empty() {
                (curr_lines.len() as i32, 0i32)
            } else {
                let prev_refs: Vec<&str> = prev_lines.iter().map(String::as_str).collect();
                let curr_refs: Vec<&str> = curr_lines.iter().map(String::as_str).collect();
                let diff = TextDiff::from_slices(&prev_refs, &curr_refs);
                let mut a = 0i32;
                let mut d = 0i32;
                for op in diff.ops() {
                    match *op {
                        SimDiffOp::Insert { new_len, .. } => a += new_len as i32,
                        SimDiffOp::Delete { old_len, .. } => d += old_len as i32,
                        SimDiffOp::Replace {
                            old_len, new_len, ..
                        } => {
                            d += old_len as i32;
                            a += new_len as i32;
                        }
                        SimDiffOp::Equal { .. } => {}
                    }
                }
                (a, d)
            };

            let meta = meta_map
                .get(&row.commit)
                .cloned()
                .unwrap_or_else(|| CommitMetadata {
                    sha: row.commit.clone(),
                    author: row.author.clone(),
                    in_force: if row.in_force.is_empty() {
                        None
                    } else {
                        Some(row.in_force.clone())
                    },
                    kind: if row.kind.is_empty() {
                        None
                    } else {
                        Some(row.kind.clone())
                    },
                    amending_laws: row.amending_laws.clone(),
                    day_law_author: row.author.clone(),
                    ..Default::default()
                });

            records_asc.push(HistoryRecord {
                meta,
                path_at_commit,
                lines_added: added,
                lines_deleted: deleted,
            });
            texts_asc.push(curr_text);
            prev_lines = curr_lines;
        }

        let entry = Arc::new((records_asc, texts_asc));
        self.caches.lock().chrono.put(cache_key, Arc::clone(&entry));
        Some(entry)
    }

    // -----------------------------------------------------------------------
    // History & Fallback Git Log
    // -----------------------------------------------------------------------

    fn parse_history_log(&self, output: &str, default_path: &str) -> Vec<HistoryRecord> {
        let marker = format!("{FIELD_SEP}__END_META__");
        let mut records = Vec::new();

        for raw_chunk in output.split(RECORD_SEP) {
            let chunk = raw_chunk.trim_matches('\n');
            if chunk.is_empty() {
                continue;
            }
            let Some((meta_part, stat_part)) = chunk.split_once(&marker) else {
                continue;
            };
            let parts: Vec<&str> = meta_part.splitn(5, FIELD_SEP).collect();
            if parts.len() < 5 {
                continue;
            }
            let meta = parse_commit_metadata(parts[0], parts[1], parts[2], parts[3], parts[4]);
            if meta.is_documentation() {
                continue;
            }

            let mut added = 0i32;
            let mut deleted = 0i32;
            let mut path_at_commit = default_path.to_string();

            for line in stat_part.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let cols: Vec<&str> = trimmed.split('\t').collect();
                if cols.len() >= 3 {
                    if let Ok(a) = cols[0].parse::<i32>() {
                        added += a;
                    }
                    if let Ok(d) = cols[1].parse::<i32>() {
                        deleted += d;
                    }
                    let mut p_str = cols[2].to_string();
                    if p_str.contains(" => ") {
                        p_str = extract_new_path_from_numstat(&p_str);
                    }
                    path_at_commit = p_str;
                }
            }

            records.push(HistoryRecord {
                meta,
                path_at_commit,
                lines_added: added,
                lines_deleted: deleted,
            });
        }

        records
    }

    /// Cheap existence probe: did any commit reachable from `git_ref` touch `rel_path`?
    ///
    /// A plain pathspec-limited `git log -n 1` answers in milliseconds for unknown paths, which
    /// lets callers skip the far more expensive `--follow` walk for names that never existed.
    fn path_has_history(&self, git_ref: &str, rel_path: &str) -> bool {
        self.run_git(&["log", "-n", "1", "--format=%H", git_ref, "--", rel_path])
            .map(|out| out.status.success() && !out.stdout.iter().all(u8::is_ascii_whitespace))
            .unwrap_or(false)
    }

    /// Return deduplicated, chronologically sorted (newest first) `HistoryRecord`s.
    pub fn get_article_history_records(
        &self,
        law_path: &str,
        file_name: &str,
        historical_law_paths: &[String],
    ) -> Vec<HistoryRecord> {
        if !self.is_repo_ready() {
            return Vec::new();
        }

        if let Some(fast) =
            self.get_chronological_versions_fast(law_path, file_name, historical_law_paths)
        {
            return fast.0.iter().rev().cloned().collect();
        }

        let main_ref = self.get_main_ref();
        let head_sha = self.get_head_sha("main").unwrap_or_else(|| main_ref.clone());
        let cache_key = (law_path.to_string(), file_name.to_string(), head_sha);
        if let Some(cached) = self.caches.lock().history.get(&cache_key).cloned() {
            return cached;
        }

        let rel_path = format!("{law_path}/{file_name}");
        let fmt = format!(
            "--format={RECORD_SEP}%H{FIELD_SEP}%an{FIELD_SEP}%aI{FIELD_SEP}%s{FIELD_SEP}%b{FIELD_SEP}__END_META__"
        );

        let mut seen_shas = HashSet::new();
        let mut records = Vec::new();

        // `git log --follow --numstat` walks the entire history with rename detection (10s+ on
        // the full corpus) even when the path never existed, so only pay for it once a cheap
        // pathspec-limited probe has shown that some commit actually touched the path.
        if self.path_has_history(&main_ref, &rel_path) {
            if let Some(res) = self.run_git(&[
                "log",
                "--follow",
                "--numstat",
                &fmt,
                &main_ref,
                "--",
                &rel_path,
            ]) {
                if res.status.success() {
                    let stdout = String::from_utf8_lossy(&res.stdout);
                    for rec in self.parse_history_log(&stdout, &rel_path) {
                        if seen_shas.insert(rec.meta.sha.clone()) {
                            records.push(rec);
                        }
                    }
                }
            }
        }

        for old_law_path in historical_law_paths {
            if old_law_path.is_empty() || old_law_path == law_path {
                continue;
            }
            let old_rel = format!("{old_law_path}/{file_name}");
            if !self.path_has_history(&main_ref, &old_rel) {
                continue;
            }
            if let Some(res_old) = self.run_git(&[
                "log",
                "--follow",
                "--numstat",
                &fmt,
                &main_ref,
                "--",
                &old_rel,
            ]) {
                if res_old.status.success() {
                    let stdout = String::from_utf8_lossy(&res_old.stdout);
                    for rec in self.parse_history_log(&stdout, &old_rel) {
                        if seen_shas.insert(rec.meta.sha.clone()) {
                            records.push(rec);
                        }
                    }
                }
            }
        }

        records.sort_by(|a, b| {
            let key = |r: &HistoryRecord| {
                let d = r
                    .meta
                    .in_force
                    .clone()
                    .unwrap_or_else(|| r.meta.author_date.chars().take(10).collect());
                let p = r.meta.promulgated.clone().unwrap_or_default();
                let ad = r.meta.author_date.clone();
                (d, p, ad)
            };
            key(b).cmp(&key(a))
        });

        self.caches.lock().history.put(cache_key, records.clone());
        records
    }

    /// Return structured `ArticleHistoryResponse` (newest first).
    pub fn get_article_history(
        &self,
        law_path: &str,
        file_name: &str,
        historical_law_paths: &[String],
    ) -> ArticleHistoryResponse {
        let records = self.get_article_history_records(law_path, file_name, historical_law_paths);
        let revisions = records
            .into_iter()
            .map(|rec| RevisionEntry {
                commit_sha: rec.meta.sha,
                in_force: rec.meta.in_force,
                promulgated: rec.meta.promulgated,
                author: rec.meta.author,
                amending_laws: rec.meta.amending_laws,
                kind: rec.meta.kind,
                stage: rec.meta.stage,
                subject: rec.meta.subject,
                lines_added: rec.lines_added,
                lines_deleted: rec.lines_deleted,
            })
            .collect();
        ArticleHistoryResponse {
            law_path: law_path.to_string(),
            file: file_name.to_string(),
            revisions,
        }
    }

    /// Fast lookup of the most recent non-documentation revision touching a file.
    pub fn get_latest_file_commit(
        &self,
        law_path: &str,
        file_name: &str,
        historical_law_paths: &[String],
    ) -> Option<CommitMetadata> {
        if !self.is_repo_ready() {
            return None;
        }

        if let Some(fast) =
            self.get_chronological_versions_fast(law_path, file_name, historical_law_paths)
        {
            return fast.0.last().map(|r| r.meta.clone());
        }

        let main_ref = self.get_main_ref();
        let head_sha = self.get_head_sha("main").unwrap_or_else(|| main_ref.clone());
        let cache_key = (law_path.to_string(), file_name.to_string(), head_sha);

        {
            let mut caches = self.caches.lock();
            if let Some(cached) = caches.latest_commit.get(&cache_key) {
                return cached.clone();
            }
            if let Some(hist) = caches.history.get(&cache_key).cloned() {
                let meta = hist.first().map(|r| r.meta.clone());
                caches.latest_commit.put(cache_key, meta.clone());
                return meta;
            }
        }

        let rel_path = format!("{law_path}/{file_name}");
        let fmt = format!(
            "--format={RECORD_SEP}%H{FIELD_SEP}%an{FIELD_SEP}%aI{FIELD_SEP}%s{FIELD_SEP}%b"
        );
        let mut chosen: Option<CommitMetadata> = None;

        if let Some(res) = self.run_git(&["log", "-n", "5", &fmt, &main_ref, "--", &rel_path]) {
            if res.status.success() {
                let stdout = String::from_utf8_lossy(&res.stdout);
                for raw_chunk in stdout.split(RECORD_SEP) {
                    let chunk = raw_chunk.trim_matches('\n');
                    if chunk.is_empty() {
                        continue;
                    }
                    let parts: Vec<&str> = chunk.splitn(5, FIELD_SEP).collect();
                    if parts.len() < 5 {
                        continue;
                    }
                    let meta =
                        parse_commit_metadata(parts[0], parts[1], parts[2], parts[3], parts[4]);
                    if !meta.is_documentation() {
                        chosen = Some(meta);
                        break;
                    }
                }
            }
        }

        self.caches
            .lock()
            .latest_commit
            .put(cache_key, chosen.clone());
        chosen
    }

    // -----------------------------------------------------------------------
    // Time-Travel / Jiten Resolution & Amendment Status Batch
    // -----------------------------------------------------------------------

    /// Resolve article text as of `target_date` (`YYYY-MM-DD`) using exact `tools/jiten.py`
    /// `In-force:` semantics (checking `mishiko` for future dates).
    pub fn resolve_file_at_date(
        &self,
        law_path: &str,
        file_name: &str,
        target_date: &str,
        historical_law_paths: &[String],
    ) -> Option<ResolvedFileAtDate> {
        self.load_day_laws_index();
        let maybe_rows = {
            let dl = self.day_laws.read();
            dl.main.get(law_path).map(|main_rows| {
                let mut candidate_rows = main_rows.clone();
                if let Some(mishiko_rows) = dl.mishiko.get(law_path) {
                    let latest_main = main_rows
                        .last()
                        .map(|r| r.in_force.as_str())
                        .unwrap_or("");
                    if !mishiko_rows.is_empty() && (latest_main.is_empty() || target_date > latest_main)
                    {
                        candidate_rows.extend(mishiko_rows.iter().cloned());
                        candidate_rows.sort_by(|a, b| {
                            a.in_force
                                .cmp(&b.in_force)
                                .then(a.position.cmp(&b.position))
                        });
                    }
                }
                candidate_rows
            })
        };

        if let Some(candidate_rows) = maybe_rows {
            let mut selected: Option<DayLawRow> = None;
            for row in candidate_rows {
                if !row.in_force.is_empty() && row.in_force.as_str() <= target_date {
                    selected = Some(row);
                }
            }
            let selected = selected?;

            let mut folder_iter = Vec::with_capacity(1 + historical_law_paths.len());
            folder_iter.push(law_path.to_string());
            folder_iter.extend(historical_law_paths.iter().cloned());
            let folders = dedup_preserve_order(folder_iter);

            let specs: Vec<String> = folders
                .iter()
                .map(|folder| format!("{}:{}/{}", selected.commit, folder, file_name))
                .collect();
            let checks = self.cat_file_batch_check(&specs);
            for (folder, chk) in folders.into_iter().zip(checks) {
                if chk.is_some() {
                    let content =
                        self.read_file_at_ref(&selected.commit, &format!("{folder}/{file_name}"))?;
                    return Some(ResolvedFileAtDate {
                        content,
                        commit_sha: Some(selected.commit),
                        in_force_date: if selected.in_force.is_empty() {
                            None
                        } else {
                            Some(selected.in_force)
                        },
                    });
                }
            }
            return None;
        }

        // Fallback for repos without data/day-laws.csv (mirrors tools/jiten.py + history fallback)
        let today = Utc::now().format("%Y-%m-%d").to_string();
        if target_date > today.as_str() {
            if let Some(mishiko_ref) = self.get_mishiko_ref() {
                if let Some(res) = self.resolve_via_git_log_jiten(
                    &mishiko_ref,
                    law_path,
                    file_name,
                    target_date,
                    historical_law_paths,
                ) {
                    return Some(res);
                }
            }
        }

        let records = self.get_article_history_records(law_path, file_name, historical_law_paths);
        if records.is_empty() {
            return None;
        }

        let selected_rec = records.into_iter().find(|rec| {
            let eff_date = rec
                .meta
                .in_force
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    if rec.meta.author_date.len() >= 10 {
                        &rec.meta.author_date[..10]
                    } else {
                        ""
                    }
                });
            !eff_date.is_empty() && eff_date <= target_date
        })?;

        let content = self
            .read_file_at_ref(&selected_rec.meta.sha, &selected_rec.path_at_commit)
            .or_else(|| {
                self.read_file_at_ref(&selected_rec.meta.sha, &format!("{law_path}/{file_name}"))
            })?;

        Some(ResolvedFileAtDate {
            content,
            commit_sha: Some(selected_rec.meta.sha),
            in_force_date: selected_rec.meta.in_force,
        })
    }

    fn resolve_via_git_log_jiten(
        &self,
        branch_ref: &str,
        law_path: &str,
        file_name: &str,
        target_date: &str,
        historical_law_paths: &[String],
    ) -> Option<ResolvedFileAtDate> {
        let mut folders = vec![law_path.to_string()];
        folders.extend(historical_law_paths.iter().cloned());
        let folders = dedup_preserve_order(folders);

        let mut args = vec![
            "log".to_string(),
            "--format=%H%x09%(trailers:key=In-force,valueonly,separator=)%x09%(trailers:key=Kind,valueonly,separator=)".to_string(),
            branch_ref.to_string(),
            "--".to_string(),
        ];
        args.extend(folders.iter().cloned());

        let out = self.run_git_owned(&args)?;
        if !out.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            let mut parts = line.split('\t');
            let sha = parts.next().unwrap_or("").trim();
            let in_force_raw = parts.next().unwrap_or("").trim();
            let kind = parts.next().unwrap_or("").trim();
            if sha.is_empty() || kind.eq_ignore_ascii_case("documentation") {
                continue;
            }
            let in_force = date_prefix_re()
                .captures(in_force_raw)
                .map(|c| c[1].to_string())
                .unwrap_or_else(|| in_force_raw.to_string());
            if !in_force.is_empty() && in_force.as_str() <= target_date {
                let specs: Vec<String> = folders
                    .iter()
                    .map(|folder| format!("{sha}:{folder}/{file_name}"))
                    .collect();
                let checks = self.cat_file_batch_check(&specs);
                for (folder, chk) in folders.iter().zip(checks) {
                    if chk.is_some() {
                        if let Some(content) =
                            self.read_file_at_ref(sha, &format!("{folder}/{file_name}"))
                        {
                            return Some(ResolvedFileAtDate {
                                content,
                                commit_sha: Some(sha.to_string()),
                                in_force_date: Some(in_force),
                            });
                        }
                    }
                }
                return None;
            }
        }
        None
    }

    fn get_article_timeline_batch(
        &self,
        items: &[(String, String, Vec<String>)],
    ) -> HashMap<(String, String), Vec<ArticleTimelineEntry>> {
        if !self.is_repo_ready() || items.is_empty() {
            return HashMap::new();
        }
        self.load_day_laws_index();
        let main_ref = self.get_main_ref();
        let head_sha = self.get_head_sha("main").unwrap_or(main_ref);

        let mut results: HashMap<(String, String), Vec<ArticleTimelineEntry>> = HashMap::new();
        let mut fast_misses: Vec<(String, String, Vec<String>)> = Vec::new();
        let mut fallback_misses: Vec<(String, String, Vec<String>)> = Vec::new();
        let mut seen_keys: HashSet<(String, String)> = HashSet::new();

        {
            let mut caches = self.caches.lock();
            let dl = self.day_laws.read();
            for (law_path, file_name, hist_paths) in items {
                let pair = (law_path.clone(), file_name.clone());
                if !seen_keys.insert(pair.clone()) {
                    continue;
                }
                let ck = (law_path.clone(), file_name.clone(), head_sha.clone());
                if let Some(cached) = caches.timeline.get(&ck) {
                    results.insert(pair, cached.clone());
                } else if dl.main.get(law_path).map(|v| !v.is_empty()).unwrap_or(false) {
                    fast_misses.push((law_path.clone(), file_name.clone(), hist_paths.clone()));
                } else {
                    fallback_misses.push((law_path.clone(), file_name.clone(), hist_paths.clone()));
                }
            }
        }

        if !fast_misses.is_empty() {
            struct TimelineBatchPlan {
                law_path: String,
                file_name: String,
                rows: Vec<DayLawRow>,
                folders: Vec<String>,
                start_offset: usize,
            }
            let mut specs = Vec::new();
            let mut plan: Vec<TimelineBatchPlan> = Vec::with_capacity(fast_misses.len());

            {
                let dl = self.day_laws.read();
                for (law_path, file_name, hist_paths) in fast_misses {
                    let rows = dl.main.get(&law_path).cloned().unwrap_or_default();
                    let mut folder_iter = Vec::with_capacity(1 + hist_paths.len());
                    folder_iter.push(law_path.clone());
                    folder_iter.extend(hist_paths);
                    let folders = dedup_preserve_order(folder_iter);

                    let start_offset = specs.len();
                    for row in &rows {
                        for folder in &folders {
                            specs.push(format!("{}:{}/{}", row.commit, folder, file_name));
                        }
                    }
                    plan.push(TimelineBatchPlan {
                        law_path,
                        file_name,
                        rows,
                        folders,
                        start_offset,
                    });
                }
            }

            let checks = self.cat_file_batch_check(&specs);
            let mut new_entries = Vec::with_capacity(plan.len());

            for item in plan {
                let TimelineBatchPlan {
                    law_path,
                    file_name,
                    rows,
                    folders,
                    start_offset,
                } = item;
                let n_folders = folders.len();
                let mut timeline = Vec::new();
                let mut last_oid: Option<String> = None;

                for (idx, row) in rows.into_iter().enumerate() {
                    let base = start_offset + idx * n_folders;
                    let mut found_path: Option<String> = None;
                    let mut found_oid: Option<String> = None;
                    for (f_idx, folder) in folders.iter().enumerate() {
                        if let Some((oid, _)) = &checks[base + f_idx] {
                            found_oid = Some(oid.clone());
                            found_path = Some(format!("{folder}/{file_name}"));
                            break;
                        }
                    }
                    let (Some(oid), Some(path_at_commit)) = (found_oid, found_path) else {
                        continue;
                    };
                    if last_oid.as_deref() != Some(oid.as_str()) {
                        last_oid = Some(oid.clone());
                        timeline.push(ArticleTimelineEntry {
                            in_force: row.in_force,
                            commit_sha: row.commit,
                            path_at_commit,
                            blob_oid: oid,
                        });
                    }
                }

                results.insert((law_path.clone(), file_name.clone()), timeline.clone());
                new_entries.push(((law_path, file_name, head_sha.clone()), timeline));
            }

            let mut caches = self.caches.lock();
            for (ck, tl) in new_entries {
                caches.timeline.put(ck, tl);
            }
        }

        for (law_path, file_name, hist_paths) in fallback_misses {
            let records_desc =
                self.get_article_history_records(&law_path, &file_name, &hist_paths);
            let records_asc: Vec<HistoryRecord> = records_desc.into_iter().rev().collect();
            let timeline = if records_asc.is_empty() {
                Vec::new()
            } else {
                let specs: Vec<String> = records_asc
                    .iter()
                    .map(|r| format!("{}:{}", r.meta.sha, r.path_at_commit))
                    .collect();
                let checks = self.cat_file_batch_check(&specs);
                let mut tl = Vec::new();
                let mut last_oid: Option<String> = None;
                for (rec, chk) in records_asc.into_iter().zip(checks) {
                    let oid = chk.map(|(o, _)| o).unwrap_or_else(|| rec.meta.sha.clone());
                    let eff_date = rec.meta.in_force.unwrap_or_else(|| {
                        rec.meta.author_date.chars().take(10).collect()
                    });
                    if last_oid.as_deref() != Some(oid.as_str()) {
                        last_oid = Some(oid.clone());
                        tl.push(ArticleTimelineEntry {
                            in_force: eff_date,
                            commit_sha: rec.meta.sha,
                            path_at_commit: rec.path_at_commit,
                            blob_oid: oid,
                        });
                    }
                }
                tl
            };
            results.insert((law_path.clone(), file_name.clone()), timeline.clone());
            self.caches
                .lock()
                .timeline
                .put((law_path, file_name, head_sha.clone()), timeline);
        }

        results
    }

    fn compute_status_from_timeline(
        timeline: &[ArticleTimelineEntry],
        as_of_date: &str,
    ) -> ArticleAmendmentStatus {
        let (Some(earliest), Some(latest)) = (timeline.first(), timeline.last()) else {
            return ArticleAmendmentStatus::default();
        };

        let (predates, resolved_idx) =
            if !earliest.in_force.is_empty() && as_of_date < earliest.in_force.as_str() {
                (true, 0usize)
            } else {
                let mut r_idx = 0usize;
                for (idx, entry) in timeline.iter().enumerate() {
                    if entry.in_force.is_empty() || entry.in_force.as_str() <= as_of_date {
                        r_idx = idx;
                    }
                }
                (false, r_idx)
            };

        let resolved = &timeline[resolved_idx];
        let amendment_count = (timeline.len().saturating_sub(resolved_idx + 1)) as i32;
        let amended = amendment_count > 0 && resolved.blob_oid != latest.blob_oid;

        ArticleAmendmentStatus {
            resolved_in_force_date: if resolved.in_force.is_empty() {
                None
            } else {
                Some(resolved.in_force.clone())
            },
            resolved_commit_sha: Some(resolved.commit_sha.clone()),
            resolved_path_at_commit: Some(resolved.path_at_commit.clone()),
            predates_history: predates,
            amended_since: amended,
            amendment_count_since: amendment_count,
            latest_in_force_date: if latest.in_force.is_empty() {
                None
            } else {
                Some(latest.in_force.clone())
            },
        }
    }

    /// Fast batch lookup of amendment status as of `as_of_date` for cited articles in a judgment.
    pub fn get_articles_amendment_status_batch(
        &self,
        items: &[(String, String, Vec<String>)],
        as_of_date: &str,
    ) -> HashMap<(String, String), ArticleAmendmentStatus> {
        if !self.is_repo_ready() || items.is_empty() || as_of_date.is_empty() {
            return HashMap::new();
        }
        self.load_day_laws_index();
        let main_ref = self.get_main_ref();
        let head_sha = self.get_head_sha("main").unwrap_or(main_ref);

        let mut results = HashMap::new();
        let mut need_timeline = Vec::new();
        let mut seen = HashSet::new();

        for (law_path, file_name, hist_paths) in items {
            let pair = (law_path.clone(), file_name.clone());
            if !seen.insert(pair.clone()) {
                continue;
            }

            let cached_tl = self
                .caches
                .lock()
                .timeline
                .get(&(law_path.clone(), file_name.clone(), head_sha.clone()))
                .cloned();
            if let Some(tl) = cached_tl {
                results.insert(pair, Self::compute_status_from_timeline(&tl, as_of_date));
                continue;
            }

            let short_circuit = {
                let dl = self.day_laws.read();
                dl.main.get(law_path).and_then(|rows| {
                    if rows.is_empty() {
                        return None;
                    }
                    let earliest_law_date = &rows[0].in_force;
                    let latest_law_date = &rows[rows.len() - 1].in_force;
                    if !latest_law_date.is_empty() && latest_law_date.as_str() <= as_of_date {
                        return Some(ArticleAmendmentStatus {
                            resolved_in_force_date: Some(latest_law_date.clone()),
                            predates_history: false,
                            amended_since: false,
                            amendment_count_since: 0,
                            latest_in_force_date: Some(latest_law_date.clone()),
                            ..Default::default()
                        });
                    }
                    if rows.len() == 1 {
                        return Some(ArticleAmendmentStatus {
                            resolved_in_force_date: if earliest_law_date.is_empty() {
                                None
                            } else {
                                Some(earliest_law_date.clone())
                            },
                            predates_history: !earliest_law_date.is_empty()
                                && as_of_date < earliest_law_date.as_str(),
                            amended_since: false,
                            amendment_count_since: 0,
                            latest_in_force_date: if latest_law_date.is_empty() {
                                None
                            } else {
                                Some(latest_law_date.clone())
                            },
                            ..Default::default()
                        });
                    }
                    None
                })
            };

            if let Some(st) = short_circuit {
                results.insert(pair, st);
                continue;
            }

            need_timeline.push((law_path.clone(), file_name.clone(), hist_paths.clone()));
        }

        if !need_timeline.is_empty() {
            let timelines = self.get_article_timeline_batch(&need_timeline);
            for (law_path, file_name, _) in need_timeline {
                let pair = (law_path, file_name);
                let tl = timelines.get(&pair).map(Vec::as_slice).unwrap_or(&[]);
                results.insert(pair, Self::compute_status_from_timeline(tl, as_of_date));
            }
        }

        results
    }

    /// Resolve an article as of `target_date`, falling back to the earliest recorded revision
    /// with `predates_history = true` when `target_date` predates e-Gov history (Feature 1 Time-Travel Sync).
    pub fn resolve_file_at_date_with_fallback(
        &self,
        law_path: &str,
        file_name: &str,
        target_date: &str,
        historical_law_paths: &[String],
        compare_current: bool,
        current_disk_path: Option<&Path>,
    ) -> Option<ResolvedFileWithFallback> {
        self.load_day_laws_index();
        let is_future_mishiko = {
            let dl = self.day_laws.read();
            let main_latest = dl
                .main
                .get(law_path)
                .and_then(|r| r.last())
                .map(|r| r.in_force.as_str())
                .unwrap_or("");
            let has_mishiko = dl
                .mishiko
                .get(law_path)
                .map(|r| !r.is_empty())
                .unwrap_or(false);
            has_mishiko && !main_latest.is_empty() && target_date > main_latest
        };

        if is_future_mishiko {
            if let Some(resolved) = self.resolve_file_at_date(
                law_path,
                file_name,
                target_date,
                historical_law_paths,
            ) {
                return Some(ResolvedFileWithFallback {
                    content: resolved.content,
                    status: ArticleAmendmentStatus {
                        resolved_in_force_date: resolved.in_force_date.clone(),
                        resolved_commit_sha: resolved.commit_sha,
                        resolved_path_at_commit: None,
                        predates_history: false,
                        amended_since: false,
                        amendment_count_since: 0,
                        latest_in_force_date: resolved.in_force_date,
                    },
                });
            }
        }

        let req = vec![(
            law_path.to_string(),
            file_name.to_string(),
            historical_law_paths.to_vec(),
        )];
        let timelines = self.get_article_timeline_batch(&req);
        if let Some(timeline) = timelines.get(&(law_path.to_string(), file_name.to_string())) {
            if !timeline.is_empty() {
                let mut status = Self::compute_status_from_timeline(timeline, target_date);
                let mut content: Option<String> = None;
                if let (Some(sha), Some(path_at_commit)) = (
                    status.resolved_commit_sha.as_deref(),
                    status.resolved_path_at_commit.as_deref(),
                ) {
                    content = self
                        .read_file_at_ref(sha, path_at_commit)
                        .or_else(|| self.read_file_at_ref(sha, &format!("{law_path}/{file_name}")));
                }

                if let Some(text) = content {
                    if compare_current {
                        let current_text = current_disk_path
                            .filter(|p| p.is_file())
                            .and_then(|p| std::fs::read(p).ok())
                            .map(|b| String::from_utf8_lossy(&b).into_owned())
                            .or_else(|| {
                                timeline.last().and_then(|latest| {
                                    self.read_file_at_ref(
                                        &latest.commit_sha,
                                        &latest.path_at_commit,
                                    )
                                })
                            });
                        if let Some(curr) = current_text {
                            let differs = text.trim() != curr.trim();
                            status.amended_since = differs;
                            if differs && status.amendment_count_since == 0 {
                                status.amendment_count_since = 1;
                            } else if !differs {
                                status.amendment_count_since = 0;
                            }
                        }
                    } else {
                        status.amended_since = false;
                    }
                    return Some(ResolvedFileWithFallback {
                        content: text,
                        status,
                    });
                }
            }
        }

        // Direct date resolution fallback
        if let Some(resolved) =
            self.resolve_file_at_date(law_path, file_name, target_date, historical_law_paths)
        {
            return Some(ResolvedFileWithFallback {
                content: resolved.content,
                status: ArticleAmendmentStatus {
                    resolved_in_force_date: resolved.in_force_date.clone(),
                    resolved_commit_sha: resolved.commit_sha,
                    resolved_path_at_commit: None,
                    predates_history: false,
                    amended_since: false,
                    amendment_count_since: 0,
                    latest_in_force_date: resolved.in_force_date,
                },
            });
        }

        // Final fallback: file exists on disk with no git history -> show current with predates_history=true
        if let Some(disk_path) = current_disk_path.filter(|p| p.is_file()) {
            if let Ok(bytes) = std::fs::read(disk_path) {
                return Some(ResolvedFileWithFallback {
                    content: String::from_utf8_lossy(&bytes).into_owned(),
                    status: ArticleAmendmentStatus {
                        resolved_in_force_date: None,
                        resolved_commit_sha: None,
                        resolved_path_at_commit: None,
                        predates_history: true,
                        amended_since: false,
                        amendment_count_since: 0,
                        latest_in_force_date: None,
                    },
                });
            }
        }

        None
    }

    /// Read an article at a specific commit SHA (handling historical pre-2026-11-10 layout renames).
    pub fn read_file_at_sha(
        &self,
        sha: &str,
        law_path: &str,
        file_name: &str,
        historical_law_paths: &[String],
    ) -> (Option<String>, Option<CommitMetadata>) {
        let full_sha = self.get_full_sha(sha).unwrap_or_else(|| sha.to_string());
        let mut folder_iter = Vec::with_capacity(1 + historical_law_paths.len());
        folder_iter.push(law_path.to_string());
        folder_iter.extend(historical_law_paths.iter().cloned());
        let folders = dedup_preserve_order(folder_iter);

        let specs: Vec<String> = folders
            .iter()
            .map(|folder| format!("{full_sha}:{folder}/{file_name}"))
            .collect();
        let checks = self.cat_file_batch_check(&specs);

        let mut content = None;
        for (folder, chk) in folders.into_iter().zip(checks) {
            if chk.is_some() {
                content = self.read_file_at_ref(&full_sha, &format!("{folder}/{file_name}"));
                break;
            }
        }

        let meta = self
            .get_commit_metadata_batch(std::slice::from_ref(&full_sha))
            .remove(&full_sha);
        (content, meta)
    }

    // -----------------------------------------------------------------------
    // Chronological Blame
    // -----------------------------------------------------------------------

    /// Compute accurate per-line blame with amending law metadata.
    ///
    /// Replays chronological revisions via `data/day-laws.csv` (~15ms) so back-filled
    /// `Kind: correction` commits attribute every paragraph to its true amending law;
    /// falls back to `git blame --line-porcelain` when `day-laws.csv` is absent.
    pub fn get_article_blame(
        &self,
        law_path: &str,
        file_name: &str,
        historical_law_paths: &[String],
    ) -> ArticleBlameResponse {
        if !self.is_repo_ready() {
            return ArticleBlameResponse {
                law_path: law_path.to_string(),
                file: file_name.to_string(),
                lines: Vec::new(),
            };
        }

        let main_ref = self.get_main_ref();
        let head_sha = self.get_head_sha("main").unwrap_or_else(|| main_ref.clone());
        let cache_key = (law_path.to_string(), file_name.to_string(), head_sha);
        if let Some(cached) = self.caches.lock().blame.get(&cache_key).cloned() {
            return cached;
        }

        // Fast chronological blame via data/day-laws.csv
        if let Some(fast) =
            self.get_chronological_versions_fast(law_path, file_name, historical_law_paths)
        {
            let (ref records_asc, ref texts_asc) = *fast;
            if !records_asc.is_empty() {
                let disk_path = self.repo_dir.join(law_path).join(file_name);
                let current_text = if disk_path.is_file() {
                    std::fs::read(&disk_path)
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .unwrap_or_else(|_| texts_asc.last().cloned().unwrap_or_default())
                } else {
                    texts_asc.last().cloned().unwrap_or_default()
                };
                let current_lines: Vec<&str> = current_text.lines().collect();

                let mut prev_lines: Vec<&str> = texts_asc[0].lines().collect();
                let mut owners: Vec<usize> = vec![0usize; prev_lines.len()];

                for (rev_idx, rev_text) in texts_asc
                    .iter()
                    .enumerate()
                    .take(records_asc.len())
                    .skip(1)
                {
                    let curr_lines: Vec<&str> = rev_text.lines().collect();
                    let mut new_owners: Vec<usize> = vec![rev_idx; curr_lines.len()];
                    let diff = TextDiff::from_slices(&prev_lines, &curr_lines);
                    for op in diff.ops() {
                        if let SimDiffOp::Equal {
                            old_index,
                            new_index,
                            len,
                        } = *op
                        {
                            new_owners[new_index..new_index + len]
                                .copy_from_slice(&owners[old_index..old_index + len]);
                        }
                    }
                    prev_lines = curr_lines;
                    owners = new_owners;
                }

                // Align to current working-tree file if it differs slightly
                if prev_lines != current_lines {
                    let last_idx = records_asc.len() - 1;
                    let mut final_owners: Vec<usize> = vec![last_idx; current_lines.len()];
                    let diff = TextDiff::from_slices(&prev_lines, &current_lines);
                    for op in diff.ops() {
                        if let SimDiffOp::Equal {
                            old_index,
                            new_index,
                            len,
                        } = *op
                        {
                            final_owners[new_index..new_index + len]
                                .copy_from_slice(&owners[old_index..old_index + len]);
                        }
                    }
                    owners = final_owners;
                }

                let blame_lines: Vec<BlameLine> = owners
                    .into_iter()
                    .enumerate()
                    .map(|(i, rev_idx)| {
                        let meta = &records_asc[rev_idx].meta;
                        BlameLine {
                            line_no: (i + 1) as i32,
                            commit_sha: meta.sha.clone(),
                            author: meta.author.clone(),
                            in_force: meta.in_force.clone(),
                            promulgated: meta.promulgated.clone(),
                            is_initial_egov: meta.is_initial_egov(),
                            amending_laws: meta.amending_laws.clone(),
                            summary: meta.subject.clone(),
                        }
                    })
                    .collect();

                let response = ArticleBlameResponse {
                    law_path: law_path.to_string(),
                    file: file_name.to_string(),
                    lines: blame_lines,
                };
                self.caches.lock().blame.put(cache_key, response.clone());
                return response;
            }
        }

        // Fallback: git blame --line-porcelain
        let rel_path = format!("{law_path}/{file_name}");
        let Some(res) = self.run_git(&["blame", "--line-porcelain", &main_ref, "--", &rel_path])
        else {
            return ArticleBlameResponse {
                law_path: law_path.to_string(),
                file: file_name.to_string(),
                lines: Vec::new(),
            };
        };
        if !res.status.success() {
            return ArticleBlameResponse {
                law_path: law_path.to_string(),
                file: file_name.to_string(),
                lines: Vec::new(),
            };
        }

        let stdout = String::from_utf8_lossy(&res.stdout);
        let mut raw_lines: Vec<(i32, String, String, String)> = Vec::new();
        let mut cur_sha = String::new();
        let mut cur_line_no = 0i32;
        let mut cur_author = String::new();
        let mut cur_summary = String::new();

        for line in stdout.lines() {
            if line.starts_with('\t') {
                if !cur_sha.is_empty() && cur_line_no > 0 {
                    raw_lines.push((
                        cur_line_no,
                        std::mem::take(&mut cur_sha),
                        std::mem::take(&mut cur_author),
                        std::mem::take(&mut cur_summary),
                    ));
                } else {
                    cur_sha.clear();
                    cur_author.clear();
                    cur_summary.clear();
                }
                cur_line_no = 0;
                continue;
            }
            if let Some(hm) = blame_header_re().captures(line) {
                cur_sha = hm[1].to_string();
                cur_line_no = hm[2].parse::<i32>().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("author ") {
                cur_author = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("summary ") {
                cur_summary = rest.trim().to_string();
            }
        }

        let shas: Vec<String> = raw_lines.iter().map(|(_, s, _, _)| s.clone()).collect();
        let meta_map = self.get_commit_metadata_batch(&shas);

        let blame_lines: Vec<BlameLine> = raw_lines
            .into_iter()
            .map(|(line_no, sha, author, summary)| {
                if let Some(meta) = meta_map.get(&sha) {
                    BlameLine {
                        line_no,
                        commit_sha: sha,
                        author: meta.author.clone(),
                        in_force: meta.in_force.clone(),
                        promulgated: meta.promulgated.clone(),
                        is_initial_egov: meta.is_initial_egov(),
                        amending_laws: meta.amending_laws.clone(),
                        summary: meta.subject.clone(),
                    }
                } else {
                    BlameLine {
                        line_no,
                        commit_sha: sha,
                        author,
                        in_force: None,
                        promulgated: None,
                        is_initial_egov: false,
                        amending_laws: Vec::new(),
                        summary,
                    }
                }
            })
            .collect();

        let response = ArticleBlameResponse {
            law_path: law_path.to_string(),
            file: file_name.to_string(),
            lines: blame_lines,
        };
        self.caches.lock().blame.put(cache_key, response.clone());
        response
    }

    // -----------------------------------------------------------------------
    // Mishiko (Upcoming Un-enforced Amendments) Index
    // -----------------------------------------------------------------------

    /// Compute and cache single-pass diff + commit metadata between `main` and `mishiko`.
    pub fn build_mishiko_index<F>(
        &self,
        resolve_rel_path: F,
        old_to_new_paths: &HashMap<String, String>,
    ) -> Arc<MishikoIndex>
    where
        F: Fn(&str) -> Option<(String, String)>,
    {
        let main_ref = self.get_main_ref();
        let mishiko_ref = self.get_mishiko_ref();
        let main_head = self.get_head_sha("main").unwrap_or_default();
        let mishiko_head = self.get_head_sha("mishiko").unwrap_or_default();

        {
            let caches = self.caches.lock();
            if let Some(ref existing) = caches.mishiko_index {
                if existing.main_head == main_head && existing.mishiko_head == mishiko_head {
                    return Arc::clone(existing);
                }
            }
        }

        let Some(mishiko_ref) = mishiko_ref else {
            let idx = Arc::new(MishikoIndex {
                main_head,
                mishiko_head,
                ..Default::default()
            });
            self.caches.lock().mishiko_index = Some(Arc::clone(&idx));
            return idx;
        };
        if !self.is_repo_ready() {
            let idx = Arc::new(MishikoIndex {
                main_head,
                mishiko_head,
                ..Default::default()
            });
            self.caches.lock().mishiko_index = Some(Arc::clone(&idx));
            return idx;
        }

        self.load_day_laws_index();
        let range = format!("{main_ref}..{mishiko_ref}");
        let fmt = format!(
            "--format={RECORD_SEP}%H{FIELD_SEP}%an{FIELD_SEP}%aI{FIELD_SEP}%s{FIELD_SEP}%b{FIELD_SEP}__END_META__"
        );

        // Run git diff --name-status and single-pass git log concurrently
        let (diff_res, log_res) = std::thread::scope(|s| {
            let range_ref = &range;
            let fmt_ref = &fmt;
            let diff_handle = s.spawn(move || {
                self.run_git(&["diff", "--name-status", "--no-renames", range_ref])
            });
            let log_handle = s.spawn(move || {
                self.run_git(&[
                    "log",
                    "--no-merges",
                    "--invert-grep",
                    "--grep=^Kind: documentation",
                    "--name-only",
                    fmt_ref,
                    range_ref,
                ])
            });
            (
                diff_handle.join().ok().flatten(),
                log_handle.join().ok().flatten(),
            )
        });

        // 1. Parse changed files between main and mishiko
        let mut changed_status: HashMap<String, String> = HashMap::new();
        if let Some(diff_res) = diff_res {
            if diff_res.status.success() {
                let stdout = String::from_utf8_lossy(&diff_res.stdout);
                for line in stdout.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let parts: Vec<&str> = line.split('\t').collect();
                    if parts.len() < 2 {
                        continue;
                    }
                    let status = parts[0].chars().next().unwrap_or('M').to_string();
                    let rel_p = parts[parts.len() - 1].trim();
                    if !rel_p.ends_with(".md") {
                        continue;
                    }
                    changed_status.insert(rel_p.to_string(), status);
                }
            }
        }

        // 2. Parse single-pass non-merge, non-documentation commit scan on main..mishiko
        let mut file_meta: HashMap<String, CommitMetadata> = HashMap::new();
        if let Some(log_res) = log_res {
            if log_res.status.success() {
                let stdout = String::from_utf8_lossy(&log_res.stdout);
                let marker = format!("{FIELD_SEP}__END_META__");
                let dl = self.day_laws.read();

                for raw_chunk in stdout.split(RECORD_SEP) {
                    let chunk = raw_chunk.trim_matches('\n');
                    if chunk.is_empty() {
                        continue;
                    }
                    let Some((meta_part, files_part)) = chunk.split_once(&marker) else {
                        continue;
                    };
                    let parts: Vec<&str> = meta_part.splitn(5, FIELD_SEP).collect();
                    if parts.len() < 5 {
                        continue;
                    }
                    let mut meta =
                        parse_commit_metadata(parts[0], parts[1], parts[2], parts[3], parts[4]);
                    if meta.is_documentation() {
                        continue;
                    }
                    if meta.amending_laws.is_empty() {
                        if let Some(dl_row) = dl.by_commit.get(&meta.sha) {
                            if !dl_row.amending_laws.is_empty() {
                                meta.amending_laws = dl_row.amending_laws.clone();
                            }
                        }
                    }

                    for f_line in files_part.lines() {
                        let raw_fp = f_line.trim();
                        if raw_fp.is_empty() || !raw_fp.ends_with(".md") {
                            continue;
                        }
                        let mut fp = raw_fp.to_string();
                        if !changed_status.contains_key(&fp) && !old_to_new_paths.is_empty() {
                            if let Some((first_seg, rest)) = fp.split_once('/') {
                                if let Some(mapped) = old_to_new_paths.get(first_seg) {
                                    fp = format!("{mapped}/{rest}");
                                }
                            }
                        }
                        if !changed_status.contains_key(&fp) {
                            continue;
                        }
                        let should_insert = match file_meta.get(&fp) {
                            None => true,
                            Some(existing) => match (&meta.in_force, &existing.in_force) {
                                (Some(new_d), None) if !new_d.is_empty() => true,
                                (Some(new_d), Some(old_d)) if new_d > old_d => true,
                                _ => false,
                            },
                        };
                        if should_insert {
                            file_meta.insert(fp, meta.clone());
                        }
                    }
                }
            }
        }

        // 3. Group into MishikoIndex by law_path
        let mut by_law: HashMap<String, MishikoLawEntry> = HashMap::new();
        let mut total_articles = 0usize;

        for (rel_p, status) in changed_status {
            let Some((law_path, rel_file)) = resolve_rel_path(&rel_p) else {
                continue;
            };
            let base_name = Path::new(&rel_file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&rel_file);
            if is_skip_toc_name(base_name) {
                continue;
            }

            let meta = file_meta.get(&rel_p);
            let amending_law = meta.and_then(|m| {
                if let Some(first) = m.amending_laws.first() {
                    Some(first.clone())
                } else if !m.author.is_empty() {
                    Some(en_suffix_re().replace(&m.author, "").trim().to_string())
                } else {
                    None
                }
            });

            let change = MishikoFileChange {
                law_path: law_path.clone(),
                file: rel_file.clone(),
                repo_rel_path: rel_p,
                status,
                commit_sha: meta.map(|m| m.sha.clone()),
                in_force_date: meta.and_then(|m| m.in_force.clone()),
                promulgated_date: meta.and_then(|m| m.promulgated.clone()),
                date_note: meta.and_then(|m| m.date_note.clone()),
                amending_law,
            };

            let entry = by_law
                .entry(law_path.clone())
                .or_insert_with(|| MishikoLawEntry {
                    law_path: law_path.clone(),
                    ..Default::default()
                });

            if let Some(ref ch_date) = change.in_force_date {
                let is_earlier = entry
                    .earliest_in_force
                    .as_deref()
                    .map(|cur| ch_date.as_str() < cur)
                    .unwrap_or(true);
                if is_earlier {
                    entry.earliest_in_force = Some(ch_date.clone());
                    entry.date_note = change.date_note.clone();
                    entry.amending_law = change.amending_law.clone();
                }
            } else if entry.date_note.is_none() && change.date_note.is_some() {
                entry.date_note = change.date_note.clone();
                if entry.amending_law.is_none() {
                    entry.amending_law = change.amending_law.clone();
                }
            } else if entry.amending_law.is_none() && change.amending_law.is_some() {
                entry.amending_law = change.amending_law.clone();
            }

            entry.files.insert(rel_file, change);
            total_articles += 1;
        }

        let total_laws = by_law.len();
        let idx = Arc::new(MishikoIndex {
            main_head,
            mishiko_head,
            by_law,
            total_laws,
            total_articles,
        });
        self.caches.lock().mishiko_index = Some(Arc::clone(&idx));
        idx
    }

    pub fn get_mishiko_summary_for_file(
        &self,
        law_path: &str,
        file_name: &str,
        mishiko_index: &MishikoIndex,
    ) -> Option<MishikoSummary> {
        let change = mishiko_index.by_law.get(law_path)?.files.get(file_name)?;
        Some(MishikoSummary {
            in_force_date: change.in_force_date.clone(),
            date_note: change.date_note.clone(),
            amending_law: change.amending_law.clone(),
        })
    }

    /// Build full `ArticleMishikoResponse` including structured diff between `main` and `mishiko`.
    pub fn get_article_mishiko(
        &self,
        law_path: &str,
        file_name: &str,
        mishiko_index: &MishikoIndex,
    ) -> ArticleMishikoResponse {
        let Some(change) = mishiko_index
            .by_law
            .get(law_path)
            .and_then(|e| e.files.get(file_name))
        else {
            return ArticleMishikoResponse {
                law_path: law_path.to_string(),
                file: file_name.to_string(),
                has_changes: false,
                ..Default::default()
            };
        };

        let main_text = if change.status != "A" {
            let disk_path = self.repo_dir.join(law_path).join(file_name);
            if disk_path.is_file() {
                std::fs::read(&disk_path)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default()
            } else {
                let main_ref = self.get_main_ref();
                self.read_file_at_ref(&main_ref, &change.repo_rel_path)
                    .unwrap_or_default()
            }
        } else {
            String::new()
        };

        let mishiko_text = if change.status != "D" {
            self.get_mishiko_ref()
                .and_then(|m_ref| self.read_file_at_ref(&m_ref, &change.repo_rel_path))
                .unwrap_or_default()
        } else {
            String::new()
        };

        let to_label = match &change.in_force_date {
            Some(d) => format!("施行予定 ({d})"),
            None => "施行予定 (mishiko)".to_string(),
        };

        let diff = compute_article_diff(
            law_path,
            file_name,
            &main_text,
            &mishiko_text,
            "現行 (main)",
            &to_label,
            self.get_head_sha("main"),
            change
                .commit_sha
                .clone()
                .or_else(|| self.get_head_sha("mishiko")),
        );

        ArticleMishikoResponse {
            law_path: law_path.to_string(),
            file: file_name.to_string(),
            has_changes: true,
            status: Some(change.status.clone()),
            in_force_date: change.in_force_date.clone(),
            promulgated_date: change.promulgated_date.clone(),
            date_note: change.date_note.clone(),
            amending_law: change.amending_law.clone(),
            commit_sha: change.commit_sha.clone(),
            diff: Some(diff),
        }
    }

    // -----------------------------------------------------------------------
    // Async spawn_blocking Wrappers for Axum Handlers
    // -----------------------------------------------------------------------

    pub async fn get_article_history_async(
        self: &Arc<Self>,
        law_path: String,
        file_name: String,
        historical_law_paths: Vec<String>,
    ) -> AppResult<ArticleHistoryResponse> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            this.get_article_history(&law_path, &file_name, &historical_law_paths)
        })
        .await
        .map_err(|e| AppError::Internal(format!("Git history task failed: {e}")))
    }

    pub async fn get_article_blame_async(
        self: &Arc<Self>,
        law_path: String,
        file_name: String,
        historical_law_paths: Vec<String>,
    ) -> AppResult<ArticleBlameResponse> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            this.get_article_blame(&law_path, &file_name, &historical_law_paths)
        })
        .await
        .map_err(|e| AppError::Internal(format!("Git blame task failed: {e}")))
    }

    pub async fn resolve_file_at_date_async(
        self: &Arc<Self>,
        law_path: String,
        file_name: String,
        target_date: String,
        historical_law_paths: Vec<String>,
    ) -> AppResult<Option<ResolvedFileAtDate>> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            this.resolve_file_at_date(&law_path, &file_name, &target_date, &historical_law_paths)
        })
        .await
        .map_err(|e| AppError::Internal(format!("Git time-travel task failed: {e}")))
    }

    pub async fn resolve_file_at_date_with_fallback_async(
        self: &Arc<Self>,
        law_path: String,
        file_name: String,
        target_date: String,
        historical_law_paths: Vec<String>,
        compare_current: bool,
        current_disk_path: Option<PathBuf>,
    ) -> AppResult<Option<ResolvedFileWithFallback>> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            this.resolve_file_at_date_with_fallback(
                &law_path,
                &file_name,
                &target_date,
                &historical_law_paths,
                compare_current,
                current_disk_path.as_deref(),
            )
        })
        .await
        .map_err(|e| AppError::Internal(format!("Git time-travel fallback task failed: {e}")))
    }
}
