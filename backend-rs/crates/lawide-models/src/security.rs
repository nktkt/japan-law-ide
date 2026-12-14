//! Strict input validation helpers to prevent path traversal, command injection, and SSRF.
//!
//! 1:1 Rust port of `backend/app/services/security.py`, plus comparative-law and
//! LLM provider URL validators from `comparative_service.py` and `assistant_service.py`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use url::{Host, Url};

use crate::error::{AppError, AppResult};

fn sha_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9a-fA-F]{4,40}$").unwrap())
}

fn date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap())
}

fn control_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\x00-\x1f\x7f]").unwrap())
}

fn case_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9A-Za-z][0-9A-Za-z_-]{0,127}$").unwrap())
}

fn safe_path_seg_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9._-]+$").unwrap())
}

fn safe_jurisdiction_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-z0-9/_-]+$").unwrap())
}

const ALLOWED_BRANCHES: &[&str] = &["main", "mishiko"];

const BLOCKED_METADATA_HOSTS: &[&str] = &[
    "169.254.169.254",
    "metadata.google.internal",
    "metadata.goog",
    "metadata.azure.internal",
    "instance-data",
    "instance-data.ec2.internal",
];

/// Cloud instance-metadata addresses that live outside the link-local ranges.
const BLOCKED_METADATA_IPS: &[IpAddr] = &[
    // Alibaba Cloud ECS metadata service.
    IpAddr::V4(Ipv4Addr::new(100, 100, 100, 200)),
    // AWS IMDS over IPv6.
    IpAddr::V6(Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254)),
];

/// Whether `ip` is an address an outbound provider request must never reach:
/// link-local ranges (`169.254.0.0/16`, `fe80::/10` — where every major cloud serves its
/// instance metadata / credential endpoints), known metadata addresses, multicast and
/// broadcast. IPv4-mapped IPv6 addresses are unwrapped first. Loopback and private LAN
/// ranges stay allowed because local model servers (Ollama, LM Studio) live there.
pub fn is_blocked_outbound_ip(ip: IpAddr) -> bool {
    let ip = match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
        v4 => v4,
    };
    if BLOCKED_METADATA_IPS.contains(&ip) {
        return true;
    }
    match ip {
        IpAddr::V4(v4) => v4.is_link_local() || v4.is_broadcast() || v4.is_multicast(),
        IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80 || v6.is_multicast(),
    }
}

const LOOPBACK_HOSTS: &[&str] = &["127.0.0.1", "localhost", "::1", "[::1]"];

/// Validate relative slash-separated segments (no traversal, control chars, `.git`, or option flags).
pub fn validate_rel_segments(raw: &str, field_name: &str) -> AppResult<String> {
    if raw.is_empty() {
        return Err(AppError::BadRequest(format!("Missing {field_name}")));
    }
    if control_re().is_match(raw) {
        return Err(AppError::BadRequest(format!(
            "Invalid characters in {field_name}"
        )));
    }
    if raw.contains('\\') || raw.starts_with('/') || raw.starts_with('-') {
        return Err(AppError::BadRequest(format!(
            "Invalid path format in {field_name}"
        )));
    }

    let cleaned = raw.trim_matches('/');
    if cleaned.is_empty() {
        return Err(AppError::BadRequest(format!("Empty {field_name}")));
    }

    let parts: Vec<&str> = cleaned.split('/').collect();
    for part in &parts {
        if part.is_empty() || *part == "." || *part == ".." || part.starts_with(".git") {
            return Err(AppError::BadRequest(format!(
                "Path traversal rejected in {field_name}"
            )));
        }
    }
    Ok(parts.join("/"))
}

