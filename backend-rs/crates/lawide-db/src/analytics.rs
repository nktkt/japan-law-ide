//! Statute × Case Law Analytics aggregations (`GET /api/analytics/overview` & `/api/analytics/article-trend`).

use std::collections::HashMap;
use std::sync::OnceLock;

use lawide_models::{
    AnalyticsOverviewResponse, AppError, AppResult, ArticleTrendResponse, MonthlyMishikoMetric,
    RankedArticleMetric, RankedLawMetric, YearlyCaseCount,
};
use parking_lot::RwLock;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

use crate::text_utils::{
    article_key_to_kanji, court_group_label, filename_to_article_key, COURT_GROUP_ORDER,
};

#[derive(Debug, Clone)]
struct DbAnalyticsSnapshot {
    total_laws_db: i64,
    total_articles_db: i64,
    total_cases: i64,
    total_cross_refs: i64,
    total_diagnostics: i64,
    cases_by_year: Vec<YearlyCaseCount>,
    cases_by_court_group: Vec<Value>,
    cases_by_type: Vec<Value>,
    top_cited_laws: Vec<RankedLawMetric>,
    top_cited_articles: Vec<RankedArticleMetric>,
    top_crossref_laws: Vec<RankedLawMetric>,
    top_amended_laws_db: Vec<RankedLawMetric>,
}

static ANALYTICS_CACHE: OnceLock<RwLock<Option<DbAnalyticsSnapshot>>> = OnceLock::new();

fn analytics_cache() -> &'static RwLock<Option<DbAnalyticsSnapshot>> {
    ANALYTICS_CACHE.get_or_init(|| RwLock::new(None))
}

/// Invalidate cached PostgreSQL analytics aggregations (call after bulk ingest).
pub fn invalidate_analytics_cache() {
    *analytics_cache().write() = None;
}

