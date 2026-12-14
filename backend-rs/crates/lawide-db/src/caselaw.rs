//! PostgreSQL Case Law (裁判例) query engine: listing, facets, related cases, article reverse-lookup, and stats.

use std::collections::HashMap;
use std::sync::OnceLock;

use lawide_models::{
    AppError, AppResult, ArticleCasesResponse, CaseListResponse, CaseSummary, CaseTypeCount,
    CaselawStatsResponse, CourtCount, CourtGroupCount, TopCitedLaw, YearCount,
};
use parking_lot::RwLock;
use sqlx::{PgPool, Postgres, QueryBuilder, Row};

use crate::search::prepare_pgroonga_query;
use crate::text_utils::{
    article_key_to_kanji, court_group_label, filename_to_article_key, COURT_GROUP_ORDER,
};

const COURT_PRIORITY_SQL: &str = r#"
CASE c.court_group
    WHEN 'supreme' THEN 0
    WHEN 'ip_high' THEN 1
    WHEN 'high' THEN 2
    WHEN 'district' THEN 3
    WHEN 'summary' THEN 4
    ELSE 5
END
"#;

static STATS_CACHE: OnceLock<RwLock<Option<CaselawStatsResponse>>> = OnceLock::new();

fn stats_cache() -> &'static RwLock<Option<CaselawStatsResponse>> {
    STATS_CACHE.get_or_init(|| RwLock::new(None))
}

/// Clear the in-memory cached `CaselawStatsResponse` (call after bulk ingest).
pub fn invalidate_caselaw_stats_cache() {
    *stats_cache().write() = None;
}

/// Filter parameters for `list_cases` (`GET /api/cases`).
#[derive(Debug, Clone, Default)]
pub struct CaseListQuery<'a> {
    pub q: &'a str,
    pub court: &'a str,
    pub court_group: &'a str,
    pub year: Option<i32>,
    pub year_from: Option<i32>,
    pub year_to: Option<i32>,
    pub case_type: &'a str,
    pub law: &'a str,
    pub file: &'a str,
    pub sort: &'a str,
    pub limit: i64,
    pub offset: i64,
}

fn row_to_case_summary(row: &sqlx::postgres::PgRow) -> CaseSummary {
    let year_raw: i32 = row.try_get("year").unwrap_or(0);
    let month_raw: i32 = row.try_get("month").unwrap_or(0);
    let dec_date: String = row.try_get("decision_date").unwrap_or_default();

    CaseSummary {
        case_id: row.try_get("case_id").unwrap_or_default(),
        path: row.try_get("path").unwrap_or_default(),
        court: row.try_get("court").unwrap_or_default(),
        court_group: row.try_get("court_group").unwrap_or_default(),
        court_group_label: row.try_get("court_group_label").unwrap_or_default(),
        year: if year_raw > 0 { Some(year_raw) } else { None },
        month: if month_raw > 0 { Some(month_raw) } else { None },
        decision_date: if dec_date.is_empty() {
            None
        } else {
            Some(dec_date)
        },
        case_no: row.try_get("case_no").unwrap_or_default(),
        case_name: row.try_get("case_name").unwrap_or_default(),
        case_type: row.try_get("case_type").unwrap_or_default(),
        decision_type: row.try_get("decision_type").unwrap_or_default(),
        summary: row.try_get("summary").unwrap_or_default(),
        cited_laws: row.try_get("cited_laws").unwrap_or_default(),
        cited_law_titles: row.try_get("cited_law_titles").unwrap_or_default(),
        cited_count: row.try_get("cited_count").unwrap_or(0),
        commit_sha: row.try_get("commit_sha").ok().flatten(),
    }
}

