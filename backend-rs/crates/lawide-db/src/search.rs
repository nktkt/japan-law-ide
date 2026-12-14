//! PGroonga-powered Unified Full-Text Search across Laws, Articles, and Case Law.
//!
//! Uses PGroonga `&@~` query syntax with automatic fallback to `&@` literal phrase
//! matching if user input contains unbalanced query syntax operators, and renders
//! HTML-safe `<mark>...</mark>` snippets via `pgroonga_snippet_html`.

use std::sync::OnceLock;

use lawide_models::{
    AppError, AppResult, CaseSearchHit, LawSummary, SearchArticleHit, SearchResponse,
};
use regex::Regex;
use sqlx::{PgPool, Postgres, QueryBuilder, Row};

use crate::text_utils::{
    make_fallback_snippet, normalize_article_query, split_query_tokens,
    transform_pgroonga_snippets, FEATURED_LAW_PATHS,
};

fn is_pure_article_num_query(normalized_q: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"^(?:附則)?第[〇○零一二三四五六七八九十百千万]+条(?:の[〇○零一二三四五六七八九十百千万]+)*$").unwrap()
    });
    re.is_match(normalized_q)
}

/// Normalize full-width spaces to ASCII spaces and collapse runs for PGroonga `&@~`.
pub fn prepare_pgroonga_query(raw: &str) -> String {
    raw.split(|c: char| c.is_whitespace() || c == '\u{3000}')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Unified search across `laws`, `articles`, and `cases` matching `/api/search` 1:1.
///
/// `scope` must be `"all"`, `"laws"`, `"articles"`, or `"cases"`.
pub async fn search(
    pool: &PgPool,
    q: &str,
    scope: &str,
    kind: &str,
    law: &str,
    limit: i64,
) -> AppResult<SearchResponse> {
    let scope_norm = if scope.trim().is_empty() {
        "all"
    } else {
        scope.trim()
    };
    if !matches!(scope_norm, "all" | "laws" | "articles" | "cases") {
        return Err(AppError::BadRequest(
            "scope must be 'all', 'laws', 'articles', or 'cases'".into(),
        ));
    }

    let query = q.trim();
    if query.is_empty() {
        return Ok(SearchResponse {
            query: String::new(),
            laws: Vec::new(),
            articles: Vec::new(),
            cases: Vec::new(),
        });
    }

    let eff_limit = limit.clamp(1, 200);
    let kind_norm = kind.trim();
    let law_norm = law.trim().trim_matches('/');

    match scope_norm {
        "laws" => {
            let laws = if law_norm.is_empty() {
                search_laws(pool, query, kind_norm, eff_limit.min(30)).await?
            } else {
                Vec::new()
            };
            Ok(SearchResponse {
                query: query.to_string(),
                laws,
                articles: Vec::new(),
                cases: Vec::new(),
            })
        }
        "articles" => {
            let articles = search_articles(pool, query, kind_norm, law_norm, eff_limit).await?;
            Ok(SearchResponse {
                query: query.to_string(),
                laws: Vec::new(),
                articles,
                cases: Vec::new(),
            })
        }
        "cases" => {
            let cases = search_cases(pool, query, law_norm, eff_limit).await?;
            Ok(SearchResponse {
                query: query.to_string(),
                laws: Vec::new(),
                articles: Vec::new(),
                cases,
            })
        }
        _ => {
            // Execute all 3 PGroonga queries concurrently!
            let laws_fut = async {
                if law_norm.is_empty() {
                    search_laws(pool, query, kind_norm, eff_limit.min(30)).await
                } else {
                    Ok(Vec::new())
                }
            };
            let articles_fut = search_articles(pool, query, kind_norm, law_norm, eff_limit);
            let cases_fut = search_cases(pool, query, law_norm, eff_limit.min(30));

            let (laws, articles, cases) = tokio::try_join!(laws_fut, articles_fut, cases_fut)?;
            Ok(SearchResponse {
                query: query.to_string(),
                laws,
                articles,
                cases,
            })
        }
    }
}

/// Search `laws` by title / law_num (PGroonga) + law_path / law_id fallback.
pub async fn search_laws(
    pool: &PgPool,
    q: &str,
    kind: &str,
    limit: i64,
) -> AppResult<Vec<LawSummary>> {
    let pgr_q = prepare_pgroonga_query(q);
    if pgr_q.is_empty() {
        return Ok(Vec::new());
    }
    let eff_limit = limit.clamp(1, 200);

    match search_laws_inner(pool, &pgr_q, q.trim(), kind, eff_limit, true).await {
        Ok(rows) => Ok(rows),
        Err(_) => search_laws_inner(pool, &pgr_q, q.trim(), kind, eff_limit, false).await,
    }
}

async fn search_laws_inner(
    pool: &PgPool,
    pgr_q: &str,
    raw_q: &str,
    kind: &str,
    limit: i64,
    use_query_syntax: bool,
) -> AppResult<Vec<LawSummary>> {
    let op = if use_query_syntax { "&@~" } else { "&@" };
    let is_ascii_identifier = raw_q.is_ascii();

    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"
        SELECT
            law_path, kind, kind_label, year, number, law_num, title, law_id,
            has_mishiko, mishiko_article_count, revision_count, latest_in_force
        FROM laws
        WHERE (
            title 
        "#,
    );
    qb.push(op)
        .push(" ")
        .push_bind(pgr_q)
        .push(" OR law_num ")
        .push(op)
        .push(" ")
        .push_bind(pgr_q);

    if is_ascii_identifier {
        let like_pat = format!("%{}%", escape_ilike(raw_q));
        qb.push(" OR law_path ILIKE ")
            .push_bind(like_pat.clone())
            .push(" ESCAPE '\\' OR law_id ILIKE ")
            .push_bind(like_pat)
            .push(" ESCAPE '\\'");
    }
    qb.push(")");

    if !kind.is_empty() {
        qb.push(" AND kind = ").push_bind(kind);
    }

    let lower_q = raw_q.to_lowercase();
    let prefix_pat = format!("{}%", escape_ilike(&lower_q));
    let contains_pat = format!("%{}%", escape_ilike(&lower_q));

    qb.push(
        r#"
        ORDER BY
            CASE
                WHEN lower(title) = 
        "#,
    )
    .push_bind(lower_q)
    .push(" THEN 0 WHEN lower(title) LIKE ")
    .push_bind(prefix_pat)
    .push(" ESCAPE '\\' THEN 1 WHEN lower(title) LIKE ")
    .push_bind(contains_pat)
    .push(
        r#" ESCAPE '\' THEN 2
                ELSE 3
            END ASC,
            CASE WHEN kind IN ('constitution', 'act') THEN 0 ELSE 1 END ASC,
            char_length(title) ASC,
            title ASC
        LIMIT 
        "#,
    )
    .push_bind(limit);

    let rows = qb
        .build()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Law search query failed: {e}")))?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let year_raw: i32 = r.try_get("year").unwrap_or(0);
            let num_raw: String = r.try_get("number").unwrap_or_default();
            LawSummary {
                law_path: r.try_get("law_path").unwrap_or_default(),
                kind: r.try_get("kind").unwrap_or_default(),
                kind_label: r.try_get("kind_label").unwrap_or_default(),
                year: if year_raw > 0 { Some(year_raw) } else { None },
                number: if num_raw.is_empty() {
                    None
                } else {
                    Some(num_raw)
                },
                law_num: r.try_get("law_num").unwrap_or_default(),
                title: r.try_get("title").unwrap_or_default(),
                law_id: r.try_get("law_id").unwrap_or_default(),
                has_mishiko: r.try_get("has_mishiko").unwrap_or(false),
                mishiko_article_count: r.try_get("mishiko_article_count").unwrap_or(0),
                revision_count: r.try_get("revision_count").unwrap_or(0),
                latest_in_force: r.try_get("latest_in_force").ok().flatten(),
            }
        })
        .collect())
}

