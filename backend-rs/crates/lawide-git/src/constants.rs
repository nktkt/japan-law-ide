//! Constants, kind labels, curated featured Japanese laws, statutory ordering (`jiten`),
//! and lightweight article header / chapter extractors.

use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;

/// Canonical ordering of law categories matching `lexifina/japan-law` `data/paths.json`.
pub const KIND_ORDER: &[&str] = &[
    "constitution",
    "act",
    "cabinet-order",
    "imperial-ordinance",
    "dajokan-proclamation",
    "dajokan-notice",
    "ministerial-ordinance",
    "rule",
    "regulation",
    "pm-decision",
    "other",
];

/// Map a law kind slug to its canonical Japanese label.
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

/// Whether `kind` is one of the known canonical law category slugs.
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

/// Canonical display rank of a law kind slug.
pub fn kind_rank(kind: &str) -> usize {
    KIND_ORDER
        .iter()
        .position(|&k| k == kind)
        .unwrap_or(99)
}

/// Curated 20 major Japanese laws for `featured=true` (in display priority order).
/// Tuple: `(display_name, match_titles, preferred_law_paths)`.
pub const FEATURED_LAW_SPECS: &[(&str, &[&str], &[&str])] = &[
    ("日本国憲法", &["日本国憲法"], &["constitution/1946"]),
    ("民法", &["民法"], &["act/1896/089"]),
    ("刑法", &["刑法"], &["act/1907/045"]),
    ("商法", &["商法"], &["act/1899/048"]),
    ("会社法", &["会社法"], &["act/2005/086"]),
    ("民事訴訟法", &["民事訴訟法"], &["act/1996/109"]),
    ("刑事訴訟法", &["刑事訴訟法"], &["act/1948/131"]),
    ("労働基準法", &["労働基準法"], &["act/1947/049"]),
    ("労働契約法", &["労働契約法"], &["act/2007/128"]),
    (
        "個人情報保護法",
        &["個人情報の保護に関する法律"],
        &["act/2003/057"],
    ),
    ("著作権法", &["著作権法"], &["act/1970/048"]),
    ("行政手続法", &["行政手続法"], &["act/1993/088"]),
    (
        "独占禁止法",
        &["私的独占の禁止及び公正取引の確保に関する法律"],
        &["act/1947/054"],
    ),
    ("金融商品取引法", &["金融商品取引法"], &["act/1948/025"]),
    ("借地借家法", &["借地借家法"], &["act/1991/090"]),
    (
        "特定商取引法",
        &["特定商取引に関する法律"],
        &["act/1976/057"],
    ),
    ("消費税法", &["消費税法"], &["act/1988/108"]),
    ("所得税法", &["所得税法"], &["act/1965/033"]),
    ("法人税法", &["法人税法"], &["act/1965/034"]),
    ("道路交通法", &["道路交通法"], &["act/1960/105"]),
];

/// Non-substantive markdown filenames skipped in TOC and mishiko article listings.
pub fn is_skip_toc_name(file_name: &str) -> bool {
    matches!(
        file_name.to_ascii_lowercase().as_str(),
        "readme.md" | "toc.md" | "title.md" | "index.md" | "acts.md"
    )
}

const APPDX_ORDER: &[&str] = &[
    "table", "note", "style", "appdx", "fig", "format", "tablex",
];
const AMEND_KIND_ORDER: &[&str] = &["co", "io", "m", "r", "df", "x"];

fn era_info(ch: char) -> Option<(u64, u64)> {
    match ch {
        'm' => Some((1867, 0)),
        't' => Some((1911, 1)),
        's' => Some((1925, 2)),
        'h' => Some((1988, 3)),
        'r' => Some((2018, 4)),
        _ => None,
    }
}

/// Official statutory file ordering key matching `tools/jiten.py` `_place()`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum JitenPlace {
    Numeric(Vec<u64>),
    Fallback(String),
}

fn art_place_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^art-(\d+)((?:-\d+)*)(?:-to-\d+(?:-\d+)*)?$").unwrap())
}

fn suppl_orig_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^suppl/original(?:-(\d+))?$").unwrap())
}

fn suppl_simple_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^suppl/([a-z])(\d+)-(\d+)(?:-(\d+))?$").unwrap())
}

fn suppl_dated_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^suppl/([a-z])(\d+)-(\d{4})-([a-z]+)(\d+)(?:-(\d+))?$").unwrap()
    })
}

fn appdx_table_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(main-appdx|appdx)/table((?:-\d+)*)$").unwrap())
}

fn appdx_other_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(main-appdx|appdx)/([a-z]+)-(\d+)$").unwrap())
}

