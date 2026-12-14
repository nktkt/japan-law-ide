//! Shared application state container holding PostgreSQL pool, Git & Catalog services,
//! Parser & Caselaw indices, AI / Comparative / Compliance services, and bounded LRU caches.

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use lawide_ai::{
    build_parser_catalog_index, AssistantService, ComparativeService, ComplianceService,
};
use lawide_db::PgPool;
use lawide_git::{read_repo_head_sha, GitService, LawCatalog};
use lawide_models::{
    validate_law_path, AppError, AppResult, CaseDetailResponse, IncomingReference, LawSummary,
    ParsedArticleResult,
};
use lawide_parser::{
    extract_law_definitions_and_aliases, find_incoming_references, parse_article,
    CaselawCitationResolver, LawCatalogIndex,
};
use lru::LruCache;
use parking_lot::Mutex;
use tracing::info;

use crate::config::{is_known_kind, kind_label, ServerConfig};

pub struct AppState {
    pub config: ServerConfig,
    pub pool: PgPool,
    pub git: Arc<GitService>,
    pub catalog: Arc<LawCatalog>,
    pub parser_catalog: Arc<LawCatalogIndex>,
    pub citation_resolver: Arc<CaselawCitationResolver>,
    pub comparative: Arc<ComparativeService>,
    pub compliance: Arc<ComplianceService>,
    pub assistant: Arc<AssistantService>,
    pub caselaw_repo_dir: PathBuf,
    pub caselaw_ready: bool,
    pub caselaw_head: Option<String>,
    incoming_cache: Mutex<LruCache<(String, String, String), Vec<IncomingReference>>>,
    case_detail_cache: Mutex<LruCache<(String, String, String), CaseDetailResponse>>,
}

impl AppState {
    /// Initialize all services, connect to PostgreSQL, and build in-memory catalog & parser indices.
    pub async fn initialize(config: ServerConfig) -> anyhow::Result<Arc<Self>> {
        let started = Instant::now();

        info!("Connecting to PostgreSQL...");
        let pool = lawide_db::create_pool(&config.database_url)
            .await
            .map_err(|e| anyhow::anyhow!("Database connection failed: {e}"))?;

        if let Err(e) = lawide_db::ensure_default_project(&pool).await {
            tracing::warn!("Could not seed default workspace project (schema may not be initialized yet): {e}");
        }

        let repo_dir = config.japan_law_repo_dir.clone();
        let caselaw_repo_dir = config.caselaw_repo_dir.clone();
        let glossary_path = config.glossary_json_path.clone();

        // Heavy synchronous disk/git loads run inside spawn_blocking so tokio runtime stays responsive
        let (git, catalog, parser_catalog, citation_resolver, comparative, caselaw_ready, caselaw_head) =
            tokio::task::spawn_blocking(move || {
                let git = Arc::new(GitService::new(&repo_dir));
                let catalog = Arc::new(LawCatalog::load(&repo_dir, Arc::clone(&git)));
                let parser_catalog = build_parser_catalog_index(&catalog);
                let citation_resolver =
                    Arc::new(CaselawCitationResolver::new(Arc::clone(&parser_catalog)));
                let comparative = Arc::new(ComparativeService::new(&glossary_path));

                let caselaw_ready =
                    caselaw_repo_dir.is_dir() && caselaw_repo_dir.join(".git").exists();
                let caselaw_head = if caselaw_ready {
                    read_repo_head_sha(&caselaw_repo_dir)
                } else {
                    None
                };

                (
                    git,
                    catalog,
                    parser_catalog,
                    citation_resolver,
                    comparative,
                    caselaw_ready,
                    caselaw_head,
                )
            })
            .await?;

        let compliance = Arc::new(ComplianceService::new());
        let assistant = Arc::new(AssistantService::new());

        match assistant.load_from_db(&pool).await {
            Ok(true) => info!("Restored persisted AI provider configuration from PostgreSQL"),
            Ok(false) => info!("No persisted AI provider configuration found; using defaults/env"),
            Err(e) => tracing::warn!(
                "Could not load persisted AI provider config (schema may not be initialized yet): {e}"
            ),
        }

        info!(
            total_laws = catalog.total_laws(),
            caselaw_ready = caselaw_ready,
            glossary_terms = comparative.glossary_terms_count(),
            auth_enabled = config.auth_enabled,
            elapsed_ms = started.elapsed().as_millis(),
            "AppState initialized"
        );

        Ok(Arc::new(Self {
            caselaw_repo_dir: config.caselaw_repo_dir.clone(),
            config,
            pool,
            git,
            catalog,
            parser_catalog,
            citation_resolver,
            comparative,
            compliance,
            assistant,
            caselaw_ready,
            caselaw_head,
            incoming_cache: Mutex::new(LruCache::new(NonZeroUsize::new(256).unwrap())),
            case_detail_cache: Mutex::new(LruCache::new(NonZeroUsize::new(128).unwrap())),
        }))
    }