/// Lexically normalize a path without touching the filesystem.
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolve `path` similarly to Python's `Path.resolve(strict=False)`:
/// canonicalizes the longest existing ancestor to defeat symlink escapes,
/// then appends the remaining non-existent tail components.
fn resolve_soft(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }

    let mut cur = path.to_path_buf();
    let mut tail = Vec::new();
    while let Some(name) = cur.file_name().map(|s| s.to_os_string()) {
        tail.push(name);
        if !cur.pop() {
            break;
        }
        if let Ok(canon) = std::fs::canonicalize(&cur) {
            let mut resolved = canon;
            for seg in tail.into_iter().rev() {
                resolved.push(seg);
            }
            return resolved;
        }
    }
    lexical_normalize(path)
}

fn resolve_inside(base_dir: &Path, normalized_rel: &str, err_msg: &str) -> AppResult<PathBuf> {
    let base = resolve_soft(base_dir);
    let candidate = resolve_soft(&base.join(normalized_rel));
    if !candidate.starts_with(&base) {
        return Err(AppError::BadRequest(err_msg.to_string()));
    }
    Ok(candidate)
}

/// Longest `law` / `file` parameter accepted (bytes). Real corpus paths are far shorter.
const MAX_REPO_PATH_PARAM_LEN: usize = 512;

/// Reject git pathspec metacharacters in law-repository paths.
///
/// The law corpus never uses `* ? [ ]` in tracked paths, while git would treat them as glob
/// patterns (`law=*&file=*.md` matches the whole repository) and a leading `:` as pathspec
/// magic. Git is also invoked with `--literal-pathspecs`; this is the matching input check.
fn reject_pathspec_metachars(normalized: &str, field_name: &str) -> AppResult<()> {
    if normalized.len() > MAX_REPO_PATH_PARAM_LEN {
        return Err(AppError::BadRequest(format!("{field_name} is too long")));
    }
    let has_glob = normalized.contains(['*', '?', '[', ']']);
    let has_magic = normalized.split('/').any(|part| part.starts_with(':'));
    if has_glob || has_magic {
        return Err(AppError::BadRequest(format!(
            "Invalid characters in {field_name}"
        )));
    }
    Ok(())
}

/// Validate `law` query parameter and ensure resolved path stays inside `repo_dir`.
pub fn validate_law_path(
    law_path: &str,
    repo_dir: &Path,
    require_exists: bool,
) -> AppResult<(String, PathBuf)> {
    let normalized = validate_rel_segments(law_path, "law")?;
    reject_pathspec_metachars(&normalized, "law")?;
    let candidate = resolve_inside(repo_dir, &normalized, "Invalid law path")?;

    if require_exists && !candidate.is_dir() {
        return Err(AppError::NotFound(format!("Law not found: {normalized}")));
    }
    Ok((normalized, candidate))
}

/// Validate `file` query parameter and ensure resolved path stays inside `law_dir`.
pub fn validate_article_file(
    law_dir: &Path,
    file_name: &str,
    require_exists: bool,
) -> AppResult<(String, PathBuf)> {
    let normalized = validate_rel_segments(file_name, "file")?;
    reject_pathspec_metachars(&normalized, "file")?;
    if !normalized.ends_with(".md") {
        return Err(AppError::BadRequest(
            "Only .md article files are allowed".to_string(),
        ));
    }

    let candidate = resolve_inside(law_dir, &normalized, "Invalid file path")?;
    if require_exists && !candidate.is_file() {
        return Err(AppError::NotFound(format!(
            "Article file not found: {normalized}"
        )));
    }
    Ok((normalized, candidate))
}

/// Return `raw` only when it is an absolute `http(s)` URL.
///
/// Link targets derived from repository data (commit trailers, upstream API payloads) are
/// rendered as `<a href>` by the SPA; anything else (`javascript:`, `data:`, relative paths)
/// is dropped here so it can never become a clickable link.
pub fn safe_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).ok()?;
    (matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some())
        .then(|| trimmed.to_string())
}