async fn load_db_analytics_snapshot(pool: &PgPool) -> AppResult<DbAnalyticsSnapshot> {
    if let Some(cached) = analytics_cache().read().as_ref() {
        if cached.total_cases > 0 || cached.total_laws_db > 0 {
            return Ok(cached.clone());
        }
    }

    let counts_fut = async {
        let row = sqlx::query(
            r#"
            SELECT
                (SELECT COUNT(*) FROM laws) AS total_laws,
                (SELECT COUNT(*) FROM articles) AS total_articles,
                (SELECT COUNT(*) FROM cases) AS total_cases,
                (SELECT COUNT(*) FROM statute_refs) AS total_cross_refs,
                (SELECT COUNT(*) FROM diagnostics) AS total_diagnostics
            "#,
        )
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Analytics counts query failed: {e}")))?;
        Ok::<(i64, i64, i64, i64, i64), AppError>((
            row.try_get("total_laws").unwrap_or(0),
            row.try_get("total_articles").unwrap_or(0),
            row.try_get("total_cases").unwrap_or(0),
            row.try_get("total_cross_refs").unwrap_or(0),
            row.try_get("total_diagnostics").unwrap_or(0),
        ))
    };

    let by_year_fut = async {
        let rows = sqlx::query(
            r#"
            SELECT
                year,
                COUNT(*) AS total,
                SUM(CASE WHEN court_group = 'supreme' THEN 1 ELSE 0 END) AS supreme
            FROM cases
            WHERE year > 0
            GROUP BY year
            ORDER BY year ASC
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Analytics cases_by_year failed: {e}")))?;

        Ok::<Vec<YearlyCaseCount>, AppError>(
            rows.into_iter()
                .map(|r| YearlyCaseCount {
                    year: r.try_get("year").unwrap_or(0),
                    total: r.try_get("total").unwrap_or(0),
                    supreme: r.try_get("supreme").unwrap_or(0),
                })
                .collect(),
        )
    };

    let by_cg_fut = async {
        let rows = sqlx::query(
            "SELECT court_group, COUNT(*) AS cnt FROM cases GROUP BY court_group",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Analytics cases_by_court_group failed: {e}")))?;

        let mut cg_map: HashMap<String, i64> = HashMap::new();
        for r in rows {
            let g: String = r.try_get("court_group").unwrap_or_default();
            let c: i64 = r.try_get("cnt").unwrap_or(0);
            if c > 0 {
                cg_map.insert(g, c);
            }
        }
        let mut out = Vec::new();
        for &grp in COURT_GROUP_ORDER {
            if let Some(cnt) = cg_map.remove(grp) {
                out.push(json!({
                    "group": grp,
                    "label": court_group_label(grp),
                    "count": cnt,
                }));
            }
        }
        let mut extras: Vec<(String, i64)> = cg_map.into_iter().collect();
        extras.sort_by(|a, b| a.0.cmp(&b.0));
        for (grp, cnt) in extras {
            out.push(json!({
                "group": grp,
                "label": court_group_label(&grp),
                "count": cnt,
            }));
        }
        Ok::<Vec<Value>, AppError>(out)
    };

    let by_type_fut = async {
        let rows = sqlx::query(
            r#"
            SELECT case_type, COUNT(*) AS cnt
            FROM cases
            WHERE case_type <> ''
            GROUP BY case_type
            ORDER BY cnt DESC, case_type ASC
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Analytics cases_by_type failed: {e}")))?;

        Ok::<Vec<Value>, AppError>(
            rows.into_iter()
                .map(|r| {
                    let ct: String = r.try_get("case_type").unwrap_or_default();
                    let cnt: i64 = r.try_get("cnt").unwrap_or(0);
                    json!({ "case_type": ct, "count": cnt })
                })
                .collect(),
        )
    };

    let top_cited_laws_fut = async {
        let rows = sqlx::query(
            r#"
            SELECT
                cc.law_path,
                COALESCE(l.title, cc.law_path) AS law_title,
                COALESCE(l.kind_label, '') AS kind_label,
                COALESCE(l.law_num, '') AS law_num,
                COUNT(DISTINCT cc.case_id) AS case_count
            FROM case_citations cc
            LEFT JOIN laws l ON l.law_path = cc.law_path
            GROUP BY cc.law_path, l.title, l.kind_label, l.law_num
            ORDER BY case_count DESC, cc.law_path ASC
            LIMIT 15
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Analytics top_cited_laws failed: {e}")))?;

        Ok::<Vec<RankedLawMetric>, AppError>(
            rows.into_iter()
                .map(|r| {
                    let law_num: String = r.try_get("law_num").unwrap_or_default();
                    RankedLawMetric {
                        law_path: r.try_get("law_path").unwrap_or_default(),
                        law_title: r.try_get("law_title").unwrap_or_default(),
                        kind_label: r.try_get("kind_label").unwrap_or_default(),
                        count: r.try_get("case_count").unwrap_or(0),
                        extra: if law_num.is_empty() { None } else { Some(law_num) },
                    }
                })
                .collect(),
        )
    };

    let top_cited_arts_fut = async {
        let rows = sqlx::query(
            r#"
            WITH ranked AS (
                SELECT
                    law_path,
                    file,
                    COUNT(DISTINCT case_id) AS cnt
                FROM case_citations
                WHERE file <> ''
                GROUP BY law_path, file
                ORDER BY cnt DESC, law_path ASC, file ASC
                LIMIT 15
            )
            SELECT
                r.law_path,
                COALESCE(l.title, r.law_path) AS law_title,
                r.file,
                COALESCE(a.article_num, '') AS article_num,
                COALESCE(a.caption, '') AS caption,
                r.cnt
            FROM ranked r
            LEFT JOIN laws l ON l.law_path = r.law_path
            LEFT JOIN articles a ON a.law_path = r.law_path AND a.file = r.file
            ORDER BY r.cnt DESC, r.law_path ASC, r.file ASC
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Analytics top_cited_articles failed: {e}")))?;

        Ok::<Vec<RankedArticleMetric>, AppError>(
            rows.into_iter()
                .map(|r| {
                    let file: String = r.try_get("file").unwrap_or_default();
                    let raw_num: String = r.try_get("article_num").unwrap_or_default();
                    let article_num = if !raw_num.is_empty() {
                        raw_num
                    } else {
                        filename_to_article_key(&file)
                            .map(|(k, is_s)| article_key_to_kanji(&k, is_s))
                            .unwrap_or_else(|| {
                                std::path::Path::new(&file)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or(&file)
                                    .to_string()
                            })
                    };
                    let cap: String = r.try_get("caption").unwrap_or_default();
                    RankedArticleMetric {
                        law_path: r.try_get("law_path").unwrap_or_default(),
                        law_title: r.try_get("law_title").unwrap_or_default(),
                        file,
                        article_num,
                        caption: if cap.is_empty() { None } else { Some(cap) },
                        count: r.try_get("cnt").unwrap_or(0),
                    }
                })
                .collect(),
        )
    };

    let top_crossref_fut = async {
        let rows = sqlx::query(
            r#"
            WITH ranked AS (
                SELECT
                    target_law,
                    COUNT(DISTINCT (source_law, source_file)) AS law_level_total,
                    COUNT(DISTINCT source_law) AS citing_laws
                FROM statute_refs
                GROUP BY target_law
                ORDER BY law_level_total DESC, target_law ASC
                LIMIT 15
            )
            SELECT
                r.target_law,
                COALESCE(l.title, r.target_law) AS law_title,
                COALESCE(l.kind_label, '') AS kind_label,
                r.law_level_total,
                r.citing_laws
            FROM ranked r
            LEFT JOIN laws l ON l.law_path = r.target_law
            ORDER BY r.law_level_total DESC, r.target_law ASC
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Analytics top_crossref_laws failed: {e}")))?;

        Ok::<Vec<RankedLawMetric>, AppError>(
            rows.into_iter()
                .map(|r| {
                    let citing_laws: i64 = r.try_get("citing_laws").unwrap_or(0);
                    RankedLawMetric {
                        law_path: r.try_get("target_law").unwrap_or_default(),
                        law_title: r.try_get("law_title").unwrap_or_default(),
                        kind_label: r.try_get("kind_label").unwrap_or_default(),
                        count: r.try_get("law_level_total").unwrap_or(0),
                        extra: Some(format!("{citing_laws}法令から参照")),
                    }
                })
                .collect(),
        )
    };

    let top_amended_fut = async {
        let rows = sqlx::query(
            r#"
            SELECT law_path, title, kind_label, revision_count, latest_in_force
            FROM laws
            WHERE revision_count > 0
            ORDER BY revision_count DESC, title ASC
            LIMIT 15
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Analytics top_amended_laws failed: {e}")))?;

        Ok::<Vec<RankedLawMetric>, AppError>(
            rows.into_iter()
                .map(|r| {
                    let latest: Option<String> = r.try_get("latest_in_force").ok().flatten();
                    RankedLawMetric {
                        law_path: r.try_get("law_path").unwrap_or_default(),
                        law_title: r.try_get("title").unwrap_or_default(),
                        kind_label: r.try_get("kind_label").unwrap_or_default(),
                        count: r.try_get::<i32, _>("revision_count").unwrap_or(0) as i64,
                        extra: latest
                            .filter(|s| !s.is_empty())
                            .map(|d| format!("最終施行 {d}")),
                    }
                })
                .collect(),
        )
    };

    let (
        (total_laws_db, total_articles_db, total_cases, total_cross_refs, total_diagnostics),
        cases_by_year,
        cases_by_court_group,
        cases_by_type,
        top_cited_laws,
        top_cited_articles,
        top_crossref_laws,
        top_amended_laws_db,
    ) = tokio::try_join!(
        counts_fut,
        by_year_fut,
        by_cg_fut,
        by_type_fut,
        top_cited_laws_fut,
        top_cited_arts_fut,
        top_crossref_fut,
        top_amended_fut
    )?;

    let snap = DbAnalyticsSnapshot {
        total_laws_db,
        total_articles_db,
        total_cases,
        total_cross_refs,
        total_diagnostics,
        cases_by_year,
        cases_by_court_group,
        cases_by_type,
        top_cited_laws,
        top_cited_articles,
        top_crossref_laws,
        top_amended_laws_db,
    };
    if snap.total_cases > 0 || snap.total_laws_db > 0 {
        *analytics_cache().write() = Some(snap.clone());
    }
    Ok(snap)
}

/// Corpus-wide Statute × Case Law Analytics Overview (`GET /api/analytics/overview`).
#[allow(clippy::too_many_arguments)]
pub async fn get_analytics_overview(
    pool: &PgPool,
    catalog_top_amended: Vec<RankedLawMetric>,
    mishiko_by_month: Vec<MonthlyMishikoMetric>,
    total_laws: i64,
    total_articles: i64,
    mishiko_laws: i64,
    mishiko_articles: i64,
) -> AppResult<AnalyticsOverviewResponse> {
    let snap = load_db_analytics_snapshot(pool).await?;

    let top_amended_laws = if !catalog_top_amended.is_empty() {
        catalog_top_amended
    } else {
        snap.top_amended_laws_db
    };

    Ok(AnalyticsOverviewResponse {
        total_laws: if total_laws > 0 {
            total_laws
        } else {
            snap.total_laws_db
        },
        total_articles: if total_articles > 0 {
            total_articles
        } else {
            snap.total_articles_db
        },
        total_cases: snap.total_cases,
        total_cross_refs: snap.total_cross_refs,
        total_diagnostics: snap.total_diagnostics,
        mishiko_laws_count: mishiko_laws,
        mishiko_articles_count: mishiko_articles,
        cases_by_year: snap.cases_by_year,
        cases_by_court_group: snap.cases_by_court_group,
        cases_by_type: snap.cases_by_type,
        top_cited_laws: snap.top_cited_laws,
        top_cited_articles: snap.top_cited_articles,
        top_crossref_laws: snap.top_crossref_laws,
        top_amended_laws,
        mishiko_by_month,
    })
}

/// Yearly court-decision citation trend for a specific `(law_path, file)` (`GET /api/analytics/article-trend`).
pub async fn get_article_trend(
    pool: &PgPool,
    law_path: &str,
    file: &str,
    article_num: Option<&str>,
) -> AppResult<ArticleTrendResponse> {
    let norm_law = law_path.trim().trim_matches('/');
    let norm_file_owned = file.replace('\\', "/");
    let norm_file = norm_file_owned.trim_start_matches("./");

    let art_num_fut = async {
        if let Some(a) = article_num.map(str::trim).filter(|s| !s.is_empty()) {
            return Ok::<String, AppError>(a.to_string());
        }
        let db_num: Option<String> = sqlx::query_scalar(
            "SELECT article_num FROM articles WHERE law_path = $1 AND file = $2",
        )
        .bind(norm_law)
        .bind(norm_file)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Article header lookup failed: {e}")))?;

        Ok(db_num
            .filter(|s| !s.is_empty())
            .or_else(|| {
                filename_to_article_key(norm_file)
                    .map(|(k, is_s)| article_key_to_kanji(&k, is_s))
            })
            .unwrap_or_else(|| {
                std::path::Path::new(norm_file)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(norm_file)
                    .to_string()
            }))
    };

    let trend_fut = async {
        let rows = sqlx::query(
            r#"
            SELECT
                c.year AS year,
                COUNT(*) AS total,
                SUM(CASE WHEN c.court_group = 'supreme' THEN 1 ELSE 0 END) AS supreme
            FROM (
                SELECT DISTINCT case_id
                FROM case_citations
                WHERE law_path = $1 AND file = $2
            ) cc
            JOIN cases c ON c.case_id = cc.case_id
            WHERE c.year > 0
            GROUP BY c.year
            ORDER BY c.year ASC
            "#,
        )
        .bind(norm_law)
        .bind(norm_file)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Article trend query failed: {e}")))?;

        Ok::<Vec<YearlyCaseCount>, AppError>(
            rows.into_iter()
                .map(|r| YearlyCaseCount {
                    year: r.try_get("year").unwrap_or(0),
                    total: r.try_get("total").unwrap_or(0),
                    supreme: r.try_get("supreme").unwrap_or(0),
                })
                .collect(),
        )
    };

    let (resolved_art_num, by_year) = tokio::try_join!(art_num_fut, trend_fut)?;
    let total_cases: i64 = by_year.iter().map(|r| r.total).sum();

    let mut peak_year: Option<i32> = None;
    let mut peak_count: i64 = 0;
    for r in &by_year {
        if r.total > peak_count || (r.total == peak_count && peak_year.is_none_or(|py| r.year > py))
        {
            peak_count = r.total;
            peak_year = Some(r.year);
        }
    }

    Ok(ArticleTrendResponse {
        law_path: norm_law.to_string(),
        file: norm_file.to_string(),
        article_num: resolved_art_num,
        total_cases,
        peak_year,
        peak_count,
        by_year,
    })
}
