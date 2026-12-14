//! Statutory Diagnostics & Legal Linter Engine (PostgreSQL + PGroonga + Live Linter).
//!
//! 1:1 behavioral parity with `backend/app/services/diagnostics_service.py`.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use lawide_models::{
    AppError, AppResult, ArticleComplexityMetrics, ArticleDiagnosticsResponse, ArticleSpan,
    ComplexityGrade, DiagnosticCategoryCount, DiagnosticItem, DiagnosticSeverity, DiagnosticSource,
    GlobalDiagnosticItem, GlobalDiagnosticsResponse, ParagraphKind, ParsedArticleResult,
};
use parking_lot::RwLock;
use regex::Regex;
use sqlx::{PgPool, Postgres, QueryBuilder, Row};

use crate::search::prepare_pgroonga_query;
use crate::text_utils::{article_key_to_kanji, filename_to_article_key};

/// Canonical category metadata: `(code, Japanese label, English name, display_order)`.
pub const CATEGORY_META: &[(&str, &str, &str, i32)] = &[
    ("dangling_ref", "削られた規定の引用", "References to deleted provisions", 0),
    ("dead_fine", "構成要件のない罰則", "Dead fines", 1),
    ("stale_amount", "改正されていない金額", "Stale amounts", 2),
    ("same_day_conflict", "同日施行の改正", "Same-day conflicts", 3),
    ("late_extension", "空白期間", "Empty periods", 4),
    ("placeholder_ref", "「削除」とされた規定の引用", "References to repealed placeholders", 5),
    ("repeal_gap", "削られた後の空白", "Repeal gaps", 6),
    ("retroactive_date", "公布前の施行", "Retroactive or pre-publication dates", 7),
    ("lapsed_limit", "経過した期限", "Lapsed time limits", 8),
];

#[derive(Debug, Clone)]
struct GlobalDiagSummaryCache {
    total_flags: i64,
    total_reviewed: i64,
    drafting_error_count: i64,
    categories: Vec<DiagnosticCategoryCount>,
}

static DIAG_CACHE: OnceLock<RwLock<Option<GlobalDiagSummaryCache>>> = OnceLock::new();

fn diag_cache() -> &'static RwLock<Option<GlobalDiagSummaryCache>> {
    DIAG_CACHE.get_or_init(|| RwLock::new(None))
}

/// Invalidate cached global diagnostics category/total summary (call after ingest).
pub fn invalidate_diagnostics_cache() {
    *diag_cache().write() = None;
}

/// Normalize a category or detector alias string into its canonical snake_case code.
pub fn normalize_category_code(raw: &str, detector: &str) -> String {
    for candidate in [detector, raw] {
        let s = candidate.trim();
        if s.is_empty() {
            continue;
        }
        let low = s.to_lowercase();
        let mapped = match low.as_str() {
            "lapsed_limit" | "expired-deadline" | "expired_deadline" | "lapsed-limit"
            | "lapsed-time-limits" | "lapsed time limits" | "経過した期限" => Some("lapsed_limit"),

            "repeal_gap" | "gap-after-repeal" | "gap_after_repeal" | "repeal-gap"
            | "repeal-gaps" | "repeal gaps" | "削られた後の空白" => Some("repeal_gap"),

            "same_day_conflict" | "same-day-clash" | "same_day_clash" | "same-day-conflict"
            | "same-day-conflicts" | "same-day conflicts" | "同日施行の改正" => {
                Some("same_day_conflict")
            }

            "retroactive_date"
            | "enforced-before-promulgation"
            | "enforced_before_promulgation"
            | "retroactive-date"
            | "retroactive or pre-publication dates"
            | "公布前の施行" => Some("retroactive_date"),

            "late_extension" | "lapse-gap" | "lapse_gap" | "empty-periods" | "late-extension"
            | "empty periods" | "空白期間" => Some("late_extension"),

            "stale_amount" | "stale-amount" | "stale-amounts" | "stale amounts"
            | "改正されていない金額" => Some("stale_amount"),

            "dangling_ref" | "dangling-ref" | "references to deleted provisions"
            | "削られた規定の引用" => Some("dangling_ref"),

            "placeholder_ref"
            | "deleted-ref"
            | "deleted_ref"
            | "placeholder-ref"
            | "references to repealed placeholders"
            | "「削除」とされた規定の引用"
            | "「削除」規定の引用" => Some("placeholder_ref"),

            "dead_fine" | "penalty-without-offence" | "penalty_without_offence" | "dead-fine"
            | "dead-fines" | "dead fines" | "構成要件のない罰則" => Some("dead_fine"),

            _ => None,
        };
        if let Some(code) = mapped {
            return code.to_string();
        }
    }

    let base = if !detector.trim().is_empty() {
        detector.trim().to_lowercase()
    } else if !raw.trim().is_empty() {
        raw.trim().to_lowercase()
    } else {
        "other".to_string()
    };

    static SLUG_RE: OnceLock<Regex> = OnceLock::new();
    let re = SLUG_RE.get_or_init(|| Regex::new(r"[^a-z0-9]+").unwrap());
    let slug = re.replace_all(&base, "_").trim_matches('_').to_string();
    if slug.is_empty() {
        "other".to_string()
    } else {
        slug
    }
}

pub fn category_label_for(code: &str, csv_ja: &str, csv_en: &str) -> String {
    if let Some((_, ja, _, _)) = CATEGORY_META.iter().find(|(c, _, _, _)| *c == code) {
        return (*ja).to_string();
    }
    let cleaned_ja = csv_ja.trim();
    if !cleaned_ja.is_empty() {
        return cleaned_ja.to_string();
    }
    let cleaned_en = csv_en.trim();
    if !cleaned_en.is_empty() {
        return cleaned_en.to_string();
    }
    if !code.is_empty() {
        code.to_string()
    } else {
        "その他".to_string()
    }
}

pub fn category_sort_order(code: &str) -> i32 {
    CATEGORY_META
        .iter()
        .find(|(c, _, _, _)| *c == code)
        .map(|(_, _, _, ord)| *ord)
        .unwrap_or(50)
}

/// Classify CSV `review` + `survives_rebuttal` into `(reviewed, review_verdict, is_drafting_error)`.
pub fn classify_review(review_raw: &str, survives_raw: &str) -> (bool, Option<String>, bool) {
    let rev = review_raw.trim().to_lowercase();
    let surv = survives_raw.trim().to_lowercase();
    if rev.is_empty() {
        return (false, None, false);
    }
    if matches!(
        rev.as_str(),
        "drafting_error" | "confirmed" | "confirmed_defect" | "defect" | "bug"
    ) {
        return (true, Some("drafting_error".to_string()), true);
    }
    if rev == "candidate_defect" {
        if matches!(surv.as_str(), "yes" | "true" | "1") {
            return (true, Some("drafting_error".to_string()), true);
        }
        if matches!(surv.as_str(), "no" | "false" | "0") {
            return (true, Some("rebutted".to_string()), false);
        }
        return (true, Some("candidate_defect".to_string()), true);
    }
    if rev == "lawful" {
        return (true, Some("lawful".to_string()), false);
    }
    if matches!(rev.as_str(), "artefact" | "artifact") {
        return (true, Some("artefact".to_string()), false);
    }
    (true, Some(rev), false)
}

