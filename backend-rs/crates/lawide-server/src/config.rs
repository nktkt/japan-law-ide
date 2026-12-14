//! Environment-based configuration for `lawide-server` and `lawide-ingest`.

use std::env;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

pub const DEFAULT_HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 8000;
pub const DEFAULT_DATABASE_URL: &str = "postgres://lawide:lawide@127.0.0.1:5433/lawide";
pub const DEFAULT_JAPAN_LAW_REPO_DIR: &str = "data/japan-law";
pub const DEFAULT_JAPAN_LAW_CASELAW_REPO_DIR: &str = "data/japan-law-caselaw";
pub const DEFAULT_FRONTEND_DIST_DIR: &str = "frontend/dist";
pub const DEFAULT_GLOSSARY_JSON_PATH: &str = "backend-rs/data/legal_glossary_en.json";
pub const DEFAULT_SQLITE_CACHE_DIR: &str = "backend/cache";

fn looks_like_project_root(dir: &Path) -> bool {
    dir.join("data").join("japan-law").is_dir()
        || (dir.join("backend-rs").is_dir() && dir.join("frontend").is_dir())
}

/// Resolve the LawIDE repository root without embedding developer machine paths:
/// 1. `LAWIDE_ROOT_DIR` if explicitly set.
/// 2. Current working directory (or its parent if invoked inside `backend-rs/`).
/// 3. Ancestors of the running executable (handles `backend-rs/target/release/lawide-server`).
/// 4. Fallback to `.` (relative paths resolved from current directory).
pub fn resolve_project_root() -> PathBuf {
    if let Some(raw) = env_non_empty("LAWIDE_ROOT_DIR") {
        return PathBuf::from(raw);
    }

    if let Ok(cwd) = env::current_dir() {
        if looks_like_project_root(&cwd) {
            return cwd;
        }
        if let Some(parent) = cwd.parent() {
            if looks_like_project_root(parent) {
                return parent.to_path_buf();
            }
        }
    }

    if let Ok(exe) = env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            if looks_like_project_root(ancestor) {
                return ancestor.to_path_buf();
            }
        }
    }

    PathBuf::from(".")
}

/// Canonical CORS origins matching Python `backend/app/config.py`.
pub const CORS_ORIGINS: &[&str] = &[
    "http://localhost:5173",
    "http://127.0.0.1:5173",
    "http://localhost:4173",
    "http://127.0.0.1:4173",
    "http://localhost:8000",
    "http://127.0.0.1:8000",
];

/// Canonical Japanese law kind labels matching `lexifina/japan-law`.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "constitution" => "憲法",
        "act" => "法律",
        "cabinet-order" => "政令",
        "imperial-ordinance" => "勅令",
        "dajokan-proclamation" => "太政官布告",
        "dajokan-notice" => "太政官達",
        "ministerial-ordinance" => "府省令",
        "rule" => "規則",
        "regulation" => "規程",
        "pm-decision" => "内閣総理大臣決定",
        _ => "その他",
    }
}

pub fn is_known_kind(kind: &str) -> bool {
    matches!(
        kind,
        "constitution"
            | "act"
            | "cabinet-order"
            | "imperial-ordinance"
            | "dajokan-proclamation"
            | "dajokan-notice"
            | "ministerial-ordinance"
            | "rule"
            | "regulation"
            | "pm-decision"
            | "other"
    )
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub japan_law_repo_dir: PathBuf,
    pub caselaw_repo_dir: PathBuf,
    pub frontend_dist_dir: PathBuf,
    pub glossary_json_path: PathBuf,
    pub sqlite_cache_dir: PathBuf,
    pub auth_enabled: bool,
    /// Extra host names accepted in the `Host` header (`LAWIDE_ALLOWED_HOSTS`, comma-separated).
    /// IP literals and `localhost` are always accepted; `*` disables the check.
    pub allowed_hosts: Vec<String>,
    /// Extra browser origins trusted for CORS and state-changing requests
    /// (`LAWIDE_ALLOWED_ORIGINS`, comma-separated `scheme://host[:port]`).
    pub allowed_origins: Vec<String>,
}

impl ServerConfig {
    pub fn from_env() -> Self {
        let root = resolve_project_root();
        let host = env_non_empty("HOST").unwrap_or_else(|| DEFAULT_HOST.to_string());
        let port = env_non_empty("PORT")
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(DEFAULT_PORT);
        let database_url =
            env_non_empty("DATABASE_URL").unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());
        let japan_law_repo_dir = env_non_empty("JAPAN_LAW_REPO_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join(DEFAULT_JAPAN_LAW_REPO_DIR));
        let caselaw_repo_dir = env_non_empty("JAPAN_LAW_CASELAW_REPO_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join(DEFAULT_JAPAN_LAW_CASELAW_REPO_DIR));
        let frontend_dist_dir = env_non_empty("FRONTEND_DIST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join(DEFAULT_FRONTEND_DIST_DIR));
        let glossary_json_path = env_non_empty("GLOSSARY_JSON_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join(DEFAULT_GLOSSARY_JSON_PATH));
        let sqlite_cache_dir = env_non_empty("JAPAN_LAW_CACHE_DIR")
            .or_else(|| env_non_empty("SQLITE_CACHE_DIR"))
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join(DEFAULT_SQLITE_CACHE_DIR));
        let disable_auth = env_non_empty("LAWIDE_DISABLE_AUTH")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);
        let auth_enabled = !disable_auth;
        let allowed_hosts = env_list("LAWIDE_ALLOWED_HOSTS");
        let allowed_origins = env_list("LAWIDE_ALLOWED_ORIGINS");

        Self {
            host,
            port,
            database_url,
            japan_law_repo_dir,
            caselaw_repo_dir,
            frontend_dist_dir,
            glossary_json_path,
            sqlite_cache_dir,
            auth_enabled,
            allowed_hosts,
            allowed_origins,
        }
    }

    /// Browser origins trusted for CORS and for cross-origin state-changing requests:
    /// the built-in local dev origins plus `LAWIDE_ALLOWED_ORIGINS`.
    pub fn trusted_origins(&self) -> Vec<String> {
        let mut out: Vec<String> = CORS_ORIGINS.iter().map(|o| o.to_string()).collect();
        for origin in &self.allowed_origins {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(origin)) {
                out.push(origin.clone());
            }
        }
        out
    }

    pub fn socket_addr(&self) -> anyhow::Result<SocketAddr> {
        let addr_str = format!("{}:{}", self.host, self.port);
        addr_str
            .parse::<SocketAddr>()
            .map_err(|e| anyhow::anyhow!("Invalid bind address {addr_str:?}: {e}"))
    }
}

/// Parse a comma-separated environment variable into trimmed, non-empty entries.
fn env_list(key: &str) -> Vec<String> {
    env_non_empty(key)
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().trim_end_matches('/').to_string())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn env_non_empty(key: &str) -> Option<String> {
    env::var(key).ok().and_then(|v| {
        let trimmed = v.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}