fn push_base_case_where<'a>(
    qb: &mut QueryBuilder<Postgres>,
    pgr_q: &'a str,
    law: &'a str,
    file: &'a str,
    use_query_syntax: bool,
) {
    if !pgr_q.is_empty() {
        let op = if use_query_syntax { "&@~" } else { "&@" };
        qb.push(" AND (c.case_name ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(" OR c.case_no ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(" OR c.court ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(" OR c.summary ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(" OR c.body_text ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(")");
    }

    if !law.is_empty() {
        if !file.is_empty() {
            qb.push(" AND EXISTS (SELECT 1 FROM case_citations cc WHERE cc.case_id = c.case_id AND cc.law_path = ")
                .push_bind(law)
                .push(" AND cc.file = ")
                .push_bind(file)
                .push(")");
        } else {
            qb.push(" AND EXISTS (SELECT 1 FROM case_citations cc WHERE cc.case_id = c.case_id AND cc.law_path = ")
                .push_bind(law)
                .push(")");
        }
    }
}

fn push_attr_case_where<'a>(qb: &mut QueryBuilder<Postgres>, params: &'a CaseListQuery<'a>) {
    if !params.court.is_empty() {
        qb.push(" AND c.court = ").push_bind(params.court);
    }
    if !params.court_group.is_empty() {
        qb.push(" AND c.court_group = ")
            .push_bind(params.court_group);
    }
    if let Some(y) = params.year {
        qb.push(" AND c.year = ").push_bind(y);
    }
    if let Some(yf) = params.year_from {
        qb.push(" AND c.year >= ").push_bind(yf);
    }
    if let Some(yt) = params.year_to {
        qb.push(" AND c.year <= ").push_bind(yt);
    }
    if !params.case_type.is_empty() {
        qb.push(" AND c.case_type = ").push_bind(params.case_type);
    }
}

async fn query_facets(
    pool: &PgPool,
    pgr_q: &str,
    law: &str,
    file: &str,
    use_query_syntax: bool,
) -> AppResult<(
    Vec<CourtCount>,
    Vec<CourtGroupCount>,
    Vec<YearCount>,
    Vec<CaseTypeCount>,
)> {
    let courts_fut = async {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT c.court, c.court_group, COUNT(*) AS cnt FROM cases c WHERE 1=1",
        );
        push_base_case_where(&mut qb, pgr_q, law, file, use_query_syntax);
        qb.push(" GROUP BY c.court, c.court_group ORDER BY ")
            .push(COURT_PRIORITY_SQL)
            .push(" ASC, cnt DESC, c.court ASC");

        let rows = qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Court facet query failed: {e}")))?;

        Ok::<Vec<CourtCount>, AppError>(
            rows.into_iter()
                .map(|r| {
                    let court: String = r.try_get("court").unwrap_or_default();
                    CourtCount {
                        label: court.clone(),
                        court,
                        court_group: r.try_get("court_group").unwrap_or_default(),
                        count: r.try_get("cnt").unwrap_or(0),
                    }
                })
                .collect(),
        )
    };

    let groups_fut = async {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT c.court_group, COUNT(*) AS cnt FROM cases c WHERE 1=1",
        );
        push_base_case_where(&mut qb, pgr_q, law, file, use_query_syntax);
        qb.push(" GROUP BY c.court_group");

        let rows = qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Court group facet query failed: {e}")))?;

        let mut gmap: HashMap<String, i64> = HashMap::new();
        for r in rows {
            let g: String = r.try_get("court_group").unwrap_or_default();
            let c: i64 = r.try_get("cnt").unwrap_or(0);
            if c > 0 {
                gmap.insert(g, c);
            }
        }
        let mut ordered = Vec::new();
        for &g in COURT_GROUP_ORDER {
            if let Some(cnt) = gmap.remove(g) {
                ordered.push(CourtGroupCount {
                    group: g.to_string(),
                    label: court_group_label(g).to_string(),
                    count: cnt,
                });
            }
        }
        let mut extra: Vec<(String, i64)> = gmap.into_iter().collect();
        extra.sort_by(|a, b| a.0.cmp(&b.0));
        for (g, cnt) in extra {
            ordered.push(CourtGroupCount {
                label: court_group_label(&g).to_string(),
                group: g,
                count: cnt,
            });
        }
        Ok::<Vec<CourtGroupCount>, AppError>(ordered)
    };

    let years_fut = async {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT c.year, COUNT(*) AS cnt FROM cases c WHERE c.year > 0",
        );
        push_base_case_where(&mut qb, pgr_q, law, file, use_query_syntax);
        qb.push(" GROUP BY c.year ORDER BY c.year DESC");

        let rows = qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Year facet query failed: {e}")))?;

        Ok::<Vec<YearCount>, AppError>(
            rows.into_iter()
                .map(|r| YearCount {
                    year: r.try_get("year").unwrap_or(0),
                    count: r.try_get("cnt").unwrap_or(0),
                })
                .collect(),
        )
    };

    let types_fut = async {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT c.case_type, COUNT(*) AS cnt FROM cases c WHERE c.case_type <> ''",
        );
        push_base_case_where(&mut qb, pgr_q, law, file, use_query_syntax);
        qb.push(" GROUP BY c.case_type ORDER BY cnt DESC, c.case_type ASC");

        let rows = qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Case type facet query failed: {e}")))?;

        Ok::<Vec<CaseTypeCount>, AppError>(
            rows.into_iter()
                .map(|r| CaseTypeCount {
                    case_type: r.try_get("case_type").unwrap_or_default(),
                    count: r.try_get("cnt").unwrap_or(0),
                })
                .collect(),
        )
    };

    tokio::try_join!(courts_fut, groups_fut, years_fut, types_fut)
}

