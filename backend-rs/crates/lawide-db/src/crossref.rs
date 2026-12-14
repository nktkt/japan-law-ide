//! PostgreSQL Cross-Law Reverse-Reference Queries & 3-Column Interactive Call Graph Builder.

use std::collections::{HashMap, HashSet};

use lawide_models::{
    AppError, AppResult, ArticleGraphResponse, GraphEdge, GraphEdgeType, GraphNode, GraphNodeType,
    GraphStats, IncomingReference, ReferenceSummary,
};
use sqlx::{PgPool, Row};

use crate::caselaw;
use crate::text_utils::{article_key_to_kanji, filename_to_article_key, kind_label};

/// Detect whether the citation at UTF-8 byte span `[ref_start, ref_end)` in `line` is a `準用` context.
/// Direct 1:1 port of `_is_junyo_context` from `backend/app/services/crossref_service.py`.
pub fn is_junyo_context(line: &str, ref_start: usize, ref_end: usize) -> bool {
    if !line.contains("準用") {
        return false;
    }

    // 1. Immediate prefix right before citation: `...において準用する民法第〇条`
    let prefix_slice = &line[..ref_start.min(line.len())];
    let before_tail: String = prefix_slice
        .chars()
        .rev()
        .take(10)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if before_tail.ends_with("準用する") || before_tail.ends_with("準用される") {
        return true;
    }

    // 2. Ignore citations inside quoted `「...」` text (e.g. substitution strings)
    if let Some(open_q) = prefix_slice.rfind('「') {
        if !prefix_slice[open_q..].contains('」') {
            let after_slice = &line[ref_end.min(line.len())..];
            if let Some(close_q) = after_slice.find('」') {
                if !after_slice[..close_q].contains("準用") {
                    return false;
                }
            }
        }
    }

    // 3. Scan forward in the same sentence at the SAME paren/quote nesting level
    let after_slice = &line[ref_end.min(line.len())..];
    let sent_slice = match after_slice.find('。') {
        Some(pos) => &after_slice[..pos],
        None => after_slice,
    };

    let mut top_chars = String::new();
    let mut p_depth = 0usize;
    let mut q_depth = 0usize;
    let mut top_count = 0usize;

    for ch in sent_slice.chars() {
        match ch {
            '（' => p_depth += 1,
            '）' => {
                if p_depth == 0 {
                    break;
                }
                p_depth -= 1;
            }
            '「' => q_depth += 1,
            '」' => {
                if q_depth == 0 {
                    break;
                }
                q_depth -= 1;
            }
            _ if p_depth == 0 && q_depth == 0 => {
                top_chars.push(ch);
                top_count += 1;
                if top_count >= 220 {
                    break;
                }
            }
            _ => {}
        }
    }

    if !top_chars.contains("準用") {
        return false;
    }
    if top_chars.contains("において準用") {
        let stripped = top_chars.replace("において準用", "");
        if !stripped.contains("準用する")
            && !stripped.contains("準用される")
            && !stripped.contains("準用し")
        {
            return false;
        }
    }
    top_chars.contains("準用する")
        || top_chars.contains("準用される")
        || top_chars.contains("準用し")
}