/// Assign IDE diagnostic severity (`error` | `warning` | `info`).
pub fn assign_severity(
    category: &str,
    reviewed: bool,
    review_verdict: Option<&str>,
    is_drafting_error: bool,
) -> DiagnosticSeverity {
    if is_drafting_error {
        return DiagnosticSeverity::Error;
    }
    if reviewed
        && matches!(
            review_verdict,
            Some("lawful") | Some("artefact") | Some("rebutted")
        )
    {
        return DiagnosticSeverity::Info;
    }
    if matches!(category, "dead_fine" | "dangling_ref") {
        return DiagnosticSeverity::Error;
    }
    if matches!(
        category,
        "placeholder_ref"
            | "stale_amount"
            | "repeal_gap"
            | "late_extension"
            | "same_day_conflict"
            | "retroactive_date"
    ) {
        return DiagnosticSeverity::Warning;
    }
    DiagnosticSeverity::Info
}

pub fn clean_snippet(raw: &str, max_len: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_len {
        return collapsed;
    }
    let truncated: String = collapsed.chars().take(max_len.saturating_sub(1)).collect();
    format!("{}…", truncated.trim_end())
}

fn strip_english_ref_parens(reference: &str) -> String {
    let r = reference.trim();
    if r.is_empty() || r.starts_with("e-Gov") {
        return String::new();
    }
    static EN_PAREN_RE: OnceLock<Regex> = OnceLock::new();
    let re = EN_PAREN_RE.get_or_init(|| {
        Regex::new(
            r"\s*\((?:Act|Cabinet Order|Ministerial Ordinance|Imperial Ordinance|Rule|Regulation)[^)]*\)",
        )
        .unwrap()
    });
    re.replace_all(r, "").trim().to_string()
}

fn format_ref_article_kanji(art_token: &str) -> String {
    let tok = art_token.trim();
    if tok.is_empty() {
        return String::new();
    }
    static KEY_RE: OnceLock<Regex> = OnceLock::new();
    let re = KEY_RE.get_or_init(|| Regex::new(r"^\d+(?:-\d+)*$").unwrap());
    if re.is_match(tok) {
        article_key_to_kanji(tok, false)
    } else {
        tok.to_string()
    }
}

/// Generate a crisp Japanese diagnostic message matching `backend/app/services/diagnostics_service.py`.
pub fn build_flag_message(
    category: &str,
    category_label: &str,
    flag_date: &str,
    reference: &str,
    summary: &str,
    is_drafting_error: bool,
    review_verdict: Option<&str>,
) -> String {
    static REF_ART_KEY_RE: OnceLock<Regex> = OnceLock::new();
    let ref_key_re = REF_ART_KEY_RE
        .get_or_init(|| Regex::new(r"^(\d+(?:-\d+)*)(?:\s*\((?:removed by|.*)\s*([^)]+)\))?").unwrap());
    static REMOVED_BY_RE: OnceLock<Regex> = OnceLock::new();
    let rem_re = REMOVED_BY_RE.get_or_init(|| Regex::new(r"(?i)removed by\s+([^\(）)]+)").unwrap());

    let ref_ja = strip_english_ref_parens(reference);
    let date_part = flag_date.trim();

    let take_chars = |s: &str, n: usize| -> String { s.chars().take(n).collect() };

    let msg = match category {
        "dangling_ref" => {
            let art_label = ref_key_re
                .captures(reference.trim())
                .and_then(|c| c.get(1))
                .map(|m| format_ref_article_kanji(m.as_str()))
                .unwrap_or_default();
            let rem_by = rem_re
                .captures(reference)
                .and_then(|c| c.get(1))
                .map(|m| strip_english_ref_parens(m.as_str()))
                .unwrap_or_default();
            if !art_label.is_empty() {
                let mut bits = Vec::new();
                if !date_part.is_empty() {
                    bits.push(format!("{date_part} 削除"));
                }
                if !rem_by.is_empty() {
                    bits.push(rem_by);
                }
                let tail = if bits.is_empty() {
                    String::new()
                } else {
                    format!("（{}）", bits.join(" / "))
                };
                format!("削除済みの規定「{art_label}」を参照しています{tail}")
            } else if !date_part.is_empty() {
                format!("すでに削除された規定を参照しています（{date_part}）")
            } else {
                "すでに削除された規定を参照しています".to_string()
            }
        }
        "placeholder_ref" => {
            let art_label = format_ref_article_kanji(reference.trim());
            if !art_label.is_empty() {
                format!("「削除」とだけ記された規定（{art_label}）を参照しています")
            } else {
                "「削除」とされた規定を参照しています".to_string()
            }
        }
        "dead_fine" => {
            let art_label = format_ref_article_kanji(reference.trim());
            if !art_label.is_empty() {
                format!("削除された規定（{art_label}）の違反を罰する構成要件のない罰則です")
            } else {
                "構成要件となる規定が削られた罰則です".to_string()
            }
        }
        "stale_amount" => {
            let mut bits = Vec::new();
            if !date_part.is_empty() {
                bits.push(date_part.to_string());
            }
            if !ref_ja.is_empty() {
                bits.push(take_chars(&ref_ja, 60));
            }
            let tail = if bits.is_empty() {
                String::new()
            } else {
                format!("（{}）", bits.join(" / "))
            };
            format!("他条の金額改正に連動していない金額が残存している可能性があります{tail}")
        }
        "late_extension" => {
            let mut bits = Vec::new();
            if !date_part.is_empty() {
                bits.push(format!("旧期限 {date_part}"));
            }
            if !ref_ja.is_empty() {
                bits.push(take_chars(&ref_ja, 60));
            }
            let tail = if bits.is_empty() {
                String::new()
            } else {
                format!("（{}）", bits.join(" / "))
            };
            format!("期限経過後の改正施行により空白期間が生じています{tail}")
        }
        "same_day_conflict" => {
            let mut bits = Vec::new();
            if !date_part.is_empty() {
                bits.push(format!("施行日 {date_part}"));
            }
            if !ref_ja.is_empty() {
                bits.push(take_chars(&ref_ja, 80));
            }
            let tail = if bits.is_empty() {
                String::new()
            } else {
                format!("（{}）", bits.join(" / "))
            };
            format!("同日施行の複数改正による競合が検出されました{tail}")
        }
        "repeal_gap" => {
            let mut bits = Vec::new();
            if !date_part.is_empty() {
                bits.push(date_part.to_string());
            }
            if !ref_ja.is_empty() {
                bits.push(take_chars(&ref_ja, 60));
            }
            let tail = if bits.is_empty() {
                String::new()
            } else {
                format!("（{}）", bits.join(" / "))
            };
            format!("規定が削られた後、後継規定の施行までに空白期間があります{tail}")
        }
        "retroactive_date" => {
            let mut bits = Vec::new();
            if !date_part.is_empty() {
                bits.push(format!("施行日 {date_part}"));
            }
            if !ref_ja.is_empty() {
                bits.push(take_chars(&ref_ja, 60));
            }
            let tail = if bits.is_empty() {
                String::new()
            } else {
                format!("（{}）", bits.join(" / "))
            };
            format!("公布日より前の施行日が記録されています{tail}")
        }
        "lapsed_limit" => {
            if !date_part.is_empty() {
                format!("すでに経過した期限（{date_part} まで）を定める規定が本文に残存しています")
            } else {
                "すでに経過した期限を定める規定が本文に残存しています".to_string()
            }
        }
        _ => {
            let s = clean_snippet(summary, 90);
            if s.is_empty() {
                category_label.to_string()
            } else {
                format!("{category_label}: {s}")
            }
        }
    };

    if is_drafting_error {
        return format!("【検証済・立案上の誤り候補】{msg}");
    }
    match review_verdict {
        Some("lawful") => format!("【検証済・適法】{msg}"),
        Some("artefact") => format!("【検証済・収録データ由来】{msg}"),
        Some("rebutted") => format!("【検証済・反証あり】{msg}"),
        _ => msg,
    }
}