/// Validate a git commit SHA (4..=40 hex chars).
pub fn validate_git_sha(sha: &str, field_name: &str) -> AppResult<String> {
    if sha.is_empty() || !sha_re().is_match(sha) {
        return Err(AppError::BadRequest(format!(
            "Invalid git SHA for {field_name}"
        )));
    }
    Ok(sha.to_string())
}

/// Validate ISO date string (`YYYY-MM-DD`).
pub fn validate_iso_date(date_str: &str, field_name: &str) -> AppResult<String> {
    if date_str.is_empty() || !date_re().is_match(date_str) {
        return Err(AppError::BadRequest(format!(
            "Invalid date format (expected YYYY-MM-DD) for {field_name}"
        )));
    }
    Ok(date_str.to_string())
}

/// Validate optional ISO date string (`YYYY-MM-DD`).
pub fn validate_optional_date(date_str: Option<&str>) -> AppResult<Option<String>> {
    let Some(raw) = date_str else {
        return Ok(None);
    };
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return Ok(None);
    }
    if !date_re().is_match(cleaned) {
        return Err(AppError::BadRequest(
            "Invalid date format (expected YYYY-MM-DD)".to_string(),
        ));
    }
    Ok(Some(cleaned.to_string()))
}

/// Validate branch name (`main` or `mishiko`).
pub fn validate_branch(branch: &str) -> AppResult<String> {
    if !ALLOWED_BRANCHES.contains(&branch) {
        return Err(AppError::BadRequest(
            "Branch must be 'main' or 'mishiko'".to_string(),
        ));
    }
    Ok(branch.to_string())
}

/// Validate `id` query parameter for case lookup (rejects traversal/control chars).
pub fn validate_case_id(case_id: &str) -> AppResult<String> {
    if case_id.is_empty() {
        return Err(AppError::BadRequest("Missing case id".to_string()));
    }
    if control_re().is_match(case_id) {
        return Err(AppError::BadRequest(
            "Invalid characters in case id".to_string(),
        ));
    }
    let cleaned = case_id.trim();
    if !case_id_re().is_match(cleaned) || cleaned.contains("..") {
        return Err(AppError::BadRequest("Invalid case id format".to_string()));
    }
    Ok(cleaned.to_string())
}

/// Validate `path` query parameter and ensure resolved path stays inside `caselaw_repo_dir`.
pub fn validate_case_path(
    case_path: &str,
    caselaw_repo_dir: &Path,
    require_exists: bool,
) -> AppResult<(String, PathBuf)> {
    let normalized = validate_rel_segments(case_path, "path")?;
    if !normalized.ends_with(".txt") {
        return Err(AppError::BadRequest(
            "Only .txt judgment files are allowed".to_string(),
        ));
    }

    let candidate = resolve_inside(caselaw_repo_dir, &normalized, "Invalid case path")?;
    if require_exists && !candidate.is_file() {
        return Err(AppError::NotFound(format!(
            "Case file not found: {normalized}"
        )));
    }
    Ok((normalized, candidate))
}

/// Validate a `lexifina/global-law` provision path (rejects traversal/SSRF/injection).
pub fn validate_global_law_path(path: &str) -> AppResult<String> {
    if path.is_empty() {
        return Err(AppError::BadRequest("Missing provision path".to_string()));
    }
    let raw = path.trim();
    if raw.is_empty() {
        return Err(AppError::BadRequest("Missing provision path".to_string()));
    }
    if raw.len() > 300 {
        return Err(AppError::BadRequest(
            "Provision path is too long".to_string(),
        ));
    }
    if raw.chars().any(|ch| {
        matches!(
            ch,
            '\x00' | '\r' | '\n' | '\t' | ' ' | '\\' | ':' | '?' | '#' | '@' | '%'
        )
    }) {
        return Err(AppError::BadRequest(
            "Invalid characters in provision path".to_string(),
        ));
    }
    if raw.starts_with('/') || raw.ends_with('/') || raw.contains("..") {
        return Err(AppError::BadRequest(
            "Path traversal or absolute path rejected".to_string(),
        ));
    }

    let parts: Vec<&str> = raw.split('/').collect();
    if parts.len() < 2 {
        return Err(AppError::BadRequest(
            "Provision path must include jurisdiction and file path".to_string(),
        ));
    }
    for part in &parts {
        if part.is_empty() || *part == "." || *part == ".." || !safe_path_seg_re().is_match(part) {
            return Err(AppError::BadRequest(format!(
                "Invalid path segment: {part:?}"
            )));
        }
    }
    Ok(parts.join("/"))
}