/// Search `articles` using PGroonga (`&@~` with `&@` fallback) and Arabic article-number normalization.
pub async fn search_articles(
    pool: &PgPool,
    q: &str,
    kind: &str,
    law: &str,
    limit: i64,
) -> AppResult<Vec<SearchArticleHit>> {
    let normalized = normalize_article_query(q.trim());
    let pgr_q = prepare_pgroonga_query(&normalized);
    if pgr_q.is_empty() {
        return Ok(Vec::new());
    }
    let eff_limit = limit.clamp(1, 200);
    let tokens = split_query_tokens(&pgr_q);

    // Fast path for pure article-number queries (`9条` -> `第九条`, `第709条` -> `第七百九条`):
    // avoids scanning 25,000+ body cross-references when matching exact article numbers directly (<10ms!).
    if is_pure_article_num_query(&pgr_q) {
        if let Ok(fast_hits) =
            search_articles_inner(pool, &pgr_q, &tokens, kind, law, eff_limit, true, true).await
        {
            if !fast_hits.is_empty() {
                return Ok(fast_hits);
            }
        }
    }

    match search_articles_inner(pool, &pgr_q, &tokens, kind, law, eff_limit, true, false).await {
        Ok(hits) => Ok(hits),
        Err(_) => {
            search_articles_inner(pool, &pgr_q, &tokens, kind, law, eff_limit, false, false).await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn search_articles_inner(
    pool: &PgPool,
    pgr_q: &str,
    tokens: &[String],
    kind: &str,
    law: &str,
    limit: i64,
    use_query_syntax: bool,
    article_num_only: bool,
) -> AppResult<Vec<SearchArticleHit>> {
    let op = if use_query_syntax { "&@~" } else { "&@" };
    let featured: Vec<String> = FEATURED_LAW_PATHS.iter().map(|s| (*s).to_string()).collect();
    let cap_like = format!("%{}%", escape_ilike(pgr_q));

    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"
        WITH matched AS (
            SELECT
                a.id,
                a.law_path,
                l.title AS law_title,
                l.kind_label,
                a.file,
                a.article_num,
                a.caption,
                a.body_text,
                a.has_mishiko,
                (
                    (CASE WHEN a.article_num = 
        "#,
    );
    qb.push_bind(pgr_q)
        .push(" THEN 22.0 ELSE 0.0 END) + (CASE WHEN a.caption = ")
        .push_bind(pgr_q)
        .push(" THEN 20.0 WHEN a.caption LIKE ")
        .push_bind(cap_like)
        .push(" ESCAPE '\\' THEN 10.0 ELSE 0.0 END) + (CASE WHEN a.law_path = ANY(")
        .push_bind(featured)
        .push(
            r#") THEN 10.0 ELSE 0.0 END)
                    + (CASE WHEN l.kind = 'constitution' THEN 6.0 WHEN l.kind = 'act' THEN 2.5 ELSE 0.0 END)
                    + (CASE WHEN a.file LIKE 'suppl/%' THEN -5.0 ELSE 0.0 END)
                    + (ln(1.0 + GREATEST(pgroonga_score(a.tableoid, a.ctid), 0.0)) * 3.0)
                ) AS rank_score
            FROM articles a
            JOIN laws l ON l.law_path = a.law_path
            WHERE 
            "#,
        );

    if article_num_only {
        qb.push("a.article_num ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q);
    } else {
        qb.push("(a.caption ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(" OR a.article_num ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(" OR a.body_text ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(")");
    }

    if !law.is_empty() {
        qb.push(" AND a.law_path = ").push_bind(law);
    }
    if !kind.is_empty() {
        qb.push(" AND l.kind = ").push_bind(kind);
    }

    qb.push(" ORDER BY rank_score DESC, a.id ASC LIMIT ")
        .push_bind(limit)
        .push(
            r#"
        )
        SELECT
            m.law_path,
            m.law_title,
            m.kind_label,
            m.file,
            m.article_num,
            m.caption,
            m.has_mishiko,
            m.body_text,
        "#,
        );

    if use_query_syntax {
        qb.push(" pgroonga_snippet_html(m.body_text, pgroonga_query_extract_keywords(")
            .push_bind(pgr_q)
            .push(")) AS body_snips, pgroonga_snippet_html(m.caption, pgroonga_query_extract_keywords(")
            .push_bind(pgr_q)
            .push(")) AS cap_snips");
    } else {
        qb.push(" pgroonga_snippet_html(m.body_text, ARRAY[")
            .push_bind(pgr_q)
            .push("]) AS body_snips, pgroonga_snippet_html(m.caption, ARRAY[")
            .push_bind(pgr_q)
            .push("]) AS cap_snips");
    }

    qb.push(" FROM matched m ORDER BY m.rank_score DESC, m.id ASC");

    let rows = qb
        .build()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Article PGroonga search failed: {e}")))?;

    let mut hits = Vec::with_capacity(rows.len());
    for row in rows {
        let body_snips: Vec<String> = row.try_get("body_snips").unwrap_or_default();
        let cap_snips: Vec<String> = row.try_get("cap_snips").unwrap_or_default();
        let body_text: String = row.try_get("body_text").unwrap_or_default();

        let snippet = transform_pgroonga_snippets(&body_snips)
            .or_else(|| transform_pgroonga_snippets(&cap_snips))
            .unwrap_or_else(|| make_fallback_snippet(&body_text, tokens, 55));

        hits.push(SearchArticleHit {
            law_path: row.try_get("law_path").unwrap_or_default(),
            law_title: row.try_get("law_title").unwrap_or_default(),
            kind_label: row.try_get("kind_label").unwrap_or_default(),
            file: row.try_get("file").unwrap_or_default(),
            article_num: row.try_get("article_num").unwrap_or_default(),
            caption: row.try_get("caption").unwrap_or_default(),
            snippet,
            has_mishiko: row.try_get("has_mishiko").unwrap_or(false),
        });
    }
    Ok(hits)
}

/// Search `cases` using PGroonga (`&@~` with `&@` fallback), prioritizing Supreme & IP High Court.
pub async fn search_cases(
    pool: &PgPool,
    q: &str,
    law: &str,
    limit: i64,
) -> AppResult<Vec<CaseSearchHit>> {
    let pgr_q = prepare_pgroonga_query(q.trim());
    if pgr_q.is_empty() {
        return Ok(Vec::new());
    }
    let eff_limit = limit.clamp(1, 200);
    let tokens = split_query_tokens(&pgr_q);

    match search_cases_inner(pool, &pgr_q, &tokens, law, eff_limit, true).await {
        Ok(hits) => Ok(hits),
        Err(_) => search_cases_inner(pool, &pgr_q, &tokens, law, eff_limit, false).await,
    }
}

async fn search_cases_inner(
    pool: &PgPool,
    pgr_q: &str,
    tokens: &[String],
    law: &str,
    limit: i64,
    use_query_syntax: bool,
) -> AppResult<Vec<CaseSearchHit>> {
    let op = if use_query_syntax { "&@~" } else { "&@" };
    let name_like = format!("%{}%", escape_ilike(pgr_q));

    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"
        WITH matched AS (
            SELECT
                c.case_id,
                c.path,
                c.court,
                c.court_group,
                c.court_group_label,
                c.decision_date,
                c.case_no,
                c.case_name,
                c.case_type,
                c.summary,
                c.body_text,
                c.cited_count,
                (
                    (CASE
                        WHEN c.court_group = 'supreme' THEN 6.0
                        WHEN c.court_group = 'ip_high' THEN 3.0
                        ELSE 0.0
                    END)
                    + (CASE WHEN c.case_name LIKE 
        "#,
    );
    qb.push_bind(name_like)
        .push(
            r#" ESCAPE '\' THEN 5.0 ELSE 0.0 END)
                    + (ln(1.0 + GREATEST(pgroonga_score(c.tableoid, c.ctid), 0.0)) * 3.0)
                ) AS rank_score
            FROM cases c
            WHERE (
                c.case_name 
        "#,
        );
    qb.push(op)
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

    if !law.is_empty() {
        qb.push(" AND (c.cited_laws @> ARRAY[")
            .push_bind(law)
            .push("]::text[] OR EXISTS (SELECT 1 FROM case_citations cc WHERE cc.case_id = c.case_id AND cc.law_path = ")
            .push_bind(law)
            .push("))");
    }

    qb.push(" ORDER BY rank_score DESC, c.decision_date DESC, c.case_id DESC LIMIT ")
        .push_bind(limit)
        .push(
            r#"
        )
        SELECT
            m.case_id, m.path, m.court, m.court_group, m.court_group_label,
            m.decision_date, m.case_no, m.case_name, m.case_type, m.cited_count,
            m.summary, m.body_text,
        "#,
        );

    if use_query_syntax {
        qb.push(" pgroonga_snippet_html(m.body_text, pgroonga_query_extract_keywords(")
            .push_bind(pgr_q)
            .push(")) AS body_snips, pgroonga_snippet_html(m.summary, pgroonga_query_extract_keywords(")
            .push_bind(pgr_q)
            .push(")) AS sum_snips, pgroonga_snippet_html(m.case_name, pgroonga_query_extract_keywords(")
            .push_bind(pgr_q)
            .push(")) AS name_snips");
    } else {
        qb.push(" pgroonga_snippet_html(m.body_text, ARRAY[")
            .push_bind(pgr_q)
            .push("]) AS body_snips, pgroonga_snippet_html(m.summary, ARRAY[")
            .push_bind(pgr_q)
            .push("]) AS sum_snips, pgroonga_snippet_html(m.case_name, ARRAY[")
            .push_bind(pgr_q)
            .push("]) AS name_snips");
    }

    qb.push(" FROM matched m ORDER BY m.rank_score DESC, m.decision_date DESC, m.case_id DESC");

    let rows = qb
        .build()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Case PGroonga search failed: {e}")))?;

    let mut hits = Vec::with_capacity(rows.len());
    for row in rows {
        let body_snips: Vec<String> = row.try_get("body_snips").unwrap_or_default();
        let sum_snips: Vec<String> = row.try_get("sum_snips").unwrap_or_default();
        let name_snips: Vec<String> = row.try_get("name_snips").unwrap_or_default();
        let case_name: String = row.try_get("case_name").unwrap_or_default();
        let summary: String = row.try_get("summary").unwrap_or_default();
        let body_text: String = row.try_get("body_text").unwrap_or_default();
        let dec_date: String = row.try_get("decision_date").unwrap_or_default();

        let snippet = transform_pgroonga_snippets(&body_snips)
            .or_else(|| transform_pgroonga_snippets(&sum_snips))
            .or_else(|| transform_pgroonga_snippets(&name_snips))
            .unwrap_or_else(|| {
                let fallback_src = [case_name.as_str(), summary.as_str(), body_text.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" / ");
                make_fallback_snippet(&fallback_src, tokens, 60)
            });

        hits.push(CaseSearchHit {
            case_id: row.try_get("case_id").unwrap_or_default(),
            path: row.try_get("path").unwrap_or_default(),
            court: row.try_get("court").unwrap_or_default(),
            court_group: row.try_get("court_group").unwrap_or_default(),
            court_group_label: row.try_get("court_group_label").unwrap_or_default(),
            decision_date: if dec_date.is_empty() {
                None
            } else {
                Some(dec_date)
            },
            case_no: row.try_get("case_no").unwrap_or_default(),
            case_name,
            case_type: row.try_get("case_type").unwrap_or_default(),
            snippet,
            cited_count: row.try_get("cited_count").unwrap_or(0),
        });
    }
    Ok(hits)
}

fn escape_ilike(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