/// Deterministic Japanese provision label from a relative file path.
pub fn format_article_label_from_file(rel_file: &str) -> String {
    if rel_file.is_empty() {
        return String::new();
    }
    let norm = rel_file.replace('\\', "/");
    let norm = norm.trim_start_matches("./");
    match norm {
        "main.md" => return "本則".to_string(),
        "enact.md" => return "制定文".to_string(),
        "preamble.md" => return "前文".to_string(),
        "title.md" => return "題名".to_string(),
        "suppl/original.md" => return "附則（制定時）".to_string(),
        _ => {}
    }

    let fname = std::path::Path::new(norm)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(norm);

    static RANGE_RE: OnceLock<Regex> = OnceLock::new();
    let range_re =
        RANGE_RE.get_or_init(|| Regex::new(r"^art-(\d+(?:-\d+)*)-to-(\d+(?:-\d+)*)\.md$").unwrap());
    if let Some(caps) = range_re.captures(fname) {
        let s_k = article_key_to_kanji(&caps[1], norm.starts_with("suppl/"));
        let e_k = article_key_to_kanji(&caps[2], false);
        return format!("{s_k}〜{e_k}");
    }

    if let Some((key, is_suppl)) = filename_to_article_key(norm) {
        return article_key_to_kanji(&key, is_suppl);
    }

    static SUPPL_CODE_RE: OnceLock<Regex> = OnceLock::new();
    let suppl_re = SUPPL_CODE_RE
        .get_or_init(|| Regex::new(r"^suppl/([mtshr])(\d+)-(\d{4})?-?([a-z]*)(\d+)?(?:-\d+)?\.md$").unwrap());
    if let Some(caps) = suppl_re.captures(norm) {
        let era = match &caps[1] {
            "m" => "明治",
            "t" => "大正",
            "s" => "昭和",
            "h" => "平成",
            "r" => "令和",
            _ => "",
        };
        let yr: usize = caps[2].parse().unwrap_or(0);
        let kind_ja = match caps.get(4).map(|m| m.as_str()).unwrap_or("") {
            "co" => "政令",
            "io" => "勅令",
            "m" => "省令",
            "r" => "規則",
            "df" => "府令",
            "" => "法律",
            _ => "",
        };
        if !era.is_empty() {
            if let Some(num_m) = caps.get(5) {
                if let Ok(num) = num_m.as_str().parse::<usize>() {
                    return format!("附則（{era}{yr}年{kind_ja}第{num}号）");
                }
            }
            return format!("附則（{era}{yr}年）");
        }
        return "附則".to_string();
    }

    let stem = std::path::Path::new(norm)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(fname);
    if norm.starts_with("suppl/") {
        return format!("附則（{stem}）");
    }
    if norm.starts_with("appdx/table") || norm.starts_with("main-appdx/table") {
        return format!("別表（{stem}）");
    }
    if norm.starts_with("appdx/style") || norm.starts_with("main-appdx/style") {
        return format!("様式（{stem}）");
    }
    if norm.starts_with("appdx/") || norm.starts_with("main-appdx/") {
        return format!("別表・様式（{stem}）");
    }
    fname.to_string()
}

// ---------------------------------------------------------------------------
// Live Structural Linter & Complexity Scorer
// ---------------------------------------------------------------------------

fn extract_parens_inline(text: &str) -> Vec<(usize, usize, usize)> {
    let mut stack = Vec::new();
    let mut out = Vec::new();
    for (char_idx, ch) in text.chars().enumerate() {
        if ch == '（' {
            stack.push(char_idx);
        } else if ch == '）' {
            if let Some(start) = stack.pop() {
                let depth = stack.len() + 1;
                out.push((start, char_idx + 1, depth));
            }
        }
    }
    out
}