/// Query cross-law incoming references for `(target_law, target_file)`.
///
/// Returns `(exact_article_items, exact_article_total, law_level_total)`.
/// Prioritizes main statutory articles over `suppl/`, ordered by statutory hierarchy
/// (`憲法` > `法律` > `政令` > `勅令` > `府省令` > `規則`) then `is_junyo DESC`.
pub async fn get_cross_law_incoming(
    pool: &PgPool,
    target_law: &str,
    target_file: &str,
    limit: i64,
) -> AppResult<(Vec<IncomingReference>, i64, i64)> {
    let norm_law = target_law.trim().trim_matches('/');
    let norm_file = target_file.replace('\\', "/");
    let norm_file = norm_file.trim_start_matches("./");
    let eff_limit = limit.clamp(1, 500);

    let exact_total_fut = async {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM statute_refs WHERE target_law = $1 AND target_file = $2",
        )
        .bind(norm_law)
        .bind(norm_file)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Exact cross-law ref count failed: {e}")))
    };

    let law_total_fut = async {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(DISTINCT (source_law, source_file)) FROM statute_refs WHERE target_law = $1",
        )
        .bind(norm_law)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Law-level cross-law ref count failed: {e}")))
    };

    let items_fut = async {
        let rows = sqlx::query(
            r#"
            SELECT
                source_law,
                source_law_title,
                source_kind_label,
                source_file,
                source_article_num,
                source_caption,
                source_line_no,
                snippet,
                is_junyo
            FROM statute_refs
            WHERE target_law = $1 AND target_file = $2
            ORDER BY
                CASE WHEN source_file LIKE 'suppl/%' THEN 1 ELSE 0 END ASC,
                CASE source_kind_label
                    WHEN '憲法' THEN 0
                    WHEN '法律' THEN 1
                    WHEN '政令' THEN 2
                    WHEN '勅令' THEN 3
                    WHEN '府省令' THEN 4
                    WHEN '規則' THEN 5
                    ELSE 6
                END ASC,
                is_junyo DESC,
                source_law ASC,
                source_file ASC
            LIMIT $3
            "#,
        )
        .bind(norm_law)
        .bind(norm_file)
        .bind(eff_limit)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Cross-law incoming query failed: {e}")))?;

        Ok::<Vec<IncomingReference>, AppError>(
            rows.into_iter()
                .map(|r| {
                    let kind_lbl: String = r.try_get("source_kind_label").unwrap_or_default();
                    IncomingReference {
                        source_law: r.try_get("source_law").unwrap_or_default(),
                        source_law_title: r.try_get("source_law_title").unwrap_or_default(),
                        source_file: r.try_get("source_file").unwrap_or_default(),
                        source_article_num: r.try_get("source_article_num").unwrap_or_default(),
                        source_caption: r.try_get("source_caption").unwrap_or_default(),
                        line_no: r.try_get("source_line_no").unwrap_or(1),
                        snippet: r.try_get("snippet").unwrap_or_default(),
                        source_kind_label: if kind_lbl.is_empty() {
                            None
                        } else {
                            Some(kind_lbl)
                        },
                        is_junyo: r.try_get("is_junyo").unwrap_or(false),
                    }
                })
                .collect(),
        )
    };

    let (items, exact_total, law_level_total) =
        tokio::try_join!(items_fut, exact_total_fut, law_total_fut)?;
    Ok((items, exact_total, law_level_total))
}

/// Optional parameters for `build_article_graph`.
#[derive(Debug, Clone)]
pub struct ArticleGraphParams<'a> {
    pub law_path: &'a str,
    pub file: &'a str,
    pub same_law_incoming: &'a [IncomingReference],
    pub outgoing_refs: &'a [ReferenceSummary],
    pub center_raw_markdown: Option<&'a str>,
    pub max_incoming: usize,
    pub max_outgoing: usize,
    pub max_cases: usize,
}

fn fallback_art_num(file_name: &str) -> String {
    filename_to_article_key(file_name)
        .map(|(k, is_s)| article_key_to_kanji(&k, is_s))
        .unwrap_or_else(|| {
            std::path::Path::new(file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(file_name)
                .to_string()
        })
}

fn truncate_chars_opt(s: &str, max_len: usize) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s.chars().take(max_len).collect())
    }
}