/// Validate a jurisdiction slug (e.g. `united-states`, `european-union`, `germany`).
pub fn validate_jurisdiction_id(jurisdiction: &str) -> AppResult<String> {
    let raw = jurisdiction.trim().to_ascii_lowercase();
    if raw.is_empty() {
        return Err(AppError::BadRequest("Missing jurisdiction".to_string()));
    }
    if raw.len() > 80 || raw.contains("..") || raw.starts_with('/') || raw.ends_with('/') {
        return Err(AppError::BadRequest(
            "Invalid jurisdiction format".to_string(),
        ));
    }
    if !safe_jurisdiction_re().is_match(&raw) {
        return Err(AppError::BadRequest(
            "Invalid characters in jurisdiction".to_string(),
        ));
    }
    Ok(raw)
}

/// Validate optional LLM provider `base_url` (strictly http/https only, no SSRF metadata or embedded creds).
pub fn validate_provider_base_url(raw_url: &str) -> AppResult<String> {
    let cleaned = raw_url.trim();
    if cleaned.is_empty() {
        return Ok(String::new());
    }
    if control_re().is_match(cleaned) || cleaned.chars().any(|c| c.is_whitespace()) {
        return Err(AppError::BadRequest(
            "Invalid characters in base_url".to_string(),
        ));
    }
    if cleaned.len() > 512 {
        return Err(AppError::BadRequest("base_url is too long".to_string()));
    }

    let parsed = Url::parse(cleaned)
        .map_err(|_| AppError::BadRequest("base_url must be a valid URL".to_string()))?;

    let scheme = parsed.scheme().to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(AppError::BadRequest(
            "base_url must use http:// or https:// scheme".to_string(),
        ));
    }

    let blocked = match parsed.host() {
        None => {
            return Err(AppError::BadRequest(
                "base_url must include a valid host".to_string(),
            ));
        }
        Some(Host::Ipv4(v4)) => is_blocked_outbound_ip(IpAddr::V4(v4)),
        Some(Host::Ipv6(v6)) => is_blocked_outbound_ip(IpAddr::V6(v6)),
        Some(Host::Domain(domain)) => {
            // `metadata.google.internal.` (FQDN form) must not slip past the name check.
            let hostname = domain.trim_end_matches('.').to_ascii_lowercase();
            if hostname.is_empty() {
                return Err(AppError::BadRequest(
                    "base_url must include a valid host".to_string(),
                ));
            }
            BLOCKED_METADATA_HOSTS.contains(&hostname.as_str())
        }
    };
    if blocked {
        return Err(AppError::BadRequest(
            "Metadata host is not permitted in base_url".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::BadRequest(
            "Embedded credentials in base_url are not allowed".to_string(),
        ));
    }
    // API paths are appended to the base URL verbatim: a `?query` or `#fragment` would swallow
    // them and let the caller choose the exact request path on an arbitrary host.
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(AppError::BadRequest(
            "base_url must not contain a query string or fragment".to_string(),
        ));
    }

    Ok(cleaned.trim_end_matches('/').to_string())
}

/// Check whether a URL targets loopback (`127.0.0.1`, `localhost`, `::1`).
pub fn is_loopback_url(url_str: &str) -> bool {
    let Ok(parsed) = Url::parse(url_str) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lowered = host.to_ascii_lowercase();
    LOOPBACK_HOSTS.contains(&lowered.as_str())
}