fn format_thousands(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

fn slice_chars(text: &str, start: usize, end: usize) -> String {
    text.chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

/// Run live structural linter checks and compute readability complexity metrics (`A`–`D`).
/// Exact 1:1 port of `compute_article_complexity_and_lints` from Python `diagnostics_service.py`.
pub fn compute_article_complexity_and_lints(
    parsed_article: &ParsedArticleResult,
) -> (ArticleComplexityMetrics, Vec<DiagnosticItem>) {
    let mut char_count: usize = 0;
    let mut paragraph_count: usize = 0;
    let mut substantive_line_count: usize = 0;
    let mut max_para_len: usize = 0;
    let mut max_paren_depth: usize = 0;
    let mut total_parens: usize = 0;
    let mut ref_count: usize = 0;
    let mut unresolved_ref_count: usize = 0;

    let mut lint_items: Vec<DiagnosticItem> = Vec::new();
    let mut seen_unresolved: HashSet<(i32, String)> = HashSet::new();
    let mut any_span_refs = false;

    for para in &parsed_article.paragraphs {
        let stripped = para.text.trim();
        if stripped.is_empty() || para.kind == ParagraphKind::Blank {
            continue;
        }

        let stripped_chars = stripped.chars().count();
        let para_text_chars = para.text.chars().count();
        let is_table_row = stripped.starts_with('|');

        if para.kind != ParagraphKind::Heading {
            char_count += stripped_chars;
            substantive_line_count += 1;
            if para.kind == ParagraphKind::Paragraph && !is_table_row {
                paragraph_count += 1;
            }
            if !is_table_row && stripped_chars > max_para_len {
                max_para_len = stripped_chars;
            }

            let paren_ranges: Vec<(usize, usize, usize)> = if !para.parens.is_empty() {
                para.parens
                    .iter()
                    .map(|pr| (pr.start, pr.end, pr.depth))
                    .collect()
            } else if para.text.contains('（') {
                extract_parens_inline(&para.text)
            } else {
                Vec::new()
            };

            if !paren_ranges.is_empty() {
                total_parens += paren_ranges.len();
                let (deepest_start, deepest_end, deepest_depth) = paren_ranges
                    .iter()
                    .copied()
                    .max_by(|a, b| {
                        a.2.cmp(&b.2)
                            .then_with(|| (b.1.saturating_sub(b.0)).cmp(&(a.1.saturating_sub(a.0))))
                    })
                    .unwrap();

                if deepest_depth > max_paren_depth {
                    max_paren_depth = deepest_depth;
                }

                if deepest_depth >= 3 {
                    let sev = if deepest_depth >= 4 {
                        DiagnosticSeverity::Warning
                    } else {
                        DiagnosticSeverity::Info
                    };
                    let ctx_start = deepest_start.saturating_sub(20);
                    let ctx_end = (deepest_end + 20).min(para_text_chars);
                    let excerpt = clean_snippet(&slice_chars(&para.text, ctx_start, ctx_end), 140);
                    lint_items.push(DiagnosticItem {
                        id: format!("lint:deep_parens:{}:{deepest_depth}", para.line_no),
                        source: DiagnosticSource::Linter,
                        severity: sev,
                        category: "deep_parens".to_string(),
                        category_label: "深い括弧ネスト".to_string(),
                        message: format!(
                            "括弧のネストが {deepest_depth} 段階に達しています（括弧ハイライト・折りたたみ表示を活用すると構造を把握しやすくなります）"
                        ),
                        line_no: Some(para.line_no),
                        snippet: Some(excerpt),
                        reviewed: false,
                        review_verdict: None,
                        review_note: None,
                    });
                }
            }
        }

        if matches!(
            para.kind,
            ParagraphKind::Paragraph | ParagraphKind::Item | ParagraphKind::Subitem
        ) && !is_table_row
            && stripped_chars >= 400
        {
            lint_items.push(DiagnosticItem {
                id: format!("lint:long_paragraph:{}", para.line_no),
                source: DiagnosticSource::Linter,
                severity: DiagnosticSeverity::Info,
                category: "long_paragraph".to_string(),
                category_label: "長文規定".to_string(),
                message: format!(
                    "1段落が {} 文字の長文規定です（要件・ただし書・括弧内を分解して確認することを推奨）",
                    format_thousands(stripped_chars)
                ),
                line_no: Some(para.line_no),
                snippet: Some(clean_snippet(stripped, 140)),
                reviewed: false,
                review_verdict: None,
                review_note: None,
            });
        }

        for span in &para.spans {
            if let ArticleSpan::Reference(r) = span {
                any_span_refs = true;
                ref_count += 1;
                if !r.resolved {
                    unresolved_ref_count += 1;
                    let dedup_key = (para.line_no, r.text.clone());
                    if seen_unresolved.insert(dedup_key) {
                        let ctx_start = r.start.saturating_sub(24);
                        let ctx_end = (r.end + 36).min(para_text_chars);
                        let excerpt =
                            clean_snippet(&slice_chars(&para.text, ctx_start, ctx_end), 140);
                        lint_items.push(DiagnosticItem {
                            id: format!("lint:unresolved_ref:{}:{}", para.line_no, r.start),
                            source: DiagnosticSource::Linter,
                            severity: DiagnosticSeverity::Warning,
                            category: "unresolved_ref".to_string(),
                            category_label: "未解決の参照".to_string(),
                            message: format!(
                                "参照先「{}」を現行法令リポジトリ内で解決できませんでした（削除済み規定・別法令名・旧条番号の可能性）",
                                r.text
                            ),
                            line_no: Some(para.line_no),
                            snippet: Some(excerpt),
                            reviewed: false,
                            review_verdict: None,
                            review_note: None,
                        });
                    }
                }
            }
        }
    }

    if !any_span_refs && !parsed_article.outgoing_refs.is_empty() {
        ref_count = parsed_article.outgoing_refs.len();
        for (idx, oref) in parsed_article.outgoing_refs.iter().enumerate() {
            if !oref.resolved {
                unresolved_ref_count += 1;
                let dedup_key = (oref.line_no, oref.text.clone());
                if seen_unresolved.insert(dedup_key) {
                    lint_items.push(DiagnosticItem {
                        id: format!("lint:unresolved_ref:{}:{idx}", oref.line_no),
                        source: DiagnosticSource::Linter,
                        severity: DiagnosticSeverity::Warning,
                        category: "unresolved_ref".to_string(),
                        category_label: "未解決の参照".to_string(),
                        message: format!(
                            "参照先「{}」を現行法令リポジトリ内で解決できませんでした（削除済み規定・別法令名・旧条番号の可能性）",
                            oref.text
                        ),
                        line_no: Some(oref.line_no),
                        snippet: Some(oref.text.clone()),
                        reviewed: false,
                        review_verdict: None,
                        review_note: None,
                    });
                }
            }
        }
    }

    if paragraph_count == 0 && substantive_line_count > 0 {
        paragraph_count = substantive_line_count;
    }

    let depth_pts: i32 = match max_paren_depth {
        0 => 0,
        1 => 6,
        2 => 14,
        3 => 24,
        _ => 30,
    };
    let paren_count_pts: i32 = ((total_parens as f64) * 0.75) as i32;
    let paren_count_pts = paren_count_pts.min(15);
    let length_pts: i32 = ((char_count / 120) as i32).min(25);
    let long_para_pts: i32 = if max_para_len > 150 {
        (((max_para_len - 150) / 30) as i32).min(15)
    } else {
        0
    };
    let ref_pts: i32 = (((ref_count as f64) * 0.5) as i32).min(10);
    let unresolved_pts: i32 = ((unresolved_ref_count * 5) as i32).min(15);

    let complexity_score =
        (depth_pts + paren_count_pts + length_pts + long_para_pts + ref_pts + unresolved_pts)
            .clamp(0, 100);
    let complexity_grade = match complexity_score {
        0..=25 => ComplexityGrade::A,
        26..=50 => ComplexityGrade::B,
        51..=75 => ComplexityGrade::C,
        _ => ComplexityGrade::D,
    };

    let metrics = ArticleComplexityMetrics {
        char_count: char_count as i64,
        paragraph_count: paragraph_count as i64,
        max_paren_depth: max_paren_depth as i32,
        total_parens: total_parens as i64,
        ref_count: ref_count as i64,
        unresolved_ref_count: unresolved_ref_count as i64,
        complexity_score,
        complexity_grade,
    };

    (metrics, lint_items)
}

fn compact_for_line_match(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '\u{3000}' | '#' | '-' | '*'))
        .collect()
}