/// Paginated, faceted Case Law Explorer query (`GET /api/cases`).
pub async fn list_cases(pool: &PgPool, params: &CaseListQuery<'_>) -> AppResult<CaseListResponse> {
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

    let pgr_q = prepare_pgroonga_query(params.q);
    match list_cases_inner(pool, params, &pgr_q, sort, true).await {
        Ok(resp) => Ok(resp),
        Err(_) if !pgr_q.is_empty() => list_cases_inner(pool, params, &pgr_q, sort, false).await,
        Err(e) => Err(e),
    }
}

async fn list_cases_inner(
    pool: &PgPool,
    params: &CaseListQuery<'_>,
    pgr_q: &str,
    sort: &str,
    use_query_syntax: bool,
) -> AppResult<CaseListResponse> {
    let eff_limit = params.limit.clamp(1, 200);
    let eff_offset = params.offset.max(0);
    let law_norm = params.law.trim().trim_matches('/');
    let file_norm = params.file.trim().trim_start_matches("./");

    let count_fut = async {
        let mut qb: QueryBuilder<Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM cases c WHERE 1=1");
        push_base_case_where(&mut qb, pgr_q, law_norm, file_norm, use_query_syntax);
        push_attr_case_where(&mut qb, params);
        let cnt: i64 = qb
            .build_query_scalar()
            .fetch_one(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Case count query failed: {e}")))?;
        Ok::<i64, AppError>(cnt)
    };

    let items_fut = async {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            r#"
            SELECT
                c.case_id, c.path, c.court, c.court_group, c.court_group_label,
                c.year, c.month, c.decision_date, c.case_no, c.case_name,
                c.case_type, c.decision_type, c.summary,
                c.cited_laws, c.cited_law_titles, c.cited_count, c.commit_sha
            FROM cases c
            WHERE 1=1
            "#,
        );
        push_base_case_where(&mut qb, pgr_q, law_norm, file_norm, use_query_syntax);
        push_attr_case_where(&mut qb, params);

        if sort == "date_asc" {
            qb.push(" ORDER BY (c.decision_date = '') ASC, c.decision_date ASC, c.case_id ASC");
        } else {
            qb.push(" ORDER BY c.decision_date DESC, c.case_id DESC");
        }
        qb.push(" LIMIT ")
            .push_bind(eff_limit)
            .push(" OFFSET ")
            .push_bind(eff_offset);

        let rows = qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Case list query failed: {e}")))?;
        Ok::<Vec<CaseSummary>, AppError>(rows.iter().map(row_to_case_summary).collect())
    };

    let use_cached_facets = pgr_q.is_empty() && law_norm.is_empty();
    if use_cached_facets {
        let (total, items, stats) =
            tokio::try_join!(count_fut, items_fut, get_caselaw_stats(pool))?;
        Ok(CaseListResponse {
            total,
            courts: stats.courts,
            court_groups: stats.court_groups,
            years: stats.years,
            case_types: stats.case_types,
            items,
        })
    } else {
        let (total, items, (courts, court_groups, years, case_types)) = tokio::try_join!(
            count_fut,
            items_fut,
            query_facets(pool, pgr_q, law_norm, file_norm, use_query_syntax)
        )?;
        Ok(CaseListResponse {
            total,
            courts,
            court_groups,
            years,
            case_types,
            items,
        })
    }
}