    /// Return `LawSummary` from the catalog or synthesize a fallback summary for unknown paths.
    /// Validate the `law` request parameter and resolve it inside the law repository.
    ///
    /// On top of [`validate_law_path`] this rejects grouping directories (`act`, `act/1947`,
    /// a ministry folder, ...): they are not laws, and treating one as a law would let a single
    /// request walk a large part of the corpus (TOC, history, reference analysis).
    pub fn resolve_law(&self, raw: &str, require_exists: bool) -> AppResult<(String, PathBuf)> {
        let (law_path, law_dir) =
            validate_law_path(raw, self.catalog.repo_dir(), require_exists)?;
        if self.catalog.is_law_container(&law_path) {
            return Err(AppError::NotFound(format!("Law not found: {law_path}")));
        }
        Ok((law_path, law_dir))
    }

    pub fn get_or_synthetic_law(&self, law_path: &str) -> LawSummary {
        if let Some(law) = self.catalog.get_law(law_path) {
            return law;
        }
        let first_seg = law_path.split('/').next().unwrap_or("other");
        let kind = if is_known_kind(first_seg) {
            first_seg
        } else {
            "other"
        };
        LawSummary {
            law_path: law_path.to_string(),
            kind: kind.to_string(),
            kind_label: kind_label(kind).to_string(),
            title: law_path.to_string(),
            ..Default::default()
        }
    }

    pub fn get_cached_incoming(
        &self,
        law_path: &str,
        file_name: &str,
        main_head: &str,
    ) -> Option<Vec<IncomingReference>> {
        self.incoming_cache
            .lock()
            .get(&(
                law_path.to_string(),
                file_name.to_string(),
                main_head.to_string(),
            ))
            .cloned()
    }

    pub fn set_cached_incoming(
        &self,
        law_path: &str,
        file_name: &str,
        main_head: &str,
        items: Vec<IncomingReference>,
    ) {
        self.incoming_cache.lock().put(
            (
                law_path.to_string(),
                file_name.to_string(),
                main_head.to_string(),
            ),
            items,
        );
    }

    pub fn get_cached_case_detail(
        &self,
        caselaw_head: &str,
        law_head: &str,
        case_path: &str,
    ) -> Option<CaseDetailResponse> {
        self.case_detail_cache
            .lock()
            .get(&(
                caselaw_head.to_string(),
                law_head.to_string(),
                case_path.to_string(),
            ))
            .cloned()
    }

    pub fn set_cached_case_detail(
        &self,
        caselaw_head: &str,
        law_head: &str,
        case_path: &str,
        detail: CaseDetailResponse,
    ) {
        self.case_detail_cache.lock().put(
            (
                caselaw_head.to_string(),
                law_head.to_string(),
                case_path.to_string(),
            ),
            detail,
        );
    }

    /// Parse an article markdown file and compute (with LRU cache) same-law incoming references.
    /// Intended to be called inside `tokio::task::spawn_blocking`.
    pub fn parse_and_same_law_incoming_blocking(
        &self,
        law_path: &str,
        law_dir: &Path,
        file_name: &str,
        file_path: &Path,
    ) -> AppResult<(String, ParsedArticleResult, Vec<IncomingReference>)> {
        let raw_markdown = std::fs::read_to_string(file_path).map_err(|_| {
            AppError::NotFound(format!("Article not found: {law_path}/{file_name}"))
        })?;
        let law_summary = self.get_or_synthetic_law(law_path);
        let main_head = self.git.get_head_sha("main").unwrap_or_default();

        let (defs, aliases) =
            extract_law_definitions_and_aliases(law_dir, law_path, Some(&self.parser_catalog));

        let parsed = parse_article(
            &raw_markdown,
            law_path,
            file_name,
            &self.parser_catalog,
            &defs,
            &aliases,
        );

        let incoming = if let Some(cached) = self.get_cached_incoming(law_path, file_name, &main_head) {
            cached
        } else {
            let mut raw_incoming = find_incoming_references(
                law_dir,
                law_path,
                &law_summary.title,
                file_name,
                &parsed.article_num,
                &self.parser_catalog,
                &aliases,
            );
            for inc in &mut raw_incoming {
                if inc.source_kind_label.as_deref().unwrap_or("").is_empty() {
                    inc.source_kind_label = Some(law_summary.kind_label.clone());
                }
                if !inc.is_junyo && inc.snippet.contains("準用") {
                    inc.is_junyo = true;
                }
            }
            self.set_cached_incoming(law_path, file_name, &main_head, raw_incoming.clone());
            raw_incoming
        };

        Ok((raw_markdown, parsed, incoming))
    }
}