fn locate_vulnerability_line(
    parsed_article: Option<&ParsedArticleResult>,
    category: &str,
    message: &str,
    snippet: Option<&str>,
) -> Option<i32> {
    let parsed = parsed_article?;
    if parsed.paragraphs.is_empty() {
        return None;
    }

    // 1. For article-reference flags, extract the cited Kanji article embedded in message (`「第...条」` or `（第...条）`)
    if matches!(category, "dangling_ref" | "placeholder_ref" | "dead_fine") {
        static KANJI_ART_IN_MSG: OnceLock<Regex> = OnceLock::new();
        let re = KANJI_ART_IN_MSG.get_or_init(|| {
            Regex::new(r"[「（](第[〇○零一二三四五六七八九十百千]+条(?:の[〇○零一二三四五六七八九十百千]+)*)[」）]")
                .unwrap()
        });
        if let Some(caps) = re.captures(message) {
            let art_kanji = &caps[1];
            for p in &parsed.paragraphs {
                if p.text.contains(art_kanji) {
                    return Some(p.line_no);
                }
            }
        }
    }

    // 2. Match distinctive 14-char windows from snippet
    if let Some(snip) = snippet.filter(|s| !s.is_empty()) {
        let compact = compact_for_line_match(snip);
        let c_chars: Vec<char> = compact.chars().collect();
        let mut windows: Vec<String> = Vec::new();
        if c_chars.len() >= 16 {
            for offset in [0, 16, 36, c_chars.len() / 2] {
                if offset < c_chars.len() {
                    let end = (offset + 14).min(c_chars.len());
                    if end - offset >= 10 {
                        windows.push(c_chars[offset..end].iter().collect());
                    }
                }
            }
        } else if c_chars.len() >= 8 {
            windows.push(compact);
        }

        if !windows.is_empty() {
            for p in &parsed.paragraphs {
                if p.kind == ParagraphKind::Blank {
                    continue;
                }
                let p_compact = compact_for_line_match(&p.text);
                if p_compact.is_empty() {
                    continue;
                }
                if windows.iter().any(|w| p_compact.contains(w)) {
                    return Some(p.line_no);
                }
            }
        }
    }

    // 3. Fallback to first substantive body line
    for p in &parsed.paragraphs {
        if matches!(
            p.kind,
            ParagraphKind::Paragraph | ParagraphKind::Item | ParagraphKind::Subitem
        ) {
            return Some(p.line_no);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// PostgreSQL Queries: Article-Level & Global Diagnostics
// ---------------------------------------------------------------------------

/// Query vulnerability flags stored in PostgreSQL `diagnostics` for one `(law_path, file)`.
pub async fn get_article_vulnerability_flags(
    pool: &PgPool,
    law_path: &str,
    file: &str,
    parsed_article: Option<&ParsedArticleResult>,
) -> AppResult<Vec<DiagnosticItem>> {
    let norm_law = law_path.trim().trim_matches('/');
    let norm_file_owned = file.replace('\\', "/");
    let norm_file = norm_file_owned.trim_start_matches("./");

    let rows = sqlx::query(
        r#"
        SELECT
            id, category, category_label, severity, message, line_no, snippet,
            reviewed, review_verdict, review_note
        FROM diagnostics
        WHERE law_path = $1 AND file = $2
        ORDER BY
            is_drafting_error DESC,
            CASE severity WHEN 'error' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END ASC,
            reviewed DESC,
            id ASC
        "#,
    )
    .bind(norm_law)
    .bind(norm_file)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Article diagnostics query failed: {e}")))?;

    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let category: String = r.try_get("category").unwrap_or_default();
        let message: String = r.try_get("message").unwrap_or_default();
        let snippet: Option<String> = r
            .try_get::<Option<String>, _>("snippet")
            .ok()
            .flatten()
            .filter(|s| !s.is_empty());
        let stored_line: Option<i32> = r.try_get("line_no").ok().flatten();
        let line_no = stored_line.or_else(|| {
            locate_vulnerability_line(parsed_article, &category, &message, snippet.as_deref())
        });
        let sev_raw: String = r.try_get("severity").unwrap_or_else(|_| "info".into());

        items.push(DiagnosticItem {
            id: r.try_get("id").unwrap_or_default(),
            source: DiagnosticSource::Vulnerability,
            severity: DiagnosticSeverity::from_str_lossy(&sev_raw),
            category,
            category_label: r.try_get("category_label").unwrap_or_default(),
            message,
            line_no,
            snippet,
            reviewed: r.try_get("reviewed").unwrap_or(false),
            review_verdict: r.try_get("review_verdict").ok().flatten(),
            review_note: r.try_get("review_note").ok().flatten(),
        });
    }
    Ok(items)
}

/// Combined article vulnerability flags + live structural linter checks & complexity score.
pub async fn get_article_diagnostics(
    pool: &PgPool,
    law_path: &str,
    file: &str,
    parsed_article: &ParsedArticleResult,
) -> AppResult<ArticleDiagnosticsResponse> {
    let norm_law = law_path.trim().trim_matches('/');
    let norm_file_owned = file.replace('\\', "/");
    let norm_file = norm_file_owned.trim_start_matches("./");

    let (metrics, lint_items) = compute_article_complexity_and_lints(parsed_article);

    let ready_fut = async {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM diagnostics LIMIT 1)")
            .fetch_one(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Diagnostics readiness check failed: {e}")))
    };
    let vuln_fut = get_article_vulnerability_flags(pool, norm_law, norm_file, Some(parsed_article));

    let (index_ready, vuln_items) = tokio::try_join!(ready_fut, vuln_fut)?;
    let vulnerability_count = vuln_items.len() as i64;

    let mut combined = vuln_items;
    combined.extend(lint_items);

    combined.sort_by(|a, b| {
        let sev_rank = |s: DiagnosticSeverity| match s {
            DiagnosticSeverity::Error => 0u8,
            DiagnosticSeverity::Warning => 1,
            DiagnosticSeverity::Info => 2,
        };
        let src_rank = |s: DiagnosticSource| match s {
            DiagnosticSource::Vulnerability => 0u8,
            DiagnosticSource::Linter => 1,
        };
        sev_rank(a.severity)
            .cmp(&sev_rank(b.severity))
            .then_with(|| src_rank(a.source).cmp(&src_rank(b.source)))
            .then_with(|| (if a.reviewed { 0 } else { 1 }).cmp(&(if b.reviewed { 0 } else { 1 })))
            .then_with(|| {
                a.line_no
                    .unwrap_or(i32::MAX)
                    .cmp(&b.line_no.unwrap_or(i32::MAX))
            })
            .then_with(|| a.id.cmp(&b.id))
    });

    let error_count = combined
        .iter()
        .filter(|it| it.severity == DiagnosticSeverity::Error)
        .count() as i64;
    let warning_count = combined
        .iter()
        .filter(|it| it.severity == DiagnosticSeverity::Warning)
        .count() as i64;
    let info_count = combined
        .iter()
        .filter(|it| it.severity == DiagnosticSeverity::Info)
        .count() as i64;

    let article_num = if !parsed_article.article_num.trim().is_empty() {
        parsed_article.article_num.trim().to_string()
    } else {
        format_article_label_from_file(norm_file)
    };

    Ok(ArticleDiagnosticsResponse {
        law_path: norm_law.to_string(),
        file: norm_file.to_string(),
        article_num,
        index_ready,
        metrics,
        error_count,
        warning_count,
        info_count,
        vulnerability_count,
        items: combined,
    })
}

async fn get_global_summary(pool: &PgPool) -> AppResult<GlobalDiagSummaryCache> {
    if let Some(cached) = diag_cache().read().as_ref() {
        if cached.total_flags > 0 {
            return Ok(cached.clone());
        }
    }

    let rows = sqlx::query(
        r#"
        SELECT
            category,
            MIN(category_label) AS label,
            COUNT(*) AS cnt,
            SUM(CASE WHEN reviewed THEN 1 ELSE 0 END) AS reviewed_cnt,
            SUM(CASE WHEN is_drafting_error THEN 1 ELSE 0 END) AS drafting_cnt
        FROM diagnostics
        GROUP BY category
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Diagnostics category summary failed: {e}")))?;

    let mut total_flags = 0i64;
    let mut total_reviewed = 0i64;
    let mut drafting_error_count = 0i64;
    let mut cats: Vec<(i32, DiagnosticCategoryCount)> = Vec::with_capacity(rows.len());

    for r in rows {
        let code: String = r.try_get("category").unwrap_or_default();
        let label_db: String = r.try_get("label").unwrap_or_default();
        let count: i64 = r.try_get("cnt").unwrap_or(0);
        let reviewed_count: i64 = r.try_get("reviewed_cnt").unwrap_or(0);
        let drafting_cnt: i64 = r.try_get("drafting_cnt").unwrap_or(0);

        total_flags += count;
        total_reviewed += reviewed_count;
        drafting_error_count += drafting_cnt;

        cats.push((
            category_sort_order(&code),
            DiagnosticCategoryCount {
                label: category_label_for(&code, &label_db, ""),
                category: code,
                count,
                reviewed_count,
            },
        ));
    }

    cats.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.count.cmp(&a.1.count))
            .then_with(|| a.1.category.cmp(&b.1.category))
    });

    let summary = GlobalDiagSummaryCache {
        total_flags,
        total_reviewed,
        drafting_error_count,
        categories: cats.into_iter().map(|(_, c)| c).collect(),
    };
    if total_flags > 0 {
        *diag_cache().write() = Some(summary.clone());
    }
    Ok(summary)
}