/// Fetch a single `CaseSummary` by exact `case_id` OR exact repo-relative `path`.
pub async fn get_case_row(pool: &PgPool, id_or_path: &str) -> AppResult<Option<CaseSummary>> {
    let row = sqlx::query(
        r#"
        SELECT
            case_id, path, court, court_group, court_group_label,
            year, month, decision_date, case_no, case_name,
            case_type, decision_type, summary,
            cited_laws, cited_law_titles, cited_count, commit_sha
        FROM cases
        WHERE case_id = $1 OR path = $1
        LIMIT 1
        "#,
    )
    .bind(id_or_path)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Case lookup failed: {e}")))?;

    Ok(row.as_ref().map(row_to_case_summary))
}

/// Fetch a single `CaseSummary` by `case_id` or `path` explicitly.
pub async fn get_case_row_by_id_or_path(
    pool: &PgPool,
    case_id: Option<&str>,
    path: Option<&str>,
) -> AppResult<Option<CaseSummary>> {
    let row = if let Some(cid) = case_id.filter(|s| !s.is_empty()) {
        sqlx::query(
            r#"
            SELECT
                case_id, path, court, court_group, court_group_label,
                year, month, decision_date, case_no, case_name,
                case_type, decision_type, summary,
                cited_laws, cited_law_titles, cited_count, commit_sha
            FROM cases
            WHERE case_id = $1
            LIMIT 1
            "#,
        )
        .bind(cid)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Case lookup by id failed: {e}")))?
    } else if let Some(p) = path.filter(|s| !s.is_empty()) {
        sqlx::query(
            r#"
            SELECT
                case_id, path, court, court_group, court_group_label,
                year, month, decision_date, case_no, case_name,
                case_type, decision_type, summary,
                cited_laws, cited_law_titles, cited_count, commit_sha
            FROM cases
            WHERE path = $1
            LIMIT 1
            "#,
        )
        .bind(p)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Case lookup by path failed: {e}")))?
    } else {
        None
    };

    Ok(row.as_ref().map(row_to_case_summary))
}

/// Find related judgments sharing cited statute articles first, then shared cited laws.
pub async fn get_related_cases(
    pool: &PgPool,
    case_id: &str,
    cited_pairs: &[(String, String)],
    cited_laws: &[String],
    limit: i64,
) -> AppResult<Vec<CaseSummary>> {
    let eff_limit = limit.clamp(1, 50);
    let mut results: Vec<CaseSummary> = Vec::new();
    let mut excluded_ids: Vec<String> = vec![case_id.to_string()];

    // Step 1: exact (law_path, file) overlap (up to first 6 pairs)
    let exact_pairs: Vec<(&str, &str)> = cited_pairs
        .iter()
        .filter(|(lp, f)| !lp.is_empty() && !f.is_empty())
        .map(|(lp, f)| (lp.as_str(), f.as_str()))
        .take(6)
        .collect();

    if !exact_pairs.is_empty() {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            r#"
            SELECT
                c.case_id, c.path, c.court, c.court_group, c.court_group_label,
                c.year, c.month, c.decision_date, c.case_no, c.case_name,
                c.case_type, c.decision_type, c.summary,
                c.cited_laws, c.cited_law_titles, c.cited_count, c.commit_sha,
                COUNT(DISTINCT (cc.law_path, cc.file)) AS shared_arts,
                SUM(cc.occurrences) AS shared_occ
            FROM case_citations cc
            JOIN cases c ON c.case_id = cc.case_id
            WHERE cc.case_id <> 
            "#,
        );
        qb.push_bind(case_id).push(" AND (");
        for (idx, (lp, f)) in exact_pairs.iter().enumerate() {
            if idx > 0 {
                qb.push(" OR ");
            }
            qb.push("(cc.law_path = ")
                .push_bind(*lp)
                .push(" AND cc.file = ")
                .push_bind(*f)
                .push(")");
        }
        qb.push(
            r#")
            GROUP BY c.case_id
            ORDER BY
                shared_arts DESC,
            "#,
        )
        .push(COURT_PRIORITY_SQL)
        .push(" ASC, shared_occ DESC, c.decision_date DESC LIMIT ")
        .push_bind(eff_limit);

        let rows = qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Related cases (exact) failed: {e}")))?;

        for r in rows {
            let summary = row_to_case_summary(&r);
            excluded_ids.push(summary.case_id.clone());
            results.push(summary);
        }
    }

    // Step 2: law-level fallback if fewer than `limit`
    if (results.len() as i64) < eff_limit && !cited_laws.is_empty() {
        let top_laws: Vec<String> = cited_laws.iter().take(4).cloned().collect();
        let rem = eff_limit - results.len() as i64;

        let rows = sqlx::query(
            r#"
            SELECT
                c.case_id, c.path, c.court, c.court_group, c.court_group_label,
                c.year, c.month, c.decision_date, c.case_no, c.case_name,
                c.case_type, c.decision_type, c.summary,
                c.cited_laws, c.cited_law_titles, c.cited_count, c.commit_sha,
                COUNT(DISTINCT cc.law_path) AS shared_laws
            FROM case_citations cc
            JOIN cases c ON c.case_id = cc.case_id
            WHERE NOT (cc.case_id = ANY($1))
              AND cc.law_path = ANY($2)
            GROUP BY c.case_id
            ORDER BY
                shared_laws DESC,
                CASE c.court_group
                    WHEN 'supreme' THEN 0
                    WHEN 'ip_high' THEN 1
                    WHEN 'high' THEN 2
                    WHEN 'district' THEN 3
                    WHEN 'summary' THEN 4
                    ELSE 5
                END ASC,
                c.decision_date DESC
            LIMIT $3
            "#,
        )
        .bind(&excluded_ids)
        .bind(&top_laws)
        .bind(rem)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Related cases (law-level) failed: {e}")))?;

        for r in rows {
            results.push(row_to_case_summary(&r));
        }
    }

    Ok(results)
}