/// Compute official statutory ordering key matching `tools/jiten.py` `_place()`.
pub fn jiten_place(rel_file: &str) -> JitenPlace {
    let name = rel_file.strip_suffix(".md").unwrap_or(rel_file);
    match name {
        "title" => return JitenPlace::Numeric(vec![0]),
        "enact" => return JitenPlace::Numeric(vec![0, 1]),
        "joyu" => return JitenPlace::Numeric(vec![0, 2]),
        "toc" => return JitenPlace::Numeric(vec![1]),
        "preamble" => return JitenPlace::Numeric(vec![2]),
        "main" => return JitenPlace::Numeric(vec![3, 0]),
        _ => {}
    }

    if let Some(cap) = art_place_re().captures(name) {
        let mut key = vec![3, cap[1].parse::<u64>().unwrap_or(0)];
        if let Some(tail) = cap.get(2) {
            for seg in tail.as_str().split('-').skip(1) {
                if !seg.is_empty() {
                    if let Ok(n) = seg.parse::<u64>() {
                        key.push(n);
                    }
                }
            }
        }
        return JitenPlace::Numeric(key);
    }

    if let Some(cap) = suppl_orig_re().captures(name) {
        let sub = cap
            .get(1)
            .and_then(|m| m.as_str().parse::<u64>().ok())
            .unwrap_or(0);
        return JitenPlace::Numeric(vec![4, 0, 0, 0, 0, 0, sub]);
    }

    if let Some(cap) = suppl_simple_re().captures(name) {
        if let Some(ch) = cap[1].chars().next() {
            if let Some((era_start, era_idx)) = era_info(ch) {
                let yr = cap[2].parse::<u64>().unwrap_or(0);
                let num = cap[3].parse::<u64>().unwrap_or(0);
                let sub = cap
                    .get(4)
                    .and_then(|m| m.as_str().parse::<u64>().ok())
                    .unwrap_or(0);
                return JitenPlace::Numeric(vec![4, era_start + yr, era_idx, 0, 0, num, sub]);
            }
        }
    }

    if let Some(cap) = suppl_dated_re().captures(name) {
        if let Some(ch) = cap[1].chars().next() {
            if let Some((era_start, era_idx)) = era_info(ch) {
                if let Some(kind_pos) = AMEND_KIND_ORDER.iter().position(|&k| k == &cap[4]) {
                    let yr = cap[2].parse::<u64>().unwrap_or(0);
                    let mmdd = cap[3].parse::<u64>().unwrap_or(0);
                    let num = cap[5].parse::<u64>().unwrap_or(0);
                    let sub = cap
                        .get(6)
                        .and_then(|m| m.as_str().parse::<u64>().ok())
                        .unwrap_or(0);
                    return JitenPlace::Numeric(vec![
                        4,
                        era_start + yr,
                        era_idx,
                        mmdd,
                        (kind_pos + 1) as u64,
                        num,
                        sub,
                    ]);
                }
            }
        }
    }

    if let Some(cap) = appdx_table_re().captures(name) {
        let mut key = if &cap[1] == "main-appdx" {
            vec![3, 1_000_000, 0]
        } else {
            vec![5, 0]
        };
        let mut pushed_tail = false;
        if let Some(tail) = cap.get(2) {
            for seg in tail.as_str().split('-').skip(1) {
                if !seg.is_empty() {
                    if let Ok(n) = seg.parse::<u64>() {
                        key.push(n);
                        pushed_tail = true;
                    }
                }
            }
        }
        if !pushed_tail {
            key.push(0);
        }
        return JitenPlace::Numeric(key);
    }

    if let Some(cap) = appdx_other_re().captures(name) {
        if let Some(appdx_pos) = APPDX_ORDER.iter().position(|&k| k == &cap[2]) {
            let num = cap[3].parse::<u64>().unwrap_or(0);
            let mut key = if &cap[1] == "main-appdx" {
                vec![3, 1_000_000]
            } else {
                vec![5]
            };
            key.push(appdx_pos as u64);
            key.push(num);
            return JitenPlace::Numeric(key);
        }
    }

    JitenPlace::Fallback(name.to_string())
}

fn art_file_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^art-(.+)\.md$").unwrap())
}

/// Derive a normalized article key (e.g. `art-039.md` -> `"39"`, `art-032-2.md` -> `"32-2"`,
/// `suppl/art-001.md` -> `"suppl-1"`).
pub fn article_key_from_file(rel_file: &str) -> String {
    let file_name = Path::new(rel_file)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(rel_file);
    if let Some(cap) = art_file_re().captures(file_name) {
        let norm_parts: Vec<String> = cap[1]
            .split('-')
            .map(|p| {
                if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
                    p.parse::<u64>()
                        .map(|n| n.to_string())
                        .unwrap_or_else(|_| p.to_string())
                } else {
                    p.to_string()
                }
            })
            .collect();
        let key = norm_parts.join("-");
        if rel_file.starts_with("suppl/") {
            return format!("suppl-{key}");
        }
        return key;
    }
    rel_file
        .strip_suffix(".md")
        .unwrap_or(rel_file)
        .to_string()
}

/// Extract `(year, number)` from `law_path`, supporting depths 2..5 (including joint ordinances).
pub fn year_and_number_from_path(law_path: &str, kind: &str) -> (Option<i32>, Option<String>) {
    let parts: Vec<&str> = law_path.split('/').collect();
    if kind == "constitution" {
        let year = parts.get(1).and_then(|p| safe_parse_int(p));
        return (year, None);
    }
    if parts.len() >= 3 {
        let year = safe_parse_int(parts[parts.len() - 2]);
        let num = parts[parts.len() - 1].to_string();
        return (year, Some(num));
    }
    if parts.len() == 2 {
        return (safe_parse_int(parts[1]), None);
    }
    (None, None)
}