/// Filter parameters for `list_global_diagnostics` (`GET /api/diagnostics/overview`).
#[derive(Debug, Clone, Default)]
pub struct GlobalDiagnosticsFilter<'a> {
    pub category: Option<&'a str>,
    pub severity: Option<&'a str>,
    pub reviewed_only: bool,
    pub drafting_errors_only: bool,
    pub q: Option<&'a str>,
    pub law_path: Option<&'a str>,
    pub limit: i64,
    pub offset: i64,
}

#[allow(clippy::too_many_arguments)]
fn push_diag_where<'a>(
    qb: &mut QueryBuilder<Postgres>,
    norm_category: Option<&'a str>,
    norm_severity: Option<&'a str>,
    reviewed_only: bool,
    drafting_errors_only: bool,
    norm_law_path: Option<&'a str>,
    pgr_q: &'a str,
    raw_q: &'a str,
    use_query_syntax: bool,
) {
    if let Some(cat) = norm_category {
        qb.push(" AND category = ").push_bind(cat);
    }
    if let Some(sev) = norm_severity {
        qb.push(" AND severity = ").push_bind(sev);
    }
    if reviewed_only {
        qb.push(" AND reviewed = TRUE");
    }
    if drafting_errors_only {
        qb.push(" AND is_drafting_error = TRUE");
    }
    if let Some(lp) = norm_law_path {
        qb.push(" AND law_path = ").push_bind(lp);
    }
    if !pgr_q.is_empty() {
        let op = if use_query_syntax { "&@~" } else { "&@" };
        let like_pat = format!(
            "%{}%",
            raw_q
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        qb.push(" AND (law_title ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(" OR message ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(" OR snippet ")
            .push(op)
            .push(" ")
            .push_bind(pgr_q)
            .push(" OR law_path ILIKE ")
            .push_bind(like_pat.clone())
            .push(" ESCAPE '\\' OR COALESCE(article_num, '') ILIKE ")
            .push_bind(like_pat.clone())
            .push(" ESCAPE '\\' OR COALESCE(file, '') ILIKE ")
            .push_bind(like_pat.clone())
            .push(" ESCAPE '\\' OR COALESCE(review_note, '') ILIKE ")
            .push_bind(like_pat.clone())
            .push(" ESCAPE '\\' OR category_label ILIKE ")
            .push_bind(like_pat)
            .push(" ESCAPE '\\')");
    }
}

/// Global Diagnostics Explorer (`GET /api/diagnostics/overview`) using PGroonga search.
pub async fn list_global_diagnostics(
    pool: &PgPool,
    filter: &GlobalDiagnosticsFilter<'_>,
) -> AppResult<GlobalDiagnosticsResponse> {
    let norm_sev = match filter.severity.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let low = raw.to_ascii_lowercase();
            if !matches!(low.as_str(), "error" | "warning" | "info") {
                return Err(AppError::BadRequest(
                    "severity must be one of 'error', 'warning', or 'info'".into(),
                ));
            }
            Some(low)
        }
        None => None,
    };

    let norm_cat = filter
        .category
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|c| normalize_category_code(c, ""));

    let norm_lp = filter
        .law_path
        .map(str::trim)
        .map(|s| s.trim_matches('/'))
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let raw_q = filter.q.map(str::trim).unwrap_or("");
    let pgr_q = prepare_pgroonga_query(raw_q);
    let safe_limit = filter.limit.clamp(1, 200);
    let safe_offset = filter.offset.max(0);

    match list_global_diagnostics_inner(
        pool,
        norm_cat.as_deref(),
        norm_sev.as_deref(),
        filter.reviewed_only,
        filter.drafting_errors_only,
        norm_lp.as_deref(),
        &pgr_q,
        raw_q,
        safe_limit,
        safe_offset,
        true,
    )
    .await
    {
        Ok(resp) => Ok(resp),
        Err(_) if !pgr_q.is_empty() => {
            list_global_diagnostics_inner(
                pool,
                norm_cat.as_deref(),
                norm_sev.as_deref(),
                filter.reviewed_only,
                filter.drafting_errors_only,
                norm_lp.as_deref(),
                &pgr_q,
                raw_q,
                safe_limit,
                safe_offset,
                false,
            )
            .await
        }
        Err(e) => Err(e),
    }
}