/// Reverse lookup: court judgments citing a specific `(law_path, file)` article (`GET /api/article/cases`).
///
/// Prioritizes `supreme` > `ip_high` > `high` > `district` > `summary`, then `decision_date DESC`.
pub async fn get_article_cases(
    pool: &PgPool,
    law_path: &str,
    file: &str,
    article_num: Option<&str>,
    limit: i64,
) -> AppResult<ArticleCasesResponse> {
    let norm_law = law_path.trim().trim_matches('/');
    let norm_file = file.replace('\\', "/");
    let norm_file = norm_file.trim_start_matches("./");
    let eff_limit = limit.clamp(1, 100);

    let resolved_art_num = match article_num.map(str::trim).filter(|s| !s.is_empty()) {
        Some(a) => a.to_string(),
        None => filename_to_article_key(norm_file)
            .map(|(k, is_s)| article_key_to_kanji(&k, is_s))
            .unwrap_or_else(|| {
                std::path::Path::new(norm_file)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(norm_file)
                    .to_string()
            }),
    };

    let exact_total_fut = async {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(DISTINCT case_id) FROM case_citations WHERE law_path = $1 AND file = $2",
        )
        .bind(norm_law)
        .bind(norm_file)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Exact article case count failed: {e}")))
    };

    let law_total_fut = async {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(DISTINCT case_id) FROM case_citations WHERE law_path = $1",
        )
        .bind(norm_law)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Law-level case count failed: {e}")))
    };

    let exact_cases_fut = async {
        let rows = sqlx::query(
            r#"
            SELECT
                c.case_id, c.path, c.court, c.court_group, c.court_group_label,
                c.year, c.month, c.decision_date, c.case_no, c.case_name,
                c.case_type, c.decision_type, c.summary,
                c.cited_laws, c.cited_law_titles, c.cited_count, c.commit_sha
            FROM (
                SELECT DISTINCT case_id
                FROM case_citations
                WHERE law_path = $1 AND file = $2
            ) m
            JOIN cases c ON c.case_id = m.case_id
            ORDER BY
                CASE c.court_group
                    WHEN 'supreme' THEN 0
                    WHEN 'ip_high' THEN 1
                    WHEN 'high' THEN 2
                    WHEN 'district' THEN 3
                    WHEN 'summary' THEN 4
                    ELSE 5
                END ASC,
                c.decision_date DESC,
                c.case_id DESC
            LIMIT $3
            "#,
        )
        .bind(norm_law)
        .bind(norm_file)
        .bind(eff_limit)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Exact article cases query failed: {e}")))?;

        Ok::<Vec<CaseSummary>, AppError>(rows.iter().map(row_to_case_summary).collect())
    };

    let (total_exact, total_law, exact_article_cases) =
        tokio::try_join!(exact_total_fut, law_total_fut, exact_cases_fut)?;

    let exact_ids: Vec<String> = exact_article_cases
        .iter()
        .map(|c| c.case_id.clone())
        .collect();

    let law_level_rows = if !exact_ids.is_empty() {
        sqlx::query(
            r#"
            SELECT
                c.case_id, c.path, c.court, c.court_group, c.court_group_label,
                c.year, c.month, c.decision_date, c.case_no, c.case_name,
                c.case_type, c.decision_type, c.summary,
                c.cited_laws, c.cited_law_titles, c.cited_count, c.commit_sha
            FROM (
                SELECT DISTINCT case_id
                FROM case_citations
                WHERE law_path = $1 AND NOT (case_id = ANY($2))
            ) m
            JOIN cases c ON c.case_id = m.case_id
            ORDER BY
                CASE c.court_group
                    WHEN 'supreme' THEN 0
                    WHEN 'ip_high' THEN 1
                    WHEN 'high' THEN 2
                    WHEN 'district' THEN 3
                    WHEN 'summary' THEN 4
                    ELSE 5
                END ASC,
                c.decision_date DESC,
                c.case_id DESC
            LIMIT $3
            "#,
        )
        .bind(norm_law)
        .bind(&exact_ids)
        .bind(eff_limit)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Law-level cases query failed: {e}")))?
    } else {
        sqlx::query(
            r#"
            SELECT
                c.case_id, c.path, c.court, c.court_group, c.court_group_label,
                c.year, c.month, c.decision_date, c.case_no, c.case_name,
                c.case_type, c.decision_type, c.summary,
                c.cited_laws, c.cited_law_titles, c.cited_count, c.commit_sha
            FROM (
                SELECT DISTINCT case_id
                FROM case_citations
                WHERE law_path = $1
            ) m
            JOIN cases c ON c.case_id = m.case_id
            ORDER BY
                CASE c.court_group
                    WHEN 'supreme' THEN 0
                    WHEN 'ip_high' THEN 1
                    WHEN 'high' THEN 2
                    WHEN 'district' THEN 3
                    WHEN 'summary' THEN 4
                    ELSE 5
                END ASC,
                c.decision_date DESC,
                c.case_id DESC
            LIMIT $2
            "#,
        )
        .bind(norm_law)
        .bind(eff_limit)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Law-level cases query failed: {e}")))?
    };

    let law_level_cases = law_level_rows.iter().map(row_to_case_summary).collect();

    Ok(ArticleCasesResponse {
        law_path: norm_law.to_string(),
        file: norm_file.to_string(),
        article_num: resolved_art_num,
        total_exact,
        total_law,
        exact_article_cases,
        law_level_cases,
    })
}

