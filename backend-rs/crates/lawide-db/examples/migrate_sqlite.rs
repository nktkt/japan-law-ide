//! One-shot high-speed SQLite -> PostgreSQL bulk COPY migration & PGroonga latency benchmark.

use std::time::Instant;

use lawide_db::{
    create_pool, get_analytics_overview, get_article_cases, get_article_trend, get_caselaw_stats,
    get_cross_law_incoming, get_health_stats, get_live_table_counts, ingest_from_sqlite_cache,
    list_cases, list_global_diagnostics, search, CaseListQuery, GlobalDiagnosticsFilter,
    DEFAULT_DATABASE_URL,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| DEFAULT_DATABASE_URL.to_string());
    let force = std::env::args().any(|a| a == "--force");

    println!("Connecting to {db_url}...");
    let pool = create_pool(&db_url).await?;

    let repo_root = std::env::var("LAWIDE_ROOT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../..")));
    let cache_dir = repo_root.join("backend/cache");
    let law_repo = repo_root.join("data/japan-law");
    let case_repo = repo_root.join("data/japan-law-caselaw");

    println!("Starting SQLite -> PostgreSQL COPY migration (force={force})...");
    let report = ingest_from_sqlite_cache(&pool, &cache_dir, &law_repo, &case_repo, force).await?;
    println!("=== MIGRATION REPORT ===");
    println!("  mode:              {}", report.mode);
    println!("  skipped:           {}", report.skipped);
    println!("  elapsed_ms:        {} ms ({:.2}s)", report.elapsed_ms, report.elapsed_ms as f64 / 1000.0);
    println!("  laws:              {}", report.laws_count);
    println!("  articles:          {}", report.articles_count);
    println!("  cases:             {}", report.cases_count);
    println!("  case_citations:    {}", report.case_citations_count);
    println!("  statute_refs:      {}", report.statute_refs_count);
    println!(
        "  diagnostics:       {} (reviewed={}, drafting_errors={})",
        report.diagnostics_count,
        report.diagnostics_reviewed_count,
        report.diagnostics_drafting_error_count
    );
    println!("  global_law_cache:  {}", report.global_cache_count);
    println!(
        "  workspace merged:  +{} projects, +{} annotations",
        report.workspace_projects_imported, report.workspace_annotations_imported
    );

    let live = get_live_table_counts(&pool).await?;
    println!("=== VERIFIED LIVE TABLE COUNTS ===");
    println!("{live:#?}");

    let t0 = Instant::now();
    let health = get_health_stats(&pool).await?;
    println!(
        "get_health_stats: {:.2}ms (ready: idx={} case={} xref={} diag={})",
        t0.elapsed().as_secs_f64() * 1000.0,
        health.index_ready,
        health.caselaw_index_ready,
        health.crossref_index_ready,
        health.diagnostics_index_ready
    );

    println!("=== PGROONGA SEARCH BENCHMARKS (warm 2nd run) ===");
    for q in ["年次有給休暇", "不法行為", "有給", "解雇", "9条"] {
        // Warmup
        let _ = search(&pool, q, "all", "", "", 20).await?;
        let t = Instant::now();
        let resp = search(&pool, q, "all", "", "", 20).await?;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let top_art = resp
            .articles
            .first()
            .map(|a| format!("{} {} ({})", a.law_title, a.article_num, a.file))
            .unwrap_or_else(|| "-".into());
        let has_mark = resp
            .articles
            .first()
            .map(|a| a.snippet.contains("<mark>"))
            .unwrap_or(false);
        println!(
            "  q='{q}' -> {:.2}ms | laws={} arts={} cases={} | top='{top_art}' | <mark>={has_mark}",
            ms,
            resp.laws.len(),
            resp.articles.len(),
            resp.cases.len()
        );
    }

    println!("=== MODULE QUERY BENCHMARKS ===");
    let t = Instant::now();
    let art_cases = get_article_cases(&pool, "act/1896/089", "art-709.md", None, 30).await?;
    println!(
        "  get_article_cases(民法709条): {:.2}ms | exact={} law={} top_court={}",
        t.elapsed().as_secs_f64() * 1000.0,
        art_cases.total_exact,
        art_cases.total_law,
        art_cases
            .exact_article_cases
            .first()
            .map(|c| c.court_group.as_str())
            .unwrap_or("-")
    );

    let t = Instant::now();
    let lsa_cases = get_article_cases(&pool, "act/1947/049", "art-039.md", None, 30).await?;
    println!(
        "  get_article_cases(労基法39条): {:.2}ms | exact={} law={}",
        t.elapsed().as_secs_f64() * 1000.0,
        lsa_cases.total_exact,
        lsa_cases.total_law
    );

    let t = Instant::now();
    let (xref_items, xref_exact, xref_law) =
        get_cross_law_incoming(&pool, "act/1947/049", "art-039.md", 50).await?;
    println!(
        "  get_cross_law_incoming(労基法39条): {:.2}ms | returned={} exact={} law_level={}",
        t.elapsed().as_secs_f64() * 1000.0,
        xref_items.len(),
        xref_exact,
        xref_law
    );

    let t = Instant::now();
    let cstats = get_caselaw_stats(&pool).await?;
    println!(
        "  get_caselaw_stats (cold): {:.2}ms | total={} courts={} top_laws={}",
        t.elapsed().as_secs_f64() * 1000.0,
        cstats.total_cases,
        cstats.courts.len(),
        cstats.top_cited_laws.len()
    );

    let t = Instant::now();
    let clist = list_cases(
        &pool,
        &CaseListQuery {
            q: "不法行為",
            court_group: "supreme",
            sort: "date_desc",
            limit: 20,
            offset: 0,
            ..Default::default()
        },
    )
    .await?;
    println!(
        "  list_cases(q='不法行為', supreme): {:.2}ms | total={} items={}",
        t.elapsed().as_secs_f64() * 1000.0,
        clist.total,
        clist.items.len()
    );

    let t = Instant::now();
    let diag = list_global_diagnostics(
        &pool,
        &GlobalDiagnosticsFilter {
            reviewed_only: true,
            limit: 20,
            ..Default::default()
        },
    )
    .await?;
    println!(
        "  list_global_diagnostics(reviewed): {:.2}ms | total={} reviewed={} drafting={} filtered={}",
        t.elapsed().as_secs_f64() * 1000.0,
        diag.total_flags,
        diag.total_reviewed,
        diag.drafting_error_count,
        diag.filtered_total
    );

    let t = Instant::now();
    let ov = get_analytics_overview(&pool, vec![], vec![], 0, 0, 0, 0).await?;
    println!(
        "  get_analytics_overview (cold): {:.2}ms | laws={} arts={} cases={} xrefs={} diag={}",
        t.elapsed().as_secs_f64() * 1000.0,
        ov.total_laws,
        ov.total_articles,
        ov.total_cases,
        ov.total_cross_refs,
        ov.total_diagnostics
    );

    let t = Instant::now();
    let trend = get_article_trend(&pool, "act/1896/089", "art-709.md", None).await?;
    println!(
        "  get_article_trend(民法709条): {:.2}ms | total={} peak={:?} ({})",
        t.elapsed().as_secs_f64() * 1000.0,
        trend.total_cases,
        trend.peak_year,
        trend.peak_count
    );

    Ok(())
}