#[allow(clippy::too_many_arguments)]
async fn list_global_diagnostics_inner(
    pool: &PgPool,
    norm_cat: Option<&str>,
    norm_sev: Option<&str>,
    reviewed_only: bool,
    drafting_errors_only: bool,
    norm_lp: Option<&str>,
    pgr_q: &str,
    raw_q: &str,
    safe_limit: i64,
    safe_offset: i64,
    use_query_syntax: bool,
) -> AppResult<GlobalDiagnosticsResponse> {
    let summary_fut = get_global_summary(pool);

    let count_fut = async {
        let mut qb: QueryBuilder<Postgres> =
            QueryBuilder::new("SELECT COUNT(*) FROM diagnostics WHERE 1=1");
        push_diag_where(
            &mut qb,
            norm_cat,
            norm_sev,
            reviewed_only,
            drafting_errors_only,
            norm_lp,
            pgr_q,
            raw_q,
            use_query_syntax,
        );
        qb.build_query_scalar::<i64>()
            .fetch_one(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Diagnostics filtered count failed: {e}")))
    };

    let items_fut = async {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            r#"
            SELECT
                id, law_path, law_title, kind_label, file, article_num,
                severity, category, category_label, message, line_no, snippet,
                reviewed, review_verdict, review_note
            FROM diagnostics
            WHERE 1=1
            "#,
        );
        push_diag_where(
            &mut qb,
            norm_cat,
            norm_sev,
            reviewed_only,
            drafting_errors_only,
            norm_lp,
            pgr_q,
            raw_q,
            use_query_syntax,
        );
        qb.push(
            r#"
            ORDER BY
                is_drafting_error DESC,
                CASE severity WHEN 'error' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END ASC,
                reviewed DESC,
                (file IS NOT NULL) DESC,
                CASE category
                    WHEN 'dangling_ref' THEN 0
                    WHEN 'dead_fine' THEN 1
                    WHEN 'stale_amount' THEN 2
                    WHEN 'same_day_conflict' THEN 3
                    WHEN 'late_extension' THEN 4
                    WHEN 'placeholder_ref' THEN 5
                    WHEN 'repeal_gap' THEN 6
                    WHEN 'retroactive_date' THEN 7
                    ELSE 8
                END ASC,
                id ASC
            LIMIT 
            "#,
        )
        .push_bind(safe_limit)
        .push(" OFFSET ")
        .push_bind(safe_offset);

        let rows = qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Diagnostics list query failed: {e}")))?;

        Ok::<Vec<GlobalDiagnosticItem>, AppError>(
            rows.into_iter()
                .map(|r| {
                    let sev_raw: String = r.try_get("severity").unwrap_or_else(|_| "info".into());
                    let file: Option<String> = r
                        .try_get::<Option<String>, _>("file")
                        .ok()
                        .flatten()
                        .filter(|s| !s.is_empty());
                    let article_num: Option<String> = r
                        .try_get::<Option<String>, _>("article_num")
                        .ok()
                        .flatten()
                        .filter(|s| !s.is_empty());
                    let snippet: Option<String> = r
                        .try_get::<Option<String>, _>("snippet")
                        .ok()
                        .flatten()
                        .filter(|s| !s.is_empty());
                    GlobalDiagnosticItem {
                        id: r.try_get("id").unwrap_or_default(),
                        law_path: r.try_get("law_path").unwrap_or_default(),
                        law_title: r.try_get("law_title").unwrap_or_default(),
                        kind_label: r.try_get("kind_label").unwrap_or_default(),
                        file,
                        article_num,
                        severity: DiagnosticSeverity::from_str_lossy(&sev_raw),
                        category: r.try_get("category").unwrap_or_default(),
                        category_label: r.try_get("category_label").unwrap_or_default(),
                        message: r.try_get("message").unwrap_or_default(),
                        line_no: r.try_get("line_no").ok().flatten(),
                        snippet,
                        reviewed: r.try_get("reviewed").unwrap_or(false),
                        review_verdict: r.try_get("review_verdict").ok().flatten(),
                        review_note: r.try_get("review_note").ok().flatten(),
                    }
                })
                .collect(),
        )
    };

    let (summary, filtered_total, items) = tokio::try_join!(summary_fut, count_fut, items_fut)?;
    let index_ready = summary.total_flags > 0;

    Ok(GlobalDiagnosticsResponse {
        index_ready,
        total_flags: summary.total_flags,
        total_reviewed: summary.total_reviewed,
        drafting_error_count: summary.drafting_error_count,
        filtered_total,
        categories: summary.categories,
        items,
    })
}