/// Derive category kind slug from the first segment of `law_path`.
pub fn kind_from_path(law_path: &str) -> &'static str {
    let first = law_path.split('/').next().unwrap_or("other");
    match first {
        "constitution" => "constitution",
        "act" => "act",
        "cabinet-order" => "cabinet-order",
        "imperial-ordinance" => "imperial-ordinance",
        "dajokan-proclamation" => "dajokan-proclamation",
        "dajokan-notice" => "dajokan-notice",
        "ministerial-ordinance" => "ministerial-ordinance",
        "rule" => "rule",
        "regulation" => "regulation",
        "pm-decision" => "pm-decision",
        _ => "other",
    }
}

fn num_parts_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\d+").unwrap())
}

/// Parse an integer from a string (matching Python `_safe_int`).
pub fn safe_parse_int(raw: &str) -> Option<i32> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(v) = s.parse::<i32>() {
        return Some(v);
    }
    num_parts_re()
        .find(s)
        .and_then(|m| m.as_str().parse::<i32>().ok())
}

// ---------------------------------------------------------------------------
// Fast Article Header & Chapter Extraction (mirrors `parser_bridge.py`)
// ---------------------------------------------------------------------------

fn heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(#{1,6})\s+(.*)$").unwrap())
}

fn caption_paren_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[（(]([^）)]+)[）)]$").unwrap())
}

fn art_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:附則)?(第[一二三四五六七八九十百千〇０-９0-9]+条(?:の[一二三四五六七八九十百千〇０-９0-9]+)*(?:から第[一二三四五六七八九十百千〇０-９0-9]+条(?:の[一二三四五六七八九十百千〇０-９0-9]+)*まで)?)(?:\s*[（(]([^）)]+)[）)])?",
        )
        .unwrap()
    })
}

fn chapter_heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^第[一二三四五六七八九十百千〇]+(?:編|章|節|款|目)").unwrap())
}

fn heading_paren_split_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^([^（(]+?)[（(]([^）)]+)[）)]$").unwrap())
}

/// Fast extraction of `(article_num, caption)` from japan-law markdown without full span analysis.
pub fn extract_quick_article_header(raw_markdown: &str, file_name: &str) -> (String, String) {
    let mut article_num = String::new();
    let mut caption = String::new();
    let mut first_non_chapter_heading = String::new();

    for line in raw_markdown.lines().take(18) {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        if let Some(hm) = heading_re().captures(s) {
            let heading_text = hm[2].trim();
            if chapter_heading_re().is_match(heading_text) {
                continue;
            }
            if let Some(am) = art_prefix_re().captures(heading_text) {
                if article_num.is_empty() {
                    article_num = am[1].to_string();
                }
                if let Some(g2) = am.get(2) {
                    if caption.is_empty() {
                        caption = g2.as_str().trim().to_string();
                    }
                }
            } else if let Some(cm) = caption_paren_re().captures(heading_text) {
                if caption.is_empty() {
                    caption = cm[1].trim().to_string();
                }
            } else if first_non_chapter_heading.is_empty() {
                first_non_chapter_heading = heading_text.to_string();
            }
            continue;
        }

        if let Some(cm) = caption_paren_re().captures(s) {
            if caption.is_empty() {
                caption = cm[1].trim().to_string();
            }
            continue;
        }

        if let Some(am) = art_prefix_re().captures(s) {
            if article_num.is_empty() {
                article_num = am[1].to_string();
                if let Some(g2) = am.get(2) {
                    if caption.is_empty() {
                        caption = g2.as_str().trim().to_string();
                    }
                }
                break;
            }
        }

        if !article_num.is_empty() {
            break;
        }
    }

    if article_num.is_empty() {
        if !first_non_chapter_heading.is_empty() {
            if let Some(mp) = heading_paren_split_re().captures(&first_non_chapter_heading) {
                article_num = mp[1].trim().to_string();
                if caption.is_empty() {
                    caption = mp[2].trim().to_string();
                }
            } else {
                article_num = first_non_chapter_heading;
            }
        } else {
            article_num = Path::new(file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(file_name)
                .to_string();
        }
    }

    (article_num, caption)
}

/// Extract leading structural `## ` chapter/part/section headings from the top of an article.
pub fn extract_leading_chapters(raw_markdown: &str) -> Vec<String> {
    let mut chapters = Vec::new();
    for line in raw_markdown.lines().take(12) {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        if let Some(hm) = heading_re().captures(s) {
            let heading_text = hm[2].trim();
            if chapter_heading_re().is_match(heading_text)
                || matches!(heading_text, "本則" | "附則" | "前文")
            {
                chapters.push(heading_text.to_string());
            }
            continue;
        }
        // Stop once we reach caption or article body
        break;
    }
    chapters
}