/// Build the 3-column Interactive Call Graph combining `statute_refs`, same-law incoming/outgoing,
/// `junyo` edges, and Supreme-Court-prioritized `case_citations`.
pub async fn build_article_graph(
    pool: &PgPool,
    params: &ArticleGraphParams<'_>,
) -> AppResult<ArticleGraphResponse> {
    let norm_law = params.law_path.trim().trim_matches('/');
    let norm_file_owned = params.file.replace('\\', "/");
    let norm_file = norm_file_owned.trim_start_matches("./");

    // 1. Fetch center metadata, cross-law incoming, related cases, and readiness concurrently
    let cross_fetch_limit = (params.max_incoming.max(18)) as i64;
    let center_law_fut = async {
        sqlx::query("SELECT title, kind_label FROM laws WHERE law_path = $1")
            .bind(norm_law)
            .fetch_optional(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Center law lookup failed: {e}")))
    };
    let center_art_fut = async {
        sqlx::query(
            "SELECT article_num, caption, body_text, has_mishiko FROM articles WHERE law_path = $1 AND file = $2",
        )
        .bind(norm_law)
        .bind(norm_file)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Center article lookup failed: {e}")))
    };
    let cross_fut = get_cross_law_incoming(pool, norm_law, norm_file, cross_fetch_limit);
    let cases_fut = async {
        if params.max_cases > 0 {
            caselaw::get_article_cases(pool, norm_law, norm_file, None, params.max_cases as i64)
                .await
                .map(Some)
        } else {
            Ok(None)
        }
    };
    let ready_fut = async {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM statute_refs LIMIT 1)")
            .fetch_one(pool)
            .await
            .map_err(|e| AppError::Internal(format!("statute_refs readiness check failed: {e}")))
    };

    let (
        center_law_row,
        center_art_row,
        (cross_items, cross_exact_total, _cross_law_total),
        cases_resp,
        crossref_index_ready,
    ) = tokio::try_join!(center_law_fut, center_art_fut, cross_fut, cases_fut, ready_fut)?;

    let center_law_title = center_law_row
        .as_ref()
        .and_then(|r| r.try_get::<String, _>("title").ok())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| norm_law.to_string());
    let center_kind_label = center_law_row
        .as_ref()
        .and_then(|r| r.try_get::<String, _>("kind_label").ok())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let first = norm_law.split('/').next().unwrap_or("other");
            kind_label(first).to_string()
        });

    let center_art_num = center_art_row
        .as_ref()
        .and_then(|r| r.try_get::<String, _>("article_num").ok())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback_art_num(norm_file));
    let center_caption = center_art_row
        .as_ref()
        .and_then(|r| r.try_get::<String, _>("caption").ok())
        .filter(|s| !s.is_empty());
    let center_has_mishiko = center_art_row
        .as_ref()
        .and_then(|r| r.try_get::<bool, _>("has_mishiko").ok())
        .unwrap_or(false);
    let center_body_owned = center_art_row
        .as_ref()
        .and_then(|r| r.try_get::<String, _>("body_text").ok())
        .unwrap_or_default();
    let center_body = params
        .center_raw_markdown
        .unwrap_or(center_body_owned.as_str());
    let center_lines: Vec<&str> = center_body.lines().collect();

    let center_id = format!("center:{norm_law}:{norm_file}");
    let center_title = if center_art_num.is_empty() {
        center_law_title.clone()
    } else {
        format!("{center_law_title} {center_art_num}")
    };
    let center_node = GraphNode {
        id: center_id.clone(),
        node_type: GraphNodeType::Center,
        law_path: Some(norm_law.to_string()),
        file: Some(norm_file.to_string()),
        case_id: None,
        title: center_title,
        subtitle: center_caption,
        badge: Some(center_kind_label),
        court_group: None,
        ref_count: 1,
        decision_date: None,
        has_mishiko: center_has_mishiko,
    };

    // ------------------------------------------------------------------
    // 2. Incoming References (Same-Law + Cross-Law, balanced budget)
    // ------------------------------------------------------------------
    struct SameIncomingEntry<'a> {
        inc: &'a IncomingReference,
        count: i32,
        is_junyo: bool,
        order: usize,
    }
    let mut same_map: HashMap<(String, String), SameIncomingEntry<'_>> = HashMap::new();
    for (idx, r) in params.same_law_incoming.iter().enumerate() {
        if r.source_law == norm_law && r.source_file == norm_file {
            continue;
        }
        let key = (r.source_law.clone(), r.source_file.clone());
        let r_junyo = r.is_junyo || r.snippet.contains("準用");
        match same_map.get_mut(&key) {
            Some(entry) => {
                entry.count += 1;
                if r_junyo {
                    entry.is_junyo = true;
                }
            }
            None => {
                same_map.insert(
                    key,
                    SameIncomingEntry {
                        inc: r,
                        count: 1,
                        is_junyo: r_junyo,
                        order: idx,
                    },
                );
            }
        }
    }
    let incoming_same_total = same_map.len() as i64;
    let mut same_list: Vec<SameIncomingEntry<'_>> = same_map.into_values().collect();
    same_list.sort_by(|a, b| {
        (if a.is_junyo { 0 } else { 1 })
            .cmp(&(if b.is_junyo { 0 } else { 1 }))
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.order.cmp(&b.order))
    });

    let cross_dedup: Vec<IncomingReference> = cross_items
        .into_iter()
        .filter(|r| !(r.source_law == norm_law && r.source_file == norm_file))
        .collect();

    let (same_selected, cross_selected): (Vec<SameIncomingEntry<'_>>, Vec<IncomingReference>) =
        if params.max_incoming == 0 {
            (Vec::new(), Vec::new())
        } else if !same_list.is_empty() && !cross_dedup.is_empty() {
            let half = (params.max_incoming / 2).max(1);
            let mut same_q = same_list.len().min(half);
            let mut cross_q = cross_dedup.len().min(params.max_incoming - same_q);
            let mut rem = params.max_incoming.saturating_sub(same_q + cross_q);
            if rem > 0 && same_list.len() > same_q {
                let add_s = rem.min(same_list.len() - same_q);
                same_q += add_s;
                rem -= add_s;
            }
            if rem > 0 && cross_dedup.len() > cross_q {
                cross_q += rem.min(cross_dedup.len() - cross_q);
            }
            (
                same_list.into_iter().take(same_q).collect(),
                cross_dedup.into_iter().take(cross_q).collect(),
            )
        } else if !same_list.is_empty() {
            (
                same_list.into_iter().take(params.max_incoming).collect(),
                Vec::new(),
            )
        } else {
            (
                Vec::new(),
                cross_dedup.into_iter().take(params.max_incoming).collect(),
            )
        };

    // ------------------------------------------------------------------
    // 3. Outgoing References (deduplicated per target article)
    // ------------------------------------------------------------------
    struct OutgoingEntry {
        target_law: String,
        target_file: String,
        target_law_title: Option<String>,
        is_cross: bool,
        count: i32,
        is_junyo: bool,
        order: usize,
    }
    let mut out_map: HashMap<(String, String), OutgoingEntry> = HashMap::new();
    for (idx, r) in params.outgoing_refs.iter().enumerate() {
        if !r.resolved {
            continue;
        }
        let (Some(ref raw_tl), Some(ref raw_tf)) = (&r.target_law, &r.target_file) else {
            continue;
        };
        let t_law = raw_tl.trim().trim_matches('/').to_string();
        let t_file = raw_tf
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_string();
        if t_law.is_empty() || t_file.is_empty() || (t_law == norm_law && t_file == norm_file) {
            continue;
        }

        let mut line_is_junyo = false;
        if r.line_no >= 1 {
            if let Some(ln) = center_lines.get((r.line_no - 1) as usize) {
                if ln.contains("準用") {
                    if !r.text.is_empty() {
                        if let Some(pos) = ln.find(&r.text) {
                            line_is_junyo = is_junyo_context(ln, pos, pos + r.text.len());
                        } else {
                            line_is_junyo = true;
                        }
                    } else {
                        line_is_junyo = true;
                    }
                }
            }
        }

        let key = (t_law.clone(), t_file.clone());
        match out_map.get_mut(&key) {
            Some(entry) => {
                entry.count += 1;
                if line_is_junyo {
                    entry.is_junyo = true;
                }
            }
            None => {
                out_map.insert(
                    key,
                    OutgoingEntry {
                        is_cross: t_law != norm_law,
                        target_law: t_law,
                        target_file: t_file,
                        target_law_title: r.target_law_title.clone(),
                        count: 1,
                        is_junyo: line_is_junyo,
                        order: idx,
                    },
                );
            }
        }
    }
    let outgoing_total = out_map.len() as i64;
    let mut out_sorted: Vec<OutgoingEntry> = out_map.into_values().collect();
    out_sorted.sort_by(|a, b| {
        (if a.is_junyo { 0 } else { 1 })
            .cmp(&(if b.is_junyo { 0 } else { 1 }))
            .then_with(|| (if a.is_cross { 0 } else { 1 }).cmp(&(if b.is_cross { 0 } else { 1 })))
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.order.cmp(&b.order))
    });
    let out_selected: Vec<OutgoingEntry> = out_sorted
        .into_iter()
        .take(params.max_outgoing)
        .collect();

    // ------------------------------------------------------------------
    // 4. Batched lookup of article headers + has_mishiko + law metadata
    // ------------------------------------------------------------------
    let mut all_law_paths: HashSet<String> = HashSet::new();
    let mut pair_laws: Vec<String> = Vec::new();
    let mut pair_files: Vec<String> = Vec::new();

    for e in &same_selected {
        all_law_paths.insert(e.inc.source_law.clone());
        pair_laws.push(e.inc.source_law.clone());
        pair_files.push(e.inc.source_file.clone());
    }
    for r in &cross_selected {
        all_law_paths.insert(r.source_law.clone());
        pair_laws.push(r.source_law.clone());
        pair_files.push(r.source_file.clone());
    }
    for e in &out_selected {
        all_law_paths.insert(e.target_law.clone());
        pair_laws.push(e.target_law.clone());
        pair_files.push(e.target_file.clone());
    }

    let law_paths_vec: Vec<String> = all_law_paths.into_iter().collect();
    let law_meta_fut = async {
        if law_paths_vec.is_empty() {
            return Ok::<HashMap<String, (String, String)>, AppError>(HashMap::new());
        }
        let rows = sqlx::query(
            "SELECT law_path, title, kind_label FROM laws WHERE law_path = ANY($1)",
        )
        .bind(&law_paths_vec)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Batch law lookup failed: {e}")))?;

        let mut map = HashMap::with_capacity(rows.len());
        for r in rows {
            let lp: String = r.try_get("law_path").unwrap_or_default();
            let title: String = r.try_get("title").unwrap_or_default();
            let kind_lbl: String = r.try_get("kind_label").unwrap_or_default();
            map.insert(lp, (title, kind_lbl));
        }
        Ok(map)
    };

    let art_meta_fut = async {
        if pair_laws.is_empty() {
            return Ok::<HashMap<(String, String), (String, String, bool)>, AppError>(
                HashMap::new(),
            );
        }
        let rows = sqlx::query(
            r#"
            SELECT a.law_path, a.file, a.article_num, a.caption, a.has_mishiko
            FROM articles a
            JOIN unnest($1::text[], $2::text[]) AS t(law_path, file)
              ON a.law_path = t.law_path AND a.file = t.file
            "#,
        )
        .bind(&pair_laws)
        .bind(&pair_files)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::Internal(format!("Batch article lookup failed: {e}")))?;

        let mut map = HashMap::with_capacity(rows.len());
        for r in rows {
            let lp: String = r.try_get("law_path").unwrap_or_default();
            let fl: String = r.try_get("file").unwrap_or_default();
            let an: String = r.try_get("article_num").unwrap_or_default();
            let cap: String = r.try_get("caption").unwrap_or_default();
            let hm: bool = r.try_get("has_mishiko").unwrap_or(false);
            map.insert((lp, fl), (an, cap, hm));
        }
        Ok(map)
    };

    let (law_meta, art_meta) = tokio::try_join!(law_meta_fut, art_meta_fut)?;

    let mut nodes: Vec<GraphNode> = Vec::new();
    let mut edges: Vec<GraphEdge> = Vec::new();

    for entry in same_selected {
        let r = entry.inc;
        let nid = format!("in_same:{}:{}", r.source_law, r.source_file);
        let art_label = if !r.source_article_num.is_empty() {
            r.source_article_num.clone()
        } else {
            fallback_art_num(&r.source_file)
        };
        let has_mishiko = art_meta
            .get(&(r.source_law.clone(), r.source_file.clone()))
            .map(|t| t.2)
            .unwrap_or(false);
        let subtitle = if !r.source_caption.is_empty() {
            Some(r.source_caption.clone())
        } else {
            truncate_chars_opt(&r.snippet, 60)
        };
        nodes.push(GraphNode {
            id: nid.clone(),
            node_type: GraphNodeType::IncomingSame,
            law_path: Some(r.source_law.clone()),
            file: Some(r.source_file.clone()),
            case_id: None,
            title: format!("{} {}", r.source_law_title, art_label)
                .trim()
                .to_string(),
            subtitle,
            badge: Some("同一法".to_string()),
            court_group: None,
            ref_count: entry.count,
            decision_date: None,
            has_mishiko,
        });
        edges.push(GraphEdge {
            id: format!("e:{nid}->{center_id}"),
            source: nid,
            target: center_id.clone(),
            edge_type: if entry.is_junyo {
                GraphEdgeType::Junyo
            } else {
                GraphEdgeType::CitedBy
            },
            label: Some(if entry.is_junyo {
                "準用".to_string()
            } else if entry.count > 1 {
                format!("×{}", entry.count)
            } else {
                "被参照".to_string()
            }),
        });
    }

    for r in cross_selected {
        let nid = format!("in_cross:{}:{}", r.source_law, r.source_file);
        let art_label = if !r.source_article_num.is_empty() {
            r.source_article_num.clone()
        } else {
            fallback_art_num(&r.source_file)
        };
        let badge = r.source_kind_label.clone().unwrap_or_else(|| {
            let first = r.source_law.split('/').next().unwrap_or("other");
            kind_label(first).to_string()
        });
        let has_mishiko = art_meta
            .get(&(r.source_law.clone(), r.source_file.clone()))
            .map(|t| t.2)
            .unwrap_or(false);
        let subtitle = if !r.source_caption.is_empty() {
            Some(r.source_caption.clone())
        } else {
            truncate_chars_opt(&r.snippet, 60)
        };
        nodes.push(GraphNode {
            id: nid.clone(),
            node_type: GraphNodeType::IncomingCross,
            law_path: Some(r.source_law.clone()),
            file: Some(r.source_file.clone()),
            case_id: None,
            title: format!("{} {}", r.source_law_title, art_label)
                .trim()
                .to_string(),
            subtitle,
            badge: Some(badge),
            court_group: None,
            ref_count: 1,
            decision_date: None,
            has_mishiko,
        });
        edges.push(GraphEdge {
            id: format!("e:{nid}->{center_id}"),
            source: nid,
            target: center_id.clone(),
            edge_type: if r.is_junyo {
                GraphEdgeType::Junyo
            } else {
                GraphEdgeType::CitedBy
            },
            label: Some(if r.is_junyo { "準用" } else { "被参照" }.to_string()),
        });
    }

    for entry in out_selected {
        let t_law = entry.target_law;
        let t_file = entry.target_file;
        let law_info = law_meta.get(&t_law);
        let art_info = art_meta.get(&(t_law.clone(), t_file.clone()));

        let t_law_title = law_info
            .map(|(t, _)| t.clone())
            .filter(|s| !s.is_empty())
            .or(entry.target_law_title)
            .unwrap_or_else(|| t_law.clone());
        let t_art_num = art_info
            .map(|(an, _, _)| an.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_art_num(&t_file));
        let t_caption = art_info
            .map(|(_, cap, _)| cap.clone())
            .filter(|s| !s.is_empty());
        let has_mishiko = art_info.map(|(_, _, hm)| *hm).unwrap_or(false);
        let t_badge = if !entry.is_cross {
            "同一法".to_string()
        } else {
            law_info
                .map(|(_, k)| k.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    let first = t_law.split('/').next().unwrap_or("other");
                    kind_label(first).to_string()
                })
        };

        let nid = format!(
            "out_{}:{}:{}",
            if entry.is_cross { "cross" } else { "same" },
            t_law,
            t_file
        );
        nodes.push(GraphNode {
            id: nid.clone(),
            node_type: if entry.is_cross {
                GraphNodeType::OutgoingCross
            } else {
                GraphNodeType::OutgoingSame
            },
            law_path: Some(t_law),
            file: Some(t_file),
            case_id: None,
            title: format!("{t_law_title} {t_art_num}").trim().to_string(),
            subtitle: t_caption,
            badge: Some(t_badge),
            court_group: None,
            ref_count: entry.count,
            decision_date: None,
            has_mishiko,
        });
        edges.push(GraphEdge {
            id: format!("e:{center_id}->{nid}"),
            source: center_id.clone(),
            target: nid,
            edge_type: if entry.is_junyo {
                GraphEdgeType::Junyo
            } else {
                GraphEdgeType::Cites
            },
            label: Some(if entry.is_junyo {
                "準用".to_string()
            } else if entry.count > 1 {
                format!("×{}", entry.count)
            } else {
                "参照".to_string()
            }),
        });
    }

    // ------------------------------------------------------------------
    // 5. Related Court Judgments
    // ------------------------------------------------------------------
    let mut case_total = 0i64;
    if let Some(c_resp) = cases_resp {
        case_total = c_resp.total_exact;
        for c in c_resp.exact_article_cases.into_iter().take(params.max_cases) {
            let nid = format!("case:{}", c.case_id);
            let title = if !c.case_name.is_empty() {
                c.case_name.clone()
            } else if !c.case_no.is_empty() {
                c.case_no.clone()
            } else {
                c.court.clone()
            };
            let subtitle = if !c.case_name.is_empty() {
                let s = format!("{} {}", c.court, c.case_no).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            } else if !c.court.is_empty() {
                Some(c.court.clone())
            } else {
                None
            };
            let badge = if !c.court_group_label.is_empty() {
                c.court_group_label.clone()
            } else {
                c.court.clone()
            };
            nodes.push(GraphNode {
                id: nid.clone(),
                node_type: GraphNodeType::Case,
                law_path: None,
                file: None,
                case_id: Some(c.case_id),
                title,
                subtitle,
                badge: Some(badge),
                court_group: Some(c.court_group),
                ref_count: 1,
                decision_date: c.decision_date,
                has_mishiko: false,
            });
            edges.push(GraphEdge {
                id: format!("e:{nid}->{center_id}"),
                source: nid,
                target: center_id.clone(),
                edge_type: GraphEdgeType::CaseCites,
                label: Some("判例引用".to_string()),
            });
        }
    }

    Ok(ArticleGraphResponse {
        law_path: norm_law.to_string(),
        file: norm_file.to_string(),
        center: center_node,
        nodes,
        edges,
        stats: GraphStats {
            outgoing_count: outgoing_total,
            incoming_same_count: incoming_same_total,
            incoming_cross_count: cross_exact_total,
            case_count: case_total,
        },
        crossref_index_ready,
    })
}