/// 2-pass deduplicated merger of `flags.csv` + `reviewed.csv` for native Rust ingestion.
pub fn load_merged_vulnerability_csv_rows(
    vuln_data_dir: &std::path::Path,
) -> AppResult<Vec<HashMap<String, String>>> {
    let flags_path = vuln_data_dir.join("flags.csv");
    let reviewed_path = vuln_data_dir.join("reviewed.csv");
    if !flags_path.is_file() && !reviewed_path.is_file() {
        return Ok(Vec::new());
    }

    let read_csv_maps = |path: &std::path::Path| -> AppResult<Vec<HashMap<String, String>>> {
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let content = std::fs::read_to_string(path)?;
        let content = content.strip_prefix('\u{feff}').unwrap_or(&content);
        let mut rdr = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(content.as_bytes());
        let headers: Vec<String> = rdr
            .headers()
            .map_err(|e| AppError::Internal(format!("CSV header error in {:?}: {e}", path)))?
            .iter()
            .map(|h| h.trim().to_string())
            .collect();
        let mut out = Vec::new();
        for rec_res in rdr.records() {
            let rec = match rec_res {
                Ok(r) => r,
                Err(_) => continue,
            };
            let mut map = HashMap::with_capacity(headers.len());
            for (i, h) in headers.iter().enumerate() {
                if !h.is_empty() {
                    map.insert(h.clone(), rec.get(i).unwrap_or("").to_string());
                }
            }
            if !map.is_empty() {
                out.push(map);
            }
        }
        Ok(out)
    };

    type ExactKey = (String, String, String, String, String);
    type LooseKey = (String, String, String, String);

    let row_keys = |row: &HashMap<String, String>| -> (ExactKey, LooseKey) {
        let det = normalize_category_code(
            row.get("category").map(String::as_str).unwrap_or(""),
            row.get("detector").map(String::as_str).unwrap_or(""),
        );
        let path = row
            .get("path")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let dt = row
            .get("date")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let reference = row
            .get("reference")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let summ: String = row
            .get("summary")
            .map(|s| s.trim().chars().take(120).collect())
            .unwrap_or_default();
        (
            (det.clone(), path.clone(), dt.clone(), reference.clone(), summ),
            (det, path, dt, reference),
        )
    };

    let reviewed_rows = read_csv_maps(&reviewed_path)?;
    let mut flags_rows = read_csv_maps(&flags_path)?;

    let mut rev_exact: HashMap<ExactKey, Vec<usize>> = HashMap::new();
    let mut rev_loose: HashMap<LooseKey, Vec<usize>> = HashMap::new();
    for (idx, rrow) in reviewed_rows.iter().enumerate() {
        let (ke, kl) = row_keys(rrow);
        rev_exact.entry(ke).or_default().push(idx);
        rev_loose.entry(kl).or_default().push(idx);
    }

    let mut matched_rev: HashSet<usize> = HashSet::new();
    let mut enriched_flags: HashSet<usize> = HashSet::new();

    let apply_review = |target: &mut HashMap<String, String>, src: &HashMap<String, String>| {
        for field in ["review", "survives_rebuttal", "review_note"] {
            let t_empty = target
                .get(field)
                .map(|s| s.trim().is_empty())
                .unwrap_or(true);
            if t_empty {
                if let Some(sv) = src.get(field).filter(|s| !s.trim().is_empty()) {
                    target.insert(field.to_string(), sv.clone());
                }
            }
        }
    };

    // Pass 1: flags.csv rows that already carry a review
    for (f_idx, row) in flags_rows.iter_mut().enumerate() {
        if row
            .get("review")
            .map(|s| s.trim().is_empty())
            .unwrap_or(true)
        {
            continue;
        }
        let (ke, kl) = row_keys(row);
        let mut found = rev_exact
            .get(&ke)
            .and_then(|v| v.iter().copied().find(|i| !matched_rev.contains(i)));
        if found.is_none() {
            found = rev_loose
                .get(&kl)
                .and_then(|v| v.iter().copied().find(|i| !matched_rev.contains(i)));
        }
        if let Some(ri) = found {
            matched_rev.insert(ri);
            enriched_flags.insert(f_idx);
            apply_review(row, &reviewed_rows[ri]);
        }
    }

    // Pass 2: enrich remaining flags.csv rows
    for (f_idx, row) in flags_rows.iter_mut().enumerate() {
        if enriched_flags.contains(&f_idx) {
            continue;
        }
        let (ke, kl) = row_keys(row);
        let mut found = rev_exact
            .get(&ke)
            .and_then(|v| v.iter().copied().find(|i| !matched_rev.contains(i)));
        if found.is_none() {
            let f_summ_empty = row
                .get("summary")
                .map(|s| s.trim().is_empty())
                .unwrap_or(true);
            found = rev_loose.get(&kl).and_then(|v| {
                v.iter().copied().find(|&i| {
                    if matched_rev.contains(&i) {
                        return false;
                    }
                    let r_summ_empty = reviewed_rows[i]
                        .get("summary")
                        .map(|s| s.trim().is_empty())
                        .unwrap_or(true);
                    f_summ_empty || r_summ_empty
                })
            });
        }
        if let Some(ri) = found {
            matched_rev.insert(ri);
            apply_review(row, &reviewed_rows[ri]);
        }
    }

    for (idx, rrow) in reviewed_rows.into_iter().enumerate() {
        if !matched_rev.contains(&idx) {
            flags_rows.push(rrow);
        }
    }

    Ok(flags_rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lawide_models::{ParenRange, ParsedParagraph, RefKind, RefSpan, RefSpanType};

    #[test]
    fn test_category_normalization_and_review() {
        assert_eq!(normalize_category_code("Dead fines", ""), "dead_fine");
        assert_eq!(normalize_category_code("削られた規定の引用", ""), "dangling_ref");
        assert_eq!(normalize_category_code("", "lapsed-limit"), "lapsed_limit");

        let (rev, verdict, is_err) = classify_review("candidate_defect", "yes");
        assert!(rev);
        assert_eq!(verdict.as_deref(), Some("drafting_error"));
        assert!(is_err);
        assert_eq!(
            assign_severity("lapsed_limit", rev, verdict.as_deref(), is_err),
            DiagnosticSeverity::Error
        );
    }

    #[test]
    fn test_live_complexity_and_lints() {
        let long_text = "あ".repeat(420);
        let parsed = ParsedArticleResult {
            article_num: "第二条".to_string(),
            caption: "定義".to_string(),
            paragraphs: vec![
                ParsedParagraph {
                    line_no: 1,
                    para_num: None,
                    text: "（定義）".to_string(),
                    kind: ParagraphKind::Heading,
                    ..Default::default()
                },
                ParsedParagraph {
                    line_no: 2,
                    para_num: Some(1),
                    text: "本法（第一（第二（第三）を含む）という）は第九十九条による。".to_string(),
                    kind: ParagraphKind::Paragraph,
                    parens: vec![
                        ParenRange { start: 2, end: 20, depth: 1 },
                        ParenRange { start: 5, end: 16, depth: 2 },
                        ParenRange { start: 8, end: 12, depth: 3 },
                    ],
                    spans: vec![ArticleSpan::Reference(RefSpan {
                        span_type: RefSpanType::Reference,
                        start: 21,
                        end: 26,
                        text: "第九十九条".to_string(),
                        resolved: false,
                        ref_kind: RefKind::SameLaw,
                        ..Default::default()
                    })],
                    ..Default::default()
                },
                ParsedParagraph {
                    line_no: 3,
                    para_num: Some(2),
                    text: long_text,
                    kind: ParagraphKind::Paragraph,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let (metrics, lints) = compute_article_complexity_and_lints(&parsed);
        assert_eq!(metrics.max_paren_depth, 3);
        assert_eq!(metrics.unresolved_ref_count, 1);
        assert!(lints.iter().any(|l| l.category == "deep_parens"));
        assert!(lints.iter().any(|l| l.category == "unresolved_ref"));
        assert!(lints.iter().any(|l| l.category == "long_paragraph"));
    }
}
