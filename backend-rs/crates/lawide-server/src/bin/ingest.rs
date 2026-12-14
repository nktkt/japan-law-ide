//! Japan Law IDE Viewer — PostgreSQL Bulk Ingestion CLI (`lawide-ingest`).
//!
//! Modes:
//! - `--from-sqlite`: Fast PostgreSQL `COPY` migration from verified Python SQLite caches
//!   (`backend/cache/*.db`) + `data/japan-law` catalog.
//! - `--from-repos`: 100% native Rust parallel ingestion straight from `data/japan-law`
//!   and `data/japan-law-caselaw` with zero Python dependency (used by `./start.sh --sync`).
//! - `--force`: Force full re-ingestion even if `repo_head` / `caselaw_head` match `index_meta`.

use std::path::PathBuf;
use std::process::ExitCode;

use lawide_server::config::ServerConfig;
use tracing::{error, info};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IngestMode {
    FromSqlite,
    FromRepos,
}

struct CliArgs {
    mode: IngestMode,
    force: bool,
    database_url: String,
    law_repo_dir: PathBuf,
    caselaw_repo_dir: PathBuf,
    sqlite_cache_dir: PathBuf,
    show_help: bool,
}

fn print_usage() {
    println!(
        "\
lawide-ingest — Japan Law IDE PostgreSQL (PGroonga) Bulk Ingester

USAGE:
    lawide-ingest [--from-sqlite | --from-repos] [--force] [OPTIONS]

MODES:
    --from-sqlite           Fast COPY migration from backend/cache/*.db + data/japan-law
    --from-repos            Pure-Rust parallel ingestion directly from git repos (default)

OPTIONS:
    --force                 Re-ingest even if repo_head and caselaw_head are unchanged
    --database-url <URL>    Override DATABASE_URL
    --law-repo <PATH>       Override JAPAN_LAW_REPO_DIR
    --caselaw-repo <PATH>   Override JAPAN_LAW_CASELAW_REPO_DIR
    --cache-dir <PATH>      Override SQLITE_CACHE_DIR (for --from-sqlite)
    -h, --help              Print this help message"
    );
}

fn parse_args(defaults: &ServerConfig) -> anyhow::Result<CliArgs> {
    let mut mode: Option<IngestMode> = None;
    let mut force = false;
    let mut database_url = defaults.database_url.clone();
    let mut law_repo_dir = defaults.japan_law_repo_dir.clone();
    let mut caselaw_repo_dir = defaults.caselaw_repo_dir.clone();
    let mut sqlite_cache_dir = defaults.sqlite_cache_dir.clone();
    let mut show_help = false;

    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--from-sqlite" => {
                if mode == Some(IngestMode::FromRepos) {
                    anyhow::bail!("Cannot specify both --from-sqlite and --from-repos");
                }
                mode = Some(IngestMode::FromSqlite);
            }
            "--from-repos" => {
                if mode == Some(IngestMode::FromSqlite) {
                    anyhow::bail!("Cannot specify both --from-sqlite and --from-repos");
                }
                mode = Some(IngestMode::FromRepos);
            }
            "--force" | "-f" => force = true,
            "--database-url" => {
                database_url = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("Missing value for --database-url"))?;
            }
            "--law-repo" => {
                law_repo_dir = PathBuf::from(
                    iter.next()
                        .ok_or_else(|| anyhow::anyhow!("Missing value for --law-repo"))?,
                );
            }
            "--caselaw-repo" => {
                caselaw_repo_dir = PathBuf::from(
                    iter.next()
                        .ok_or_else(|| anyhow::anyhow!("Missing value for --caselaw-repo"))?,
                );
            }
            "--cache-dir" => {
                sqlite_cache_dir = PathBuf::from(
                    iter.next()
                        .ok_or_else(|| anyhow::anyhow!("Missing value for --cache-dir"))?,
                );
            }
            "-h" | "--help" => show_help = true,
            other => anyhow::bail!("Unknown argument: {other} (run with --help for usage)"),
        }
    }

    Ok(CliArgs {
        mode: mode.unwrap_or(IngestMode::FromRepos),
        force,
        database_url,
        law_repo_dir,
        caselaw_repo_dir,
        sqlite_cache_dir,
        show_help,
    })
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cfg = ServerConfig::from_env();
    let args = match parse_args(&cfg) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Error: {e}");
            print_usage();
            return ExitCode::from(2);
        }
    };

    if args.show_help {
        print_usage();
        return ExitCode::SUCCESS;
    }

    info!(
        mode = ?args.mode,
        force = args.force,
        law_repo = %args.law_repo_dir.display(),
        caselaw_repo = %args.caselaw_repo_dir.display(),
        "Starting lawide-ingest"
    );

    let pool = match lawide_db::create_pool(&args.database_url).await {
        Ok(p) => p,
        Err(e) => {
            error!("Failed to connect to PostgreSQL: {e}");
            return ExitCode::FAILURE;
        }
    };

    match lawide_db::check_schema_ready(&pool).await {
        Ok(true) => {}
        Ok(false) => {
            error!(
                "PostgreSQL schema or PGroonga extension is not initialized. \
                 Ensure db/migrations/001_init.sql has been applied."
            );
            return ExitCode::FAILURE;
        }
        Err(e) => {
            error!("Schema readiness check failed: {e}");
            return ExitCode::FAILURE;
        }
    }

    let result = match args.mode {
        IngestMode::FromSqlite => {
            lawide_db::ingest_from_sqlite_cache(
                &pool,
                &args.sqlite_cache_dir,
                &args.law_repo_dir,
                &args.caselaw_repo_dir,
                args.force,
            )
            .await
        }
        IngestMode::FromRepos => {
            lawide_db::ingest_from_repos(
                &pool,
                &args.law_repo_dir,
                &args.caselaw_repo_dir,
                args.force,
            )
            .await
        }
    };

    match result {
        Ok(report) => {
            if report.skipped {
                println!(
                    "Already up to date (mode={}, repo_head={}, caselaw_head={}, elapsed={}ms). Pass --force to re-ingest.",
                    report.mode,
                    &report.repo_head[..report.repo_head.len().min(12)],
                    &report.caselaw_head[..report.caselaw_head.len().min(12)],
                    report.elapsed_ms,
                );
            } else {
                println!(
                    "Ingestion complete in {:.2}s (mode={}):\n  \
                     laws={} articles={} cases={} case_citations={} statute_refs={} diagnostics={} (reviewed={}, drafting_errors={}) global_cache={} workspace_projects={} workspace_annotations={}",
                    (report.elapsed_ms as f64) / 1000.0,
                    report.mode,
                    report.laws_count,
                    report.articles_count,
                    report.cases_count,
                    report.case_citations_count,
                    report.statute_refs_count,
                    report.diagnostics_count,
                    report.diagnostics_reviewed_count,
                    report.diagnostics_drafting_error_count,
                    report.global_cache_count,
                    report.workspace_projects_imported,
                    report.workspace_annotations_imported,
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            error!("Ingestion failed: {e}");
            ExitCode::FAILURE
        }
    }
}