/// Global Case Law stats, facets, and top 30 most-cited laws (`GET /api/cases/stats`).
pub async fn get_caselaw_stats(pool: &PgPool) -> AppResult<CaselawStatsResponse> {
    if let Some(cached) = stats_cache().read().as_ref() {
        if cached.total_cases > 0 {
            return Ok(cached.clone());
        }
    }

    let total_fut = async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM cases")
            .fetch_one(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Case count failed: {e}")))
    };

    let facets_fut = query_facets(pool, "", "", "", true);

    let top_laws_fut = async {
        let rows = sqlx::query(
            r#"
            SELECT
                cc.law_path,
                COALESCE(l.title, cc.law_path) AS law_title,
                COUNT(DISTINCT cc.case_id) AS case_count
            FROM case_citations cc
            LEFT JOIN laws l ON l.law_path = cc.law_path
            GROUP BY cc.law_path, l.title
            ORDER BY case_count DESC, cc.law_path ASC
            LIMIT 30
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Top cited laws query failed: {e}")))?;

        Ok::<Vec<TopCitedLaw>, AppError>(
            rows.into_iter()
                .map(|r| TopCitedLaw {
                    law_path: r.try_get("law_path").unwrap_or_default(),
                    law_title: r.try_get("law_title").unwrap_or_default(),
                    count: r.try_get("case_count").unwrap_or(0),
                })
                .collect(),
        )
    };

    let (total_cases, (courts, court_groups, years, case_types), top_cited_laws) =
        tokio::try_join!(total_fut, facets_fut, top_laws_fut)?;

    let ready = total_cases > 0;
    let resp = CaselawStatsResponse {
        caselaw_ready: ready,
        index_ready: ready,
        total_cases,
        courts,
        court_groups,
        years,
        case_types,
        top_cited_laws,
    };

    if ready {
        *stats_cache().write() = Some(resp.clone());
    }
    Ok(resp)
}
