//! Japanese Legal Intelligence & Static Analysis Engine.
//!
//! Line-preserving Markdown parser (`line_no` 1-indexed matching `git blame` 1-to-1),
//! nested full-width parentheses tracker (`ParenRange`), statutory cross-reference
//! extractor & resolver (`RefSpan`), statutory definition & law-alias extractor
//! (`DefSpan`, `DefinitionInfo`), fast same-law incoming reference search
//! (`find_incoming_references`), and parallel-friendly cross-law reference extractor
//! (`extract_cross_law_refs_for_law`).
//!
//! CRITICAL INVARIANT: Every `start` and `end` in `RefSpan`, `DefSpan`, and `ParenRange`
//! is a **Unicode scalar `char` index** (NOT a UTF-8 byte offset), guaranteeing exact
//! alignment with frontend `Array.from(text).slice(start, end)`.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use lawide_models::{
    ArticleSpan, DefSpan, DefSpanType, DefinitionInfo, IncomingReference, ParagraphKind,
    ParenRange, ParsedArticleResult, ParsedParagraph, RefKind, RefSpan, RefSpanType,
    ReferenceSummary,
};
use lru::LruCache;
use parking_lot::Mutex;
use regex::Regex;

use crate::numerals::{
    art_filename_re, art_range_filename_re, article_key_to_default_filename, article_key_to_kanji,
    branch_item_re, filename_to_article_key, fullwidth_to_ascii, generic_law_stopwords,
    get_law_dir_index, kanji_to_int, kind_priority, law_num_re, normalize_law_num,
    normalize_rel_file, parse_article_num_to_key, split_lines_exact, CharMap, LawCatalogIndex,
    LawDirIndex, ReverseTrie, NUM_CHAR_CLASS,
};

// ---------------------------------------------------------------------------
// Constants & Compiled Regexes
// ---------------------------------------------------------------------------

const IROHA_CHARS: &str =
    "イロハニホヘトチリヌルヲワカヨタレソツネナラムウヰノオクヤマケフコエテアサキユメミシヱヒモセスン";

pub(crate) fn article_core_pattern() -> String {
    format!(r"(?:附則)?第{0}+条(?:の{0}+)*", NUM_CHAR_CLASS)
}

fn para_tail_pattern(p: &str) -> String {
    format!(
        r"(?:第(?P<{p}_para>{n}+)項(?:から第(?P<{p}_para_end>{n}+)項まで)?(?:第(?P<{p}_item>{n}+(?:の{n}+)*)号|各号)?|第(?P<{p}_item_only>{n}+(?:の{n}+)*)号)?",
        p = p,
        n = NUM_CHAR_CLASS
    )
}

fn definition_stopwords() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "もの", "こと", "これ", "それ", "当該", "場合", "規定", "法律", "政令", "省令",
            "府令", "規則", "命令", "条例", "前項", "次項", "同項", "前条", "次条", "同条",
            "各号", "本文", "ただし書", "全部", "一部", "その他", "これら", "いずれか", "期間",
            "金額", "日数", "時間", "部分", "事項", "方法", "要件", "基準",
        ]
        .into_iter()
        .collect()
    })
}

fn conjunction_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:及び|並びに|又は|若しくは|、)$").unwrap())
}

fn md_heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(#{1,6})\s+(.+?)\s*$").unwrap())
}

fn structural_heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^(?:第{}+?(?:編|章|節|款|目)|前文|目次)(?:[\s　]|$)",
            NUM_CHAR_CLASS
        ))
        .unwrap()
    })
}

fn standalone_caption_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^（([^（）]+)）\s*$").unwrap())
}

fn heading_art_caption_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let art = article_core_pattern();
        Regex::new(&format!(
            r"^(?P<art>{})(?:[\s　]*（(?P<cap>[^（）]+)）)?(?:\s*[-—–:]\s*(?P<cap2>.+))?$",
            art
        ))
        .unwrap()
    })
}

fn heading_appdx_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^(?P<art>別表(?:第?{}+)?)(?:[\s　]*（(?P<cap>[^（）]+)）)?$",
            NUM_CHAR_CLASS
        ))
        .unwrap()
    })
}

fn heading_cap_only_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^（(?P<cap>[^（）]+)）$").unwrap())
}

fn heading_suppl_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^附[\s　]*則").unwrap())
}

fn leading_art_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let art = article_core_pattern();
        Regex::new(&format!(
            r"^(?P<prefix>\*\*)?(?P<art>{0}(?:から{0}まで)?)(?P<suffix>\*\*)?(?:[\s　]+|$)",
            art
        ))
        .unwrap()
    })
}

fn para_num_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:\*\*)?(?P<num>[0-9０-９]{1,3}|[①②③④⑤⑥⑦⑧⑨⑩⑪⑫⑬⑭⑮⑯⑰⑱⑲⑳])(?:\*\*)?(?:[．.]?[\s　]+)",
        )
        .unwrap()
    })
}

fn item_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?P<indent>[ \t]*)(?P<bullet>[-*+]\s+)?(?:\*\*)?(?P<marker>[一二三四五六七八九十百]+(?:の[一二三四五六七八九十百]+)*)(?:\*\*)?(?:[．.]?[\s　]+)",
        )
        .unwrap()
    })
}

fn subitem_iroha_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^(?P<indent>[ \t]*)(?P<bullet>[-*+]\s+)?(?:\*\*)?(?P<marker>[{}])(?:\*\*)?(?:[．.]?[\s　]+)",
            IROHA_CHARS
        ))
        .unwrap()
    })
}

fn subitem_paren_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?P<indent>[ \t]*)(?P<bullet>[-*+]\s+)?(?:\*\*)?(?P<marker>(?:（[0-9０-９一二三四五六七八九十イロハニホヘトチリヌルヲワカヨタレソツネナラム]+）|\([0-9]+\)))(?:\*\*)?[\s　]+",
        )
        .unwrap()
    })
}

fn statutory_intro_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"この(?P<scope_word>法律|政令|省令|府令|規則|条例|編|章|節|款|条|項)(?:において|で)[、,]?",
        )
        .unwrap()
    })
}

fn term_toha_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:「(?P<qterm>[^「」]{1,40})」|(?:^|[、。　\s])(?P<bterm>[一-龥ァ-ヶー々]{2,18}))とは、",
        )
        .unwrap()
    })
}

fn item_def_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"この(?P<scope_word>法律|政令|省令|府令|規則|条例|編|章|節|条)において[、,]?次の各号に掲げる用語の意義は",
        )
        .unwrap()
    })
}

fn item_def_entry_space_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:[ \t]*)(?:[-*+]\s+)?(?:\*\*)?[一二三四五六七八九十百]+(?:の[一二三四五六七八九十百]+)*(?:\*\*)?[\s　]+(?:「(?P<qterm>[^「」]{1,40})」|(?P<bterm>[^\s　「」、。]{2,30}))[\s　]+(?P<body_text>.+)$",
        )
        .unwrap()
    })
}

fn paren_ika_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:以下(?:(?P<scope_clause>この(?:法律|政令|省令|府令|規則|条例|編|章|節|款|条|項)|前項|次項|本条|第[一二三四五六七八九十百]+(?:編|章|節|項|号))において)?|(?P<explicit_scope>この(?:法律|政令|省令|府令|規則|条例|編|章|節|款|条|項)|前項|次項|本条|第[一二三四五六七八九十百]+(?:編|章|節|項|号))において)(?:単に)?「(?P<term>[^「」]{1,40})」と(?:いう|総称する|略称する)",
        )
        .unwrap()
    })
}

fn quoted_before_paren_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"「(?P<term>[^「」]{2,40})」$").unwrap())
}

fn unquoted_term_before_paren_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?P<term>[一-龥ァ-ヶー々]{2,25})$").unwrap())
}

fn inline_gloss_end_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:をいう|とする)。?(?:(?P<same_clause>以下(?:(?P<same_scope>この(?:法律|政令|省令|府令|規則|条例|編|章|節|款|条|項)|[^。]{1,20})において)?同じ|(?P<local_same>[^。]{1,20}において同じ))。?)?$",
        )
        .unwrap()
    })
}

fn law_name_before_paren_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?P<law_title>[一-龥ぁ-んァ-ヶー・々、]{2,80}(?:法律|憲法|法|政令|省令|府令|規則|規程|条例|令))$",
        )
        .unwrap()
    })
}

pub(crate) fn pure_law_alias_paren_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^以下(?:この(?:法律|政令|省令|府令|規則|条例|編|章|節|条)において)?(?:単に)?「[^「」]{1,30}」という。?$",
        )
        .unwrap()
    })
}

fn fallback_law_title_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"([一-龥ァ-ヶー・々A-Za-z0-9０-９]{2,60}(?:法律|憲法|法|政令|省令|府令|規則|規程|条例|令))$",
        )
        .unwrap()
    })
}

fn ref_token_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let art = article_core_pattern();
        let n = NUM_CHAR_CLASS;
        let abs_art = format!(
            r"(?P<abs_art>{0})(?:(?P<abs_range>から{0}まで)|{1})",
            art,
            para_tail_pattern("aa")
        );
        let rel_art = format!(
            r"(?P<rel_art>前条|次条|同条|前{0}+条|次{0}+条|前各条){1}",
            n,
            para_tail_pattern("ra")
        );
        let rel_para = format!(
            r"(?P<rel_para>前項|次項|同項|前{0}+項|前各項|前各号)(?:第(?P<rel_p_item>{0}+(?:の{0}+)*)号|各号)?",
            n
        );
        let local_para = format!(
            r"第(?P<local_para>{0}+)項(?:から第(?P<local_para_end>{0}+)項まで)?(?:第(?P<local_p_item>{0}+(?:の{0}+)*)号|各号)?",
            n
        );
        let chain_item = format!(
            r"(?P<chain_item>第(?P<chain_item_num>{0}+(?:の{0}+)*)号)",
            n
        );
        Regex::new(&format!(
            "{}|{}|{}|{}|{}",
            abs_art, rel_art, rel_para, local_para, chain_item
        ))
        .expect("valid ref_token_re")
    })
}

fn post_paren_art_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let art = article_core_pattern();
        Regex::new(&format!(
            r"^(?P<art>{0})(?:(?P<art_range>から{0}まで)|{1})",
            art,
            para_tail_pattern("pp")
        ))
        .expect("valid post_paren_art_re")
    })
}

fn quick_art_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:附則)?(第[一二三四五六七八九十百千〇０-９0-9]+条(?:の[一二三四五六七八九十百千〇０-９0-9]+)*(?:から第[一二三四五六七八九十百千〇０-９0-9]+条(?:の[一二三四五六七八九十百千〇０-９0-9]+)*まで)?)(?:\s*[（(]([^）)]+)[）)])?",
        )
        .unwrap()
    })
}

fn quick_caption_paren_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[（(]([^）)]+)[）)]$").unwrap())
}

fn quick_chapter_heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^第[一二三四五六七八九十百千〇]+(?:編|章|節|款|目)").unwrap())
}

fn heading_paren_split_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^([^（(]+?)[（(]([^）)]+)[）)]$").unwrap())
}

// ---------------------------------------------------------------------------
// Helper Utilities
// ---------------------------------------------------------------------------

#[inline]
fn circled_num(s: &str) -> Option<i32> {
    let mut chars = s.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let code = ch as u32;
    if (0x2460..=0x2473).contains(&code) {
        Some((code - 0x2460 + 1) as i32)
    } else {
        None
    }
}

#[inline]
pub(crate) fn is_cjk_kanji(ch: char) -> bool {
    let code = ch as u32;
    (0x4E00..=0x9FFF).contains(&code)
}

#[inline]
fn expand_tabs_len(indent: &str, tabsize: usize) -> usize {
    let mut col = 0usize;
    for ch in indent.chars() {
        if ch == '\t' {
            col += tabsize - (col % tabsize);
        } else {
            col += 1;
        }
    }
    col
}

// ---------------------------------------------------------------------------
// Parentheses Tracker
// ---------------------------------------------------------------------------

/// Find all balanced Japanese full-width parentheses `（...）` with 1-indexed depth.
///
/// Returns ranges sorted by `(start, Reverse(end))` using **Unicode scalar `char` indices**
/// so `text.chars().skip(r.start).take(r.end - r.start)` is `"（...）"`.
/// Unmatched stray parentheses are safely ignored.
pub fn find_parens(text: &str) -> Vec<ParenRange> {
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut ranges: Vec<ParenRange> = Vec::new();
    for (char_idx, ch) in text.chars().enumerate() {
        if ch == '（' {
            stack.push((char_idx, stack.len() + 1));
        } else if ch == '）' {
            if let Some((start_idx, depth)) = stack.pop() {
                ranges.push(ParenRange {
                    start: start_idx,
                    end: char_idx + 1,
                    depth,
                });
            }
        }
    }
    ranges.sort_by_key(|r| (r.start, Reverse(r.end)));
    ranges
}

/// Internal byte-offset balanced paren finder: returns `(byte_start, byte_end, depth)` sorted by `(start, -end)`.
pub(crate) fn find_parens_bytes(text: &str) -> Vec<(usize, usize, usize)> {
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut ranges: Vec<(usize, usize, usize)> = Vec::new();
    for (b_idx, ch) in text.char_indices() {
        if ch == '（' {
            stack.push((b_idx, stack.len() + 1));
        } else if ch == '）' {
            if let Some((start_b, depth)) = stack.pop() {
                ranges.push((start_b, b_idx + ch.len_utf8(), depth));
            }
        }
    }
    ranges.sort_by_key(|&(s, e, _)| (s, Reverse(e)));
    ranges
}

fn paren_depth_at_bytes(text: &str) -> Vec<usize> {
    let mut depths = vec![0usize; text.len() + 1];
    let mut d = 0usize;
    for (b, ch) in text.char_indices() {
        if ch == '（' {
            depths[b] = d;
            d += 1;
        } else if ch == '）' {
            d = d.saturating_sub(1);
            depths[b] = d;
        } else {
            depths[b] = d;
        }
    }
    depths[text.len()] = d;
    depths
}

/// Remove balanced `（...）` blocks from `segment`. Returns `None` if unbalanced.
pub(crate) fn strip_balanced_parens(segment: &str) -> Option<String> {
    let mut out = String::with_capacity(segment.len());
    let mut depth = 0usize;
    for ch in segment.chars() {
        if ch == '（' {
            depth += 1;
        } else if ch == '）' {
            if depth == 0 {
                return None;
            }
            depth -= 1;
        } else if depth == 0 {
            out.push(ch);
        }
    }
    if depth != 0 {
        return None;
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Quick Header & Chapter Helpers (Used by TOC & Ingester)
// ---------------------------------------------------------------------------

/// Fast extraction of `(article_num, caption)` from japan-law markdown without full span analysis.
pub fn extract_quick_article_header(raw_markdown: &str, file_name: &str) -> (String, String) {
    let mut article_num = String::new();
    let mut caption = String::new();
    let mut first_non_chapter_heading = String::new();

    for line in split_lines_exact(raw_markdown).into_iter().take(18) {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        if let Some(hm) = md_heading_re().captures(s) {
            let heading_text = hm.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            if quick_chapter_heading_re().is_match(heading_text) {
                continue;
            }
            if let Some(am) = quick_art_prefix_re().captures(heading_text) {
                if article_num.is_empty() {
                    article_num = am.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
                }
                if caption.is_empty() {
                    if let Some(c) = am.get(2) {
                        caption = c.as_str().trim().to_string();
                    }
                }
            } else if let Some(cm) = quick_caption_paren_re().captures(heading_text) {
                if caption.is_empty() {
                    caption = cm
                        .get(1)
                        .map(|m| m.as_str().trim().to_string())
                        .unwrap_or_default();
                }
            } else if first_non_chapter_heading.is_empty() {
                first_non_chapter_heading = heading_text.to_string();
            }
            continue;
        }

        if let Some(cm) = quick_caption_paren_re().captures(s) {
            if caption.is_empty() {
                caption = cm
                    .get(1)
                    .map(|m| m.as_str().trim().to_string())
                    .unwrap_or_default();
            }
            continue;
        }

        if let Some(am) = quick_art_prefix_re().captures(s) {
            if article_num.is_empty() {
                article_num = am.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
                if caption.is_empty() {
                    if let Some(c) = am.get(2) {
                        caption = c.as_str().trim().to_string();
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
                article_num = mp
                    .get(1)
                    .map(|m| m.as_str().trim().to_string())
                    .unwrap_or_default();
                if caption.is_empty() {
                    caption = mp
                        .get(2)
                        .map(|m| m.as_str().trim().to_string())
                        .unwrap_or_default();
                }
            } else {
                article_num = first_non_chapter_heading;
            }
        } else {
            article_num = Path::new(file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| file_name.to_string());
        }
    }

    (article_num, caption)
}

/// Extract chapter/part/section headings (`## 第一章　総則`, etc.) appearing at the top of an article.
pub fn extract_leading_chapters(raw_markdown: &str) -> Vec<String> {
    let mut chapters = Vec::new();
    for line in split_lines_exact(raw_markdown).into_iter().take(12) {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        if let Some(hm) = md_heading_re().captures(s) {
            let heading_text = hm.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            if quick_chapter_heading_re().is_match(heading_text)
                || matches!(heading_text, "本則" | "附則" | "前文")
            {
                chapters.push(heading_text.to_string());
            }
            continue;
        }
        break;
    }
    chapters
}

// ---------------------------------------------------------------------------
// Markdown Line Structure Parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct LineStruct {
    pub line_no: i32,
    pub text: String,
    pub kind: ParagraphKind,
    pub para_num: Option<i32>,
    pub effective_para_num: Option<i32>,
    pub indent_level: i32,
    /// UTF-8 byte offset up to which own-article / para marker is skipped.
    pub skip_prefix_byte_end: usize,
    /// Byte-offset balanced parens `(byte_start, byte_end, depth)`.
    pub parens_bytes: Vec<(usize, usize, usize)>,
    pub parse_refs_in_heading: bool,
}

pub(crate) fn parse_markdown_structure(
    raw_markdown: &str,
    file_name: &str,
) -> (String, String, Vec<LineStruct>, HashSet<i32>) {
    let lines = split_lines_exact(raw_markdown);
    let mut structs: Vec<LineStruct> = Vec::with_capacity(lines.len());
    let mut article_num = String::new();
    let mut caption = String::new();
    let mut current_para: Option<i32> = None;
    let mut seen_any_para = false;
    let mut valid_paras: HashSet<i32> = HashSet::new();
    let mut in_frontmatter = false;

    let norm_fn = normalize_rel_file(file_name);
    let is_multi_article_suppl =
        norm_fn.starts_with("suppl/") && !art_filename_re().is_match(&norm_fn);

    for (idx, line) in lines.into_iter().enumerate() {
        let line_no = (idx + 1) as i32;
        let stripped = line.trim();
        let parens_bytes = find_parens_bytes(line);

        // Optional YAML frontmatter at top of file
        if line_no == 1 && stripped == "---" {
            in_frontmatter = true;
            structs.push(LineStruct {
                line_no,
                text: line.to_string(),
                kind: ParagraphKind::Heading,
                para_num: None,
                effective_para_num: None,
                indent_level: 0,
                skip_prefix_byte_end: line.len(),
                parens_bytes,
                parse_refs_in_heading: false,
            });
            continue;
        }
        if in_frontmatter {
            if stripped == "---" {
                in_frontmatter = false;
            }
            structs.push(LineStruct {
                line_no,
                text: line.to_string(),
                kind: ParagraphKind::Heading,
                para_num: None,
                effective_para_num: None,
                indent_level: 0,
                skip_prefix_byte_end: line.len(),
                parens_bytes,
                parse_refs_in_heading: false,
            });
            continue;
        }

        // Blank line
        if stripped.is_empty() {
            structs.push(LineStruct {
                line_no,
                text: line.to_string(),
                kind: ParagraphKind::Blank,
                para_num: None,
                effective_para_num: current_para,
                indent_level: 0,
                skip_prefix_byte_end: 0,
                parens_bytes: Vec::new(),
                parse_refs_in_heading: false,
            });
            continue;
        }

        // Markdown heading (`# ...`, `## 第五章　不法行為`, `# 別表第一（...関係）`)
        if let Some(hm) = md_heading_re().captures(line) {
            let heading_body = hm.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            let mut parse_refs_hdr = false;
            let mut skip_hdr = line.len();

            if structural_heading_re().is_match(heading_body) {
                // Structural heading — do NOT treat as article caption
            } else if let Some(am) = heading_art_caption_re().captures(heading_body) {
                if article_num.is_empty() {
                    article_num = am
                        .name("art")
                        .map(|m| m.as_str().to_string())
                        .unwrap_or_default();
                }
                let cap_cand = am
                    .name("cap")
                    .or_else(|| am.name("cap2"))
                    .map(|m| m.as_str().trim());
                if let Some(c) = cap_cand {
                    if !c.is_empty() && caption.is_empty() {
                        caption = c.to_string();
                    }
                }
            } else if let Some(appdx_m) = heading_appdx_re().captures(heading_body) {
                if article_num.is_empty() {
                    article_num = appdx_m
                        .name("art")
                        .map(|m| m.as_str().to_string())
                        .unwrap_or_default();
                }
                if let Some(cap_c) = appdx_m.name("cap").map(|m| m.as_str()) {
                    if caption.is_empty() {
                        caption = cap_c.trim().to_string();
                    }
                    if cap_c.contains("関係") && cap_c.contains('条') {
                        parse_refs_hdr = true;
                        skip_hdr = line.find('（').unwrap_or(0);
                    }
                }
            } else if let Some(cm) = heading_cap_only_re().captures(heading_body) {
                if caption.is_empty() {
                    caption = cm
                        .name("cap")
                        .map(|m| m.as_str().trim().to_string())
                        .unwrap_or_default();
                }
            } else if article_num.is_empty() && heading_suppl_re().is_match(heading_body) {
                article_num = heading_body
                    .chars()
                    .filter(|c| !c.is_whitespace() && *c != '　')
                    .collect();
            } else if caption.is_empty() && article_num.is_empty() {
                caption = heading_body.to_string();
            }

            structs.push(LineStruct {
                line_no,
                text: line.to_string(),
                kind: ParagraphKind::Heading,
                para_num: None,
                effective_para_num: None,
                indent_level: 0,
                skip_prefix_byte_end: skip_hdr,
                parens_bytes,
                parse_refs_in_heading: parse_refs_hdr,
            });
            continue;
        }

        // Standalone caption line BEFORE first paragraph: `（年次有給休暇）`
        if !seen_any_para || is_multi_article_suppl {
            if let Some(cm) = standalone_caption_re().captures(stripped) {
                if caption.is_empty() && !seen_any_para {
                    caption = cm
                        .get(1)
                        .map(|m| m.as_str().trim().to_string())
                        .unwrap_or_default();
                }
                structs.push(LineStruct {
                    line_no,
                    text: line.to_string(),
                    kind: ParagraphKind::Heading,
                    para_num: None,
                    effective_para_num: None,
                    indent_level: 0,
                    skip_prefix_byte_end: line.len(),
                    parens_bytes,
                    parse_refs_in_heading: false,
                });
                continue;
            }
        }

        // Markdown table / horizontal rule (belongs to preceding paragraph — do NOT increment para_num)
        if stripped.starts_with('|') || matches!(stripped, "---" | "***" | "___") {
            structs.push(LineStruct {
                line_no,
                text: line.to_string(),
                kind: if stripped.starts_with('|') {
                    ParagraphKind::Paragraph
                } else {
                    ParagraphKind::Heading
                },
                para_num: None,
                effective_para_num: current_para,
                indent_level: 0,
                skip_prefix_byte_end: 0,
                parens_bytes,
                parse_refs_in_heading: false,
            });
            continue;
        }

        // Subitem (`    - （１）　...`)
        if let Some(sim_p) = subitem_paren_re().captures(line) {
            if seen_any_para || sim_p.name("bullet").is_some() {
                let indent_spaces =
                    expand_tabs_len(sim_p.name("indent").map(|m| m.as_str()).unwrap_or(""), 2);
                let indent_level = if indent_spaces >= 4 { 3 } else { 2 };
                let end_b = sim_p.get(0).map(|m| m.end()).unwrap_or(0);
                structs.push(LineStruct {
                    line_no,
                    text: line.to_string(),
                    kind: ParagraphKind::Subitem,
                    para_num: None,
                    effective_para_num: current_para,
                    indent_level,
                    skip_prefix_byte_end: end_b,
                    parens_bytes,
                    parse_refs_in_heading: false,
                });
                continue;
            }
        }

        // Subitem (`  - イ　...`)
        if let Some(sim_i) = subitem_iroha_re().captures(line) {
            if seen_any_para || sim_i.name("bullet").is_some() {
                let indent_spaces =
                    expand_tabs_len(sim_i.name("indent").map(|m| m.as_str()).unwrap_or(""), 2);
                let indent_level = if indent_spaces >= 6 { 3 } else { 2 };
                let end_b = sim_i.get(0).map(|m| m.end()).unwrap_or(0);
                structs.push(LineStruct {
                    line_no,
                    text: line.to_string(),
                    kind: ParagraphKind::Subitem,
                    para_num: None,
                    effective_para_num: current_para,
                    indent_level,
                    skip_prefix_byte_end: end_b,
                    parens_bytes,
                    parse_refs_in_heading: false,
                });
                continue;
            }
        }

        // Item line (`- 一　...`, `一　...`, `- 四の二　...`)
        if let Some(im) = item_line_re().captures(line) {
            if seen_any_para || im.name("bullet").is_some() {
                let end_b = im.get(0).map(|m| m.end()).unwrap_or(0);
                structs.push(LineStruct {
                    line_no,
                    text: line.to_string(),
                    kind: ParagraphKind::Item,
                    para_num: None,
                    effective_para_num: current_para,
                    indent_level: 1,
                    skip_prefix_byte_end: end_b,
                    parens_bytes,
                    parse_refs_in_heading: false,
                });
                continue;
            }
        }

        // Leading article number: `第三十九条　使用者は...`
        if !seen_any_para || is_multi_article_suppl {
            if let Some(lm) = leading_art_re().captures(line) {
                if article_num.is_empty() {
                    article_num = lm
                        .name("art")
                        .map(|m| m.as_str().to_string())
                        .unwrap_or_default();
                }
                current_para = Some(1);
                seen_any_para = true;
                valid_paras.insert(1);
                let end_b = lm.get(0).map(|m| m.end()).unwrap_or(0);
                structs.push(LineStruct {
                    line_no,
                    text: line.to_string(),
                    kind: ParagraphKind::Paragraph,
                    para_num: Some(1),
                    effective_para_num: Some(1),
                    indent_level: 0,
                    skip_prefix_byte_end: end_b,
                    parens_bytes,
                    parse_refs_in_heading: false,
                });
                continue;
            }
        }

        // Explicit numbered paragraph (`2　...`, `２　...`, `**2** ...`, `② ...`)
        if let Some(pm) = para_num_re().captures(line) {
            let raw_num = pm.name("num").map(|m| m.as_str()).unwrap_or("");
            let pnum = circled_num(raw_num)
                .or_else(|| fullwidth_to_ascii(raw_num).parse::<i32>().ok())
                .unwrap_or(1);
            current_para = Some(pnum);
            seen_any_para = true;
            valid_paras.insert(pnum);
            let end_b = pm.get(0).map(|m| m.end()).unwrap_or(0);
            structs.push(LineStruct {
                line_no,
                text: line.to_string(),
                kind: ParagraphKind::Paragraph,
                para_num: Some(pnum),
                effective_para_num: Some(pnum),
                indent_level: 0,
                skip_prefix_byte_end: end_b,
                parens_bytes,
                parse_refs_in_heading: false,
            });
            continue;
        }

        // Plain prose paragraph (para 1 after heading, or unnumbered para 2, 3, ... in legacy laws)
        if !seen_any_para {
            current_para = Some(1);
            seen_any_para = true;
            valid_paras.insert(1);
            structs.push(LineStruct {
                line_no,
                text: line.to_string(),
                kind: ParagraphKind::Paragraph,
                para_num: Some(1),
                effective_para_num: Some(1),
                indent_level: 0,
                skip_prefix_byte_end: 0,
                parens_bytes,
                parse_refs_in_heading: false,
            });
        } else {
            let leading_ws = line
                .chars()
                .take_while(|c| matches!(c, ' ' | '\t' | '　'))
                .count();
            let prev_is_item = structs
                .last()
                .map(|s| matches!(s.kind, ParagraphKind::Item | ParagraphKind::Subitem))
                .unwrap_or(false);
            if leading_ws >= 2 && prev_is_item {
                let prev = structs.last().unwrap();
                let kind = prev.kind;
                let indent_level = prev.indent_level;
                structs.push(LineStruct {
                    line_no,
                    text: line.to_string(),
                    kind,
                    para_num: None,
                    effective_para_num: current_para,
                    indent_level,
                    skip_prefix_byte_end: 0,
                    parens_bytes,
                    parse_refs_in_heading: false,
                });
            } else {
                let next_p = current_para.unwrap_or(0) + 1;
                current_para = Some(next_p);
                valid_paras.insert(next_p);
                structs.push(LineStruct {
                    line_no,
                    text: line.to_string(),
                    kind: ParagraphKind::Paragraph,
                    para_num: Some(next_p),
                    effective_para_num: Some(next_p),
                    indent_level: 0,
                    skip_prefix_byte_end: 0,
                    parens_bytes,
                    parse_refs_in_heading: false,
                });
            }
        }
    }

    if article_num.is_empty() {
        if let Some((key, is_suppl)) = filename_to_article_key(file_name) {
            article_num = article_key_to_kanji(&key, is_suppl);
        } else {
            article_num = Path::new(file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| file_name.to_string());
        }
    }

    (article_num, caption, structs, valid_paras)
}

// ---------------------------------------------------------------------------
// Definition & Law-Alias Extraction
// ---------------------------------------------------------------------------

fn scope_from_word(word: Option<&str>) -> &'static str {
    let Some(w) = word else {
        return "law";
    };
    if w.contains('条') || w.contains('項') || w.contains('号') {
        "article"
    } else if w.contains('編') || w.contains('章') || w.contains('節') || w.contains('款') {
        "chapter"
    } else {
        "law"
    }
}

fn clean_def_text(text: &str, max_chars: usize) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut prev_ws = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                cleaned.push(' ');
                prev_ws = true;
            }
        } else {
            cleaned.push(ch);
            prev_ws = false;
        }
    }
    let char_count = cleaned.chars().count();
    if char_count > max_chars {
        let truncated: String = cleaned.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", truncated.trim_end())
    } else {
        cleaned
    }
}

/// Extract `(byte_start, byte_end, phrase_str)` of the concise clause right before `paren_byte_start`.
fn extract_antecedent_phrase(line: &str, paren_byte_start: usize) -> (usize, usize, String) {
    let prefix = &line[..paren_byte_start];
    let mut cut_end: Option<usize> = None;
    for delim in ['。', '、', '（', '　'] {
        if let Some(pos) = prefix.rfind(delim) {
            let after = pos + delim.len_utf8();
            if cut_end.map(|c| after > c).unwrap_or(true) {
                cut_end = Some(after);
            }
        }
    }
    let start1 = cut_end.unwrap_or(0);
    let mut slice = &prefix[start1..];
    let mut phrase = slice.trim();
    if phrase.chars().count() < 2 && start1 > 0 {
        // Look before previous delimiter (stepping safely to a UTF-8 char boundary)
        let mut safe_limit = start1.saturating_sub(1).min(prefix.len());
        while safe_limit > 0 && !prefix.is_char_boundary(safe_limit) {
            safe_limit -= 1;
        }
        let prev_slice = &prefix[..safe_limit];
        let mut cut2_end: Option<usize> = None;
        for delim in ['。', '　'] {
            if let Some(pos) = prev_slice.rfind(delim) {
                let after = pos + delim.len_utf8();
                if cut2_end.map(|c| after > c).unwrap_or(true) {
                    cut2_end = Some(after);
                }
            }
        }
        let start2 = cut2_end.unwrap_or(0);
        slice = &prefix[start2..];
        phrase = slice.trim();
    }
    if phrase.is_empty() {
        return (paren_byte_start, paren_byte_start, String::new());
    }
    let slice_start = slice.as_ptr() as usize - line.as_ptr() as usize;
    let lead_trim = slice.len() - slice.trim_start().len();
    let abs_start = slice_start + lead_trim;
    let abs_end = abs_start + phrase.len();
    (abs_start, abs_end, phrase.to_string())
}

pub(crate) type RawAlias = (String, Option<String>, Option<String>);

pub(crate) fn extract_definitions_and_raw_aliases_from_article(
    raw_markdown: &str,
    law_path: &str,
    file_name: &str,
) -> (Vec<DefinitionInfo>, Vec<RawAlias>) {
    let (article_num, _caption, structs, _valid_paras) =
        parse_markdown_structure(raw_markdown, file_name);
    let mut definitions: Vec<DefinitionInfo> = Vec::new();
    let mut raw_aliases: Vec<RawAlias> = Vec::new();
    let mut seen_defs: HashSet<(String, String, Option<i32>)> = HashSet::new();
    let stopwords = definition_stopwords();

    let mut item_def_scope: Option<&'static str> = None;
    let mut item_def_para: Option<i32> = None;

    let mut add_def = |term: &str,
                       def_kind: &str,
                       para: Option<i32>,
                       def_text: &str,
                       scope: &str| {
        let t = term.trim();
        if t.is_empty() || stopwords.contains(t) || t.chars().count() > 40 {
            return;
        }
        let key = (t.to_string(), file_name.to_string(), para);
        if !seen_defs.insert(key) {
            return;
        }
        definitions.push(DefinitionInfo {
            term: t.to_string(),
            def_kind: def_kind.to_string(),
            def_law: law_path.to_string(),
            def_file: file_name.to_string(),
            def_article_num: article_num.clone(),
            def_para: para,
            def_text: clean_def_text(def_text, 280),
            scope: scope.to_string(),
        });
    };

    for idx in 0..structs.len() {
        let st = &structs[idx];
        if matches!(st.kind, ParagraphKind::Blank | ParagraphKind::Heading) {
            continue;
        }
        let text = st.text.as_str();
        let para = st.effective_para_num;

        if st.kind == ParagraphKind::Paragraph {
            item_def_scope = None;
            item_def_para = None;
            if let Some(hm) = item_def_header_re().captures(text) {
                item_def_scope = Some(scope_from_word(hm.name("scope_word").map(|m| m.as_str())));
                item_def_para = para;
            }
        }

        // Pattern A: Item-list statutory definitions (e.g. 会社法2条, 行政手続法2条)
        if let Some(scope) = item_def_scope {
            if st.kind == ParagraphKind::Item {
                if let Some(em) = item_def_entry_space_re().captures(text) {
                    let term = em
                        .name("qterm")
                        .or_else(|| em.name("bterm"))
                        .map(|m| m.as_str())
                        .unwrap_or("");
                    let mut body_text = em
                        .name("body_text")
                        .map(|m| m.as_str().trim().to_string())
                        .unwrap_or_default();
                    if !term.is_empty()
                        && (body_text.contains("をいう")
                            || body_text.contains("とする")
                            || body_text.contains("に該当する"))
                    {
                        if body_text.contains("次のいずれか") || body_text.contains("次に掲げる")
                        {
                            let mut sub_snippets: Vec<&str> = Vec::new();
                            for look in &structs[idx + 1..] {
                                if matches!(look.kind, ParagraphKind::Paragraph | ParagraphKind::Item)
                                {
                                    break;
                                }
                                if look.kind == ParagraphKind::Subitem {
                                    sub_snippets.push(look.text.trim());
                                    if sub_snippets.len() >= 2 {
                                        break;
                                    }
                                }
                            }
                            if !sub_snippets.is_empty() {
                                body_text.push(' ');
                                body_text.push_str(&sub_snippets.join(" / "));
                            }
                        }
                        add_def(term, "statutory", item_def_para, &body_text, scope);
                    }
                }
            }
        }

        // Pattern B: Explicit statutory definitions (`この法律において「〇〇」とは、...`)
        for intro_m in statutory_intro_re().captures_iter(text) {
            let scope = scope_from_word(intro_m.name("scope_word").map(|m| m.as_str()));
            let body_start = intro_m.get(0).unwrap().end();
            let mut sent_end = text.len();
            let mut p_depth = 0usize;
            for (rel_b, ch) in text[body_start..].char_indices() {
                if ch == '（' {
                    p_depth += 1;
                } else if ch == '）' {
                    p_depth = p_depth.saturating_sub(1);
                } else if ch == '。' && p_depth == 0 {
                    sent_end = body_start + rel_b + ch.len_utf8();
                    break;
                }
            }
            let sentence_body = &text[body_start..sent_end];
            let toha_matches: Vec<_> = term_toha_re().captures_iter(sentence_body).collect();
            for (m_idx, tm) in toha_matches.iter().enumerate() {
                let full_m = tm.get(0).unwrap();
                let rel_pos = full_m.start();
                let prefix_in_sent = &sentence_body[..rel_pos];
                if prefix_in_sent.matches('（').count() > prefix_in_sent.matches('）').count() {
                    continue;
                }
                let term = tm
                    .name("qterm")
                    .or_else(|| tm.name("bterm"))
                    .map(|m| m.as_str())
                    .unwrap_or("");
                if term.is_empty() {
                    continue;
                }
                let clause_start = full_m.start();
                let clause_end = if m_idx + 1 < toha_matches.len() {
                    toha_matches[m_idx + 1].get(0).unwrap().start()
                } else {
                    sentence_body.len()
                };
                let mut clause = sentence_body[clause_start..clause_end].trim().to_string();
                if clause.contains("次の各号") {
                    let mut item_snippets: Vec<&str> = Vec::new();
                    for look in &structs[idx + 1..] {
                        if look.kind == ParagraphKind::Paragraph {
                            break;
                        }
                        if look.kind == ParagraphKind::Item {
                            item_snippets.push(look.text.trim());
                            if item_snippets.len() >= 2 {
                                break;
                            }
                        }
                    }
                    if !item_snippets.is_empty() {
                        clause.push(' ');
                        clause.push_str(&item_snippets.join(" / "));
                    }
                }
                add_def(term, "statutory", para, &clause, scope);
            }
        }

        // Pattern C & D: Balanced parenthetical definitions / abbreviations, inline glosses, & law aliases
        for &(pr_start, pr_end, _depth) in &st.parens_bytes {
            let inner = &text[pr_start + '（'.len_utf8()..pr_end - '）'.len_utf8()];
            let mut handled_ika = false;

            for im in paren_ika_re().captures_iter(inner) {
                let full_im = im.get(0).unwrap();
                let before_im = &inner[..full_im.start()];
                if before_im.matches('（').count() != before_im.matches('）').count() {
                    continue;
                }
                handled_ika = true;
                let term = im
                    .name("term")
                    .map(|m| m.as_str().trim())
                    .unwrap_or("");
                let scope_clause = im
                    .name("scope_clause")
                    .or_else(|| im.name("explicit_scope"))
                    .map(|m| m.as_str());
                let scope = scope_from_word(scope_clause);

                let law_num_m = law_num_re().find(before_im);
                let preceding_text = &text[..pr_start];
                let law_title_m = law_name_before_paren_re().captures(preceding_text);

                if let Some(ln) = law_num_m {
                    raw_aliases.push((
                        term.to_string(),
                        Some(ln.as_str().to_string()),
                        law_title_m
                            .as_ref()
                            .and_then(|c| c.name("law_title").map(|m| m.as_str().to_string())),
                    ));
                } else if let Some(lt) = law_title_m {
                    if let Some(title_m) = lt.name("law_title") {
                        raw_aliases.push((
                            term.to_string(),
                            None,
                            Some(title_m.as_str().to_string()),
                        ));
                    }
                }

                let (_ant_s, _ant_e, antecedent) = extract_antecedent_phrase(text, pr_start);
                let full_def_text = if !antecedent.is_empty() {
                    format!("{}{}", antecedent, &text[pr_start..pr_end])
                } else {
                    text[pr_start..pr_end].to_string()
                };
                add_def(term, "abbreviation", para, &full_def_text, scope);
            }

            // Pattern D: Inline gloss `「〇〇」（...をいう。）` OR unquoted `基準日（...をいう。以下...同じ。）`
            if !handled_ika {
                if let Some(top_inner) = strip_balanced_parens(inner) {
                    if let Some(gm) = inline_gloss_end_re().captures(top_inner.trim()) {
                        let before_paren = &text[..pr_start];
                        let mut term = String::new();
                        if let Some(qm) = quoted_before_paren_re().captures(before_paren) {
                            term = qm
                                .name("term")
                                .map(|m| m.as_str().trim().to_string())
                                .unwrap_or_default();
                        } else if let Some(um) =
                            unquoted_term_before_paren_re().captures(before_paren)
                        {
                            let cand = um
                                .name("term")
                                .map(|m| m.as_str().trim())
                                .unwrap_or("");
                            if !cand.ends_with(['条', '項', '号', '章', '節', '編']) {
                                term = cand.to_string();
                            }
                        }
                        if !term.is_empty() {
                            let same_clause = gm.name("same_clause");
                            let same_scope = gm.name("same_scope").map(|m| m.as_str());
                            let local_same = gm.name("local_same");
                            let scope = if same_clause.is_some()
                                && same_scope.is_none()
                                && local_same.is_none()
                            {
                                "law"
                            } else if same_scope.is_some() {
                                scope_from_word(same_scope)
                            } else {
                                "article"
                            };
                            add_def(&term, "inline", para, inner, scope);
                        }
                    }
                }
            }
        }
    }

    (definitions, raw_aliases)
}

pub(crate) fn check_title_boundary(
    line: &str,
    byte_start: usize,
    matched_title: &str,
    is_alias: bool,
) -> bool {
    if byte_start == 0 {
        return true;
    }
    let Some(prev_ch) = line[..byte_start].chars().next_back() else {
        return true;
    };
    if (matched_title.chars().count() <= 3 || is_alias) && is_cjk_kanji(prev_ch) {
        return false;
    }
    true
}

pub(crate) fn resolve_raw_aliases(
    raw_aliases: &[RawAlias],
    catalog: Option<&LawCatalogIndex>,
) -> HashMap<String, String> {
    static TRIM_RE: OnceLock<Regex> = OnceLock::new();
    let trim_re = TRIM_RE.get_or_init(|| Regex::new(r"^.*?[はをにが、]").unwrap());
    let mut aliases: HashMap<String, String> = HashMap::new();

    for (alias, raw_num, raw_title) in raw_aliases {
        if alias.is_empty() || aliases.contains_key(alias) {
            continue;
        }
        if let Some(cat) = catalog {
            let mut target_lp: Option<String> = None;
            if let Some(rn) = raw_num {
                if let Some(lp) = cat.lookup_law_num(rn) {
                    target_lp = Some(lp.to_string());
                }
            }
            if target_lp.is_none() {
                if let Some(rt) = raw_title {
                    if let Some(lp) = cat.lookup_title(rt) {
                        target_lp = Some(lp.to_string());
                    } else if let Some((s_b, matched, lp)) =
                        cat.reverse_trie.longest_match_ending_at(rt, rt.len())
                    {
                        if check_title_boundary(rt, s_b, matched, false) {
                            target_lp = Some(lp.to_string());
                        }
                    }
                }
            }
            if let Some(lp) = target_lp {
                aliases.insert(alias.clone(), lp);
            }
        } else if let Some(rn) = raw_num {
            aliases.insert(alias.clone(), rn.clone());
        } else if let Some(rt) = raw_title {
            let cleaned = trim_re.replace(rt, "").trim().to_string();
            aliases.insert(
                alias.clone(),
                if cleaned.is_empty() {
                    rt.clone()
                } else {
                    cleaned
                },
            );
        }
    }

    aliases
}

type DefCacheVal = (Vec<DefinitionInfo>, Vec<RawAlias>);

fn law_defs_cache() -> &'static Mutex<LruCache<(PathBuf, String), DefCacheVal>> {
    static CACHE: OnceLock<Mutex<LruCache<(PathBuf, String), DefCacheVal>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::new(NonZeroUsize::new(256).unwrap())))
}

fn def_kind_rank(kind: &str) -> u8 {
    match kind {
        "statutory" => 0,
        "abbreviation" => 1,
        "inline" => 2,
        _ => 9,
    }
}

/// Scan articles in `law_dir` and extract law-wide definitions and law aliases.
///
/// Results are LRU-cached per `(law_dir, law_path)`.
pub fn extract_law_definitions_and_aliases(
    law_dir: &Path,
    law_path: &str,
    catalog: Option<&LawCatalogIndex>,
) -> (Vec<DefinitionInfo>, HashMap<String, String>) {
    let cache_key = (law_dir.to_path_buf(), law_path.to_string());
    {
        let mut cache = law_defs_cache().lock();
        if let Some((raw_defs, raw_aliases)) = cache.get(&cache_key) {
            return (
                raw_defs.clone(),
                resolve_raw_aliases(raw_aliases, catalog),
            );
        }
    }

    if !law_dir.is_dir() {
        return (Vec::new(), HashMap::new());
    }
    let Some(dir_idx) = get_law_dir_index(Some(law_dir), None) else {
        return (Vec::new(), HashMap::new());
    };

    let mut ordered_files: Vec<String> = dir_idx.ordered_main_files.clone();
    let mut seen_f: HashSet<String> = ordered_files.iter().cloned().collect();
    if dir_idx.all_files.contains("main.md") && !seen_f.contains("main.md") {
        ordered_files.insert(0, "main.md".to_string());
        seen_f.insert("main.md".to_string());
    }
    for sf in &dir_idx.all_suppl_files {
        if seen_f.insert(sf.clone()) {
            ordered_files.push(sf.clone());
        }
    }

    let mut all_defs: Vec<DefinitionInfo> = Vec::new();
    let mut all_raw_aliases: Vec<RawAlias> = Vec::new();
    let mut seen_law_terms: HashMap<String, usize> = HashMap::new();

    for rel_file in ordered_files {
        let fp = law_dir.join(&rel_file);
        let Ok(content) = std::fs::read_to_string(&fp) else {
            continue;
        };
        if !content.contains("とは、") && !content.contains("以下") && !content.contains("をいう")
        {
            continue;
        }
        let (defs, raw_aliases) =
            extract_definitions_and_raw_aliases_from_article(&content, law_path, &rel_file);
        all_raw_aliases.extend(raw_aliases);
        for d in defs {
            if d.scope == "article" {
                all_defs.push(d);
                continue;
            }
            if let Some(&prev_idx) = seen_law_terms.get(&d.term) {
                if def_kind_rank(&d.def_kind) < def_kind_rank(&all_defs[prev_idx].def_kind) {
                    all_defs[prev_idx] = d;
                }
            } else {
                seen_law_terms.insert(d.term.clone(), all_defs.len());
                all_defs.push(d);
            }
        }
    }

    let resolved_aliases = resolve_raw_aliases(&all_raw_aliases, catalog);
    {
        let mut cache = law_defs_cache().lock();
        cache.put(cache_key, (all_defs.clone(), all_raw_aliases));
    }

    (all_defs, resolved_aliases)
}

// ---------------------------------------------------------------------------
// Statutory Reference Extraction & Resolution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ChainState {
    law: Option<String>,
    law_title: Option<String>,
    file: Option<String>,
    para: Option<i32>,
    item: Option<String>,
    ref_kind: RefKind,
    resolved: bool,
    /// UTF-8 byte end position on the current line.
    end_byte: usize,
}

struct RefContext<'a> {
    current_law: &'a str,
    current_law_title: &'a str,
    current_file: &'a str,
    current_para: Option<i32>,
    valid_paras: &'a HashSet<i32>,
    cat_idx: &'a LawCatalogIndex,
    current_dir_idx: Option<Arc<LawDirIndex>>,
    alias_trie: Option<ReverseTrie>,
    last_cross_law_by_depth: HashMap<usize, String>,
    last_ref_law: Option<String>,
    last_ref_file: Option<String>,
    last_ref_para: Option<i32>,
}

impl<'a> RefContext<'a> {
    fn get_last_cross_law(&self, depth: usize) -> Option<&str> {
        for d in (0..=depth).rev() {
            if let Some(lp) = self.last_cross_law_by_depth.get(&d) {
                return Some(lp.as_str());
            }
        }
        None
    }

    fn set_last_cross_law(&mut self, depth: usize, law_path: String) {
        self.last_cross_law_by_depth.insert(depth, law_path);
        self.last_cross_law_by_depth.retain(|&d, _| d <= depth);
    }
}

pub(crate) fn build_alias_trie(
    law_aliases: &HashMap<String, String>,
    cat_idx: &LawCatalogIndex,
) -> (Option<ReverseTrie>, HashMap<String, String>) {
    if law_aliases.is_empty() {
        return (None, HashMap::new());
    }
    let mut trie = ReverseTrie::new();
    let mut resolved_map = HashMap::with_capacity(law_aliases.len());
    for (alias, target) in law_aliases {
        if alias.is_empty() || target.is_empty() {
            continue;
        }
        let lp = if cat_idx.contains_law(target) {
            target.clone()
        } else if let Some(hit) = cat_idx.lookup_law_num(target) {
            hit.to_string()
        } else if let Some(hit) = cat_idx.lookup_title(target) {
            hit.to_string()
        } else {
            target.clone()
        };
        trie.insert(alias, &lp);
        resolved_map.insert(alias.clone(), lp);
    }
    (Some(trie), resolved_map)
}

fn resolve_target_file_and_status(
    target_law: Option<&str>,
    article_key: Option<&str>,
    is_suppl: bool,
    ctx: &RefContext<'_>,
    target_para: Option<i32>,
) -> (Option<String>, bool) {
    let (Some(tl), Some(akey)) = (target_law, article_key) else {
        return (None, false);
    };

    let dir_idx = if tl == ctx.current_law {
        ctx.current_dir_idx.clone()
    } else {
        ctx.cat_idx.get_dir_index(tl)
    };

    if let Some(idx) = dir_idx {
        let cf = if tl == ctx.current_law {
            Some(ctx.current_file)
        } else {
            None
        };
        if let Some(hit) = idx.resolve_key(akey, is_suppl, cf) {
            let hit_s = hit.to_string();
            if tl == ctx.current_law && hit == ctx.current_file && !ctx.valid_paras.is_empty() {
                if let Some(tp) = target_para {
                    return (Some(hit_s), ctx.valid_paras.contains(&tp));
                }
            }
            return (Some(hit_s), true);
        }
        let fallback = article_key_to_default_filename(akey, is_suppl, idx.pad_width);
        return (Some(fallback), false);
    }

    let fallback = article_key_to_default_filename(akey, is_suppl, 3);
    if tl == ctx.current_law && fallback == ctx.current_file {
        if let Some(tp) = target_para {
            if !ctx.valid_paras.is_empty() {
                return (Some(fallback), ctx.valid_paras.contains(&tp));
            }
        }
        return (Some(fallback), true);
    }
    (Some(fallback), false)
}

fn resolve_relative_article(offset: isize, ctx: &RefContext<'_>) -> (Option<String>, bool) {
    if let Some(ref idx) = ctx.current_dir_idx {
        if let Some(hit) = idx.relative_file(ctx.current_file, offset) {
            return (Some(hit.to_string()), true);
        }
        return (None, false);
    }

    let Some((key, is_suppl)) = filename_to_article_key(ctx.current_file) else {
        return (None, false);
    };
    let parts: Vec<i64> = key
        .split('-')
        .filter_map(|p| p.parse::<i64>().ok())
        .collect();
    if parts.is_empty() {
        return (None, false);
    }
    if parts.len() > 1 && offset == -1 {
        let mut new_parts = parts[..parts.len() - 1].to_vec();
        let last = *parts.last().unwrap();
        if last > 2 {
            new_parts.push(last - 1);
        }
        let new_key = new_parts
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join("-");
        return (
            Some(article_key_to_default_filename(&new_key, is_suppl, 3)),
            false,
        );
    }
    let new_main = parts[0] + offset as i64;
    if new_main <= 0 {
        return (None, false);
    }
    (
        Some(article_key_to_default_filename(
            &new_main.to_string(),
            is_suppl,
            3,
        )),
        false,
    )
}

fn find_preceding_law(
    line: &str,
    art_byte_start: usize,
    depth: usize,
    ctx: &RefContext<'_>,
    min_byte_start: usize,
) -> Option<(usize, String, String)> {
    if art_byte_start <= min_byte_start {
        return None;
    }

    // 1. Check `同法` immediately preceding `第...条`
    let doho_len = "同法".len();
    if art_byte_start >= min_byte_start + doho_len
        && &line[art_byte_start - doho_len..art_byte_start] == "同法"
    {
        if let Some(last_cl) = ctx.get_last_cross_law(depth) {
            if ctx.cat_idx.contains_law(last_cl) {
                return Some((
                    art_byte_start - doho_len,
                    last_cl.to_string(),
                    ctx.cat_idx.get_title(last_cl).unwrap_or("").to_string(),
                ));
            }
        }
    }

    let mut best: Option<(usize, String, String)> = None;

    // 2. Check law_aliases via reverse trie
    if let Some(ref alias_trie) = ctx.alias_trie {
        if let Some((s_b, matched_alias, target_lp)) =
            alias_trie.longest_match_ending_at(line, art_byte_start)
        {
            if s_b >= min_byte_start && check_title_boundary(line, s_b, matched_alias, true) {
                let title = ctx
                    .cat_idx
                    .get_title(target_lp)
                    .filter(|t| !t.is_empty())
                    .unwrap_or(matched_alias);
                best = Some((s_b, target_lp.to_string(), title.to_string()));
            }
        }
    }

    // 3. Check full catalog law titles via reverse trie (pick longest overall)
    if let Some((s_b, matched_title, target_lp)) =
        ctx.cat_idx
            .reverse_trie
            .longest_match_ending_at(line, art_byte_start)
    {
        if s_b >= min_byte_start && check_title_boundary(line, s_b, matched_title, false) {
            let take = match &best {
                None => true,
                Some((best_s, _, _)) => (art_byte_start - s_b) > (art_byte_start - *best_s),
            };
            if take {
                let title = ctx
                    .cat_idx
                    .get_title(target_lp)
                    .filter(|t| !t.is_empty())
                    .unwrap_or(matched_title);
                best = Some((s_b, target_lp.to_string(), title.to_string()));
            }
        }
    }

    best
}

/// Internal ref span carrying UTF-8 byte offsets before final `CharMap` conversion.
struct ByteRefSpan {
    start_b: usize,
    end_b: usize,
    span: RefSpan,
}

fn extract_refs_on_line(
    line: &str,
    skip_prefix_byte_end: usize,
    parens_bytes: &[(usize, usize, usize)],
    cmap: &CharMap,
    ctx: &mut RefContext<'_>,
) -> Vec<(usize, usize, RefSpan)> {
    let mut spans: Vec<(usize, usize, RefSpan)> = Vec::new();
    let mut locked_intervals: Vec<(usize, usize)> = Vec::new();
    let depths = paren_depth_at_bytes(line);

    let is_locked = |locked: &[(usize, usize)], s: usize, e: usize| -> bool {
        locked.iter().any(|&(ls, le)| s < le && e > ls)
    };

    // Pass 1: Cross-law references with parenthetical law number OR pure alias parenthetical
    let mut pre_spans: Vec<ByteRefSpan> = Vec::new();

    for &(pr_start, pr_end, _depth) in parens_bytes {
        if pr_start < skip_prefix_byte_end {
            continue;
        }
        if is_locked(&locked_intervals, pr_start, pr_end) {
            continue;
        }
        let inner = &line[pr_start + '（'.len_utf8()..pr_end - '）'.len_utf8()];
        if inner.contains('（') || inner.contains('）') {
            continue;
        }

        let ln_m = law_num_re().find(inner);
        let is_pure_alias =
            ln_m.is_none() && pure_law_alias_paren_re().is_match(inner.trim());
        if ln_m.is_none() && !is_pure_alias {
            continue;
        }

        let mut target_lp: Option<String> = None;
        let mut title_start: Option<usize> = None;

        if let Some(ln) = ln_m {
            target_lp = ctx.cat_idx.lookup_law_num(ln.as_str()).map(|s| s.to_string());
            if let Some(ref lp) = target_lp {
                if let Some(known_title) = ctx.cat_idx.get_title(lp) {
                    if !known_title.is_empty() && line[..pr_start].ends_with(known_title) {
                        let cand_s = pr_start - known_title.len();
                        if cand_s >= skip_prefix_byte_end {
                            title_start = Some(cand_s);
                        }
                    }
                }
            }
            if title_start.is_none() {
                if let Some((tm_s, tm_str, tm_lp)) =
                    ctx.cat_idx.reverse_trie.longest_match_ending_at(line, pr_start)
                {
                    if tm_s >= skip_prefix_byte_end && check_title_boundary(line, tm_s, tm_str, false)
                    {
                        title_start = Some(tm_s);
                        if target_lp.is_none() {
                            target_lp = Some(tm_lp.to_string());
                        }
                    }
                }
            }
            if title_start.is_none() {
                if let Some(fm) = fallback_law_title_re().captures(&line[skip_prefix_byte_end..pr_start])
                {
                    if let Some(m1) = fm.get(1) {
                        title_start = Some(skip_prefix_byte_end + m1.start());
                    }
                }
            }
        } else if is_pure_alias {
            if let Some((tm_s, tm_str, tm_lp)) =
                ctx.cat_idx.reverse_trie.longest_match_ending_at(line, pr_start)
            {
                if tm_s >= skip_prefix_byte_end && check_title_boundary(line, tm_s, tm_str, false) {
                    title_start = Some(tm_s);
                    target_lp = Some(tm_lp.to_string());
                }
            }
        }

        let Some(t_start) = title_start else {
            continue;
        };
        if is_locked(&locked_intervals, t_start, pr_end) {
            continue;
        }

        let post_m = post_paren_art_re().captures(&line[pr_end..]);
        let span_end = match &post_m {
            Some(pm) => pr_end + pm.get(0).unwrap().end(),
            None => pr_end,
        };
        if is_locked(&locked_intervals, t_start, span_end) {
            continue;
        }

        let art_str = post_m
            .as_ref()
            .and_then(|pm| pm.name("art").map(|m| m.as_str()));
        let para_str = post_m
            .as_ref()
            .and_then(|pm| pm.name("pp_para").map(|m| m.as_str()));
        let item_str = post_m.as_ref().and_then(|pm| {
            pm.name("pp_item")
                .or_else(|| pm.name("pp_item_only"))
                .map(|m| m.as_str())
        });
        let target_para = para_str.and_then(kanji_to_int).map(|v| v as i32);
        let target_item = item_str.map(|s| s.to_string());
        let target_title = match &target_lp {
            Some(lp) => ctx.cat_idx.get_title(lp).map(|s| s.to_string()),
            None => Some(line[t_start..pr_start].to_string()),
        };

        let mut target_file: Option<String> = None;
        let mut resolved = false;
        if let Some(ref lp) = target_lp {
            if let Some(art_s) = art_str {
                if let Some((akey, is_suppl)) = parse_article_num_to_key(art_s) {
                    let (tf, ok) =
                        resolve_target_file_and_status(Some(lp), Some(&akey), is_suppl, ctx, target_para);
                    target_file = tf;
                    resolved = ok;
                }
            } else if let Some(t_dir) = ctx.cat_idx.get_dir_index(lp) {
                if let Some(ref first) = t_dir.first_article_file {
                    target_file = Some(first.clone());
                    resolved = true;
                } else {
                    target_file = Some("art-001.md".to_string());
                    resolved = false;
                }
            } else {
                target_file = Some("art-001.md".to_string());
                resolved = false;
            }
        }

        let ref_kind = if target_lp.as_deref() == Some(ctx.current_law) {
            RefKind::SameLaw
        } else {
            RefKind::CrossLaw
        };

        let rs = RefSpan {
            span_type: RefSpanType::Reference,
            start: cmap.byte_to_char(t_start),
            end: cmap.byte_to_char(span_end),
            text: line[t_start..span_end].to_string(),
            target_law: target_lp,
            target_law_title: target_title,
            target_file,
            target_para,
            target_item,
            resolved,
            ref_kind,
        };
        pre_spans.push(ByteRefSpan {
            start_b: t_start,
            end_b: span_end,
            span: rs,
        });
        locked_intervals.push((t_start, span_end));
    }

    // Lock bare law numbers so `第八十七号` is NEVER misparsed as an item ref
    if skip_prefix_byte_end < line.len() {
        for ln_m in law_num_re().find_iter(&line[skip_prefix_byte_end..]) {
            let s = skip_prefix_byte_end + ln_m.start();
            let e = skip_prefix_byte_end + ln_m.end();
            if !is_locked(&locked_intervals, s, e) {
                locked_intervals.push((s, e));
            }
        }
    }

    // Pass 2: Merge Pass 1 spans and remaining statutory reference tokens left-to-right
    enum Event<'t> {
        Pre(ByteRefSpan),
        Tok(usize, usize, regex::Captures<'t>),
    }

    let mut events: Vec<(usize, usize, Event<'_>)> = Vec::new();
    for ps in pre_spans {
        events.push((ps.start_b, ps.end_b, Event::Pre(ps)));
    }
    if skip_prefix_byte_end < line.len() {
        for caps in ref_token_re().captures_iter(&line[skip_prefix_byte_end..]) {
            let full = caps.get(0).unwrap();
            let s = skip_prefix_byte_end + full.start();
            let e = skip_prefix_byte_end + full.end();
            if is_locked(&locked_intervals, s, e) {
                continue;
            }
            events.push((s, e, Event::Tok(s, e, caps)));
        }
    }
    events.sort_by_key(|(s, e, _)| (*s, Reverse(*e)));

    let mut chain_by_depth: HashMap<usize, ChainState> = HashMap::new();
    let mut last_occupied_end = skip_prefix_byte_end;

    let set_chain =
        |chains: &mut HashMap<usize, ChainState>, depth: usize, rs: &RefSpan, end_b: usize| {
            chains.insert(
                depth,
                ChainState {
                    law: rs.target_law.clone(),
                    law_title: rs.target_law_title.clone(),
                    file: rs.target_file.clone(),
                    para: rs.target_para,
                    item: rs.target_item.clone(),
                    ref_kind: rs.ref_kind,
                    resolved: rs.resolved,
                    end_byte: end_b,
                },
            );
            chains.retain(|&d, _| d <= depth);
        };

    let active_chain = |chains: &HashMap<usize, ChainState>,
                        depth: usize,
                        pos_b: usize|
     -> Option<ChainState> {
        let st = chains.get(&depth)?;
        if pos_b >= st.end_byte {
            let between = &line[st.end_byte..pos_b];
            if let Some(stripped_b) = strip_balanced_parens(between) {
                if conjunction_re().is_match(&stripped_b) {
                    return Some(st.clone());
                }
            }
        }
        None
    };

    let enclosing_qualifier_chain =
        |chains: &HashMap<usize, ChainState>, depth: usize, pos_b: usize| -> Option<ChainState> {
            if depth == 0 {
                return None;
            }
            let outer = chains.get(&(depth - 1))?;
            if outer.end_byte < line.len()
                && line[outer.end_byte..].starts_with('（')
                && pos_b == outer.end_byte + '（'.len_utf8()
            {
                return Some(outer.clone());
            }
            None
        };

    for (ev_start, _ev_end, ev) in events {
        if ev_start < last_occupied_end {
            continue;
        }
        let depth = depths[ev_start];

        match ev {
            Event::Pre(pre) => {
                if let Some(ref lp) = pre.span.target_law {
                    if lp != ctx.current_law {
                        ctx.set_last_cross_law(depth, lp.clone());
                    }
                    ctx.last_ref_law = Some(lp.clone());
                    ctx.last_ref_file = pre.span.target_file.clone();
                    ctx.last_ref_para = pre.span.target_para;
                    set_chain(&mut chain_by_depth, depth, &pre.span, pre.end_b);
                }
                last_occupied_end = pre.end_b;
                spans.push((pre.start_b, pre.end_b, pre.span));
            }
            Event::Tok(m_start, m_end, m) => {
                let chain = active_chain(&chain_by_depth, depth, m_start);
                let mut rs_out: Option<(usize, usize, RefSpan)> = None;

                // ---- Case A: Absolute article ----
                if let Some(abs_m) = m.name("abs_art") {
                    if let Some((art_key, is_suppl)) = parse_article_num_to_key(abs_m.as_str()) {
                        let para_str = m.name("aa_para").map(|x| x.as_str());
                        let item_str = m
                            .name("aa_item")
                            .or_else(|| m.name("aa_item_only"))
                            .map(|x| x.as_str());
                        let target_para = para_str.and_then(kanji_to_int).map(|v| v as i32);
                        let target_item = item_str.map(|s| s.to_string());

                        let law_prefix =
                            find_preceding_law(line, m_start, depth, ctx, last_occupied_end);
                        let (span_start, target_law, target_title, ref_kind) =
                            if let Some((s_b, tl, tt)) = law_prefix {
                                let rk = if tl == ctx.current_law {
                                    RefKind::SameLaw
                                } else {
                                    RefKind::CrossLaw
                                };
                                (s_b, tl, tt, rk)
                            } else if let Some(ref ch) = chain {
                                if let Some(ref ch_law) = ch.law {
                                    if ch_law != ctx.current_law {
                                        let tt = ch
                                            .law_title
                                            .clone()
                                            .or_else(|| {
                                                ctx.cat_idx.get_title(ch_law).map(|s| s.to_string())
                                            })
                                            .unwrap_or_default();
                                        (m_start, ch_law.clone(), tt, RefKind::CrossLaw)
                                    } else {
                                        (
                                            m_start,
                                            ctx.current_law.to_string(),
                                            ctx.current_law_title.to_string(),
                                            RefKind::SameLaw,
                                        )
                                    }
                                } else {
                                    (
                                        m_start,
                                        ctx.current_law.to_string(),
                                        ctx.current_law_title.to_string(),
                                        RefKind::SameLaw,
                                    )
                                }
                            } else {
                                (
                                    m_start,
                                    ctx.current_law.to_string(),
                                    ctx.current_law_title.to_string(),
                                    RefKind::SameLaw,
                                )
                            };

                        let (target_file, resolved) = resolve_target_file_and_status(
                            Some(&target_law),
                            Some(&art_key),
                            is_suppl,
                            ctx,
                            target_para,
                        );

                        if target_law != ctx.current_law {
                            ctx.set_last_cross_law(depth, target_law.clone());
                        }
                        ctx.last_ref_law = Some(target_law.clone());
                        ctx.last_ref_file = target_file.clone();
                        ctx.last_ref_para = target_para;

                        rs_out = Some((
                            span_start,
                            m_end,
                            RefSpan {
                                span_type: RefSpanType::Reference,
                                start: cmap.byte_to_char(span_start),
                                end: cmap.byte_to_char(m_end),
                                text: line[span_start..m_end].to_string(),
                                target_law: Some(target_law),
                                target_law_title: Some(target_title),
                                target_file,
                                target_para,
                                target_item,
                                resolved,
                                ref_kind,
                            },
                        ));
                    }
                }
                // ---- Case B: Relative article ----
                else if let Some(rel_m) = m.name("rel_art") {
                    let rel_art = rel_m.as_str();
                    let para_str = m.name("ra_para").map(|x| x.as_str());
                    let item_str = m
                        .name("ra_item")
                        .or_else(|| m.name("ra_item_only"))
                        .map(|x| x.as_str());
                    let target_para = para_str.and_then(kanji_to_int).map(|v| v as i32);
                    let target_item = item_str.map(|s| s.to_string());

                    let mut target_law = ctx.current_law.to_string();
                    let mut target_title = ctx.current_law_title.to_string();
                    let mut target_file: Option<String> = None;
                    let mut resolved = false;

                    if rel_art == "前条" || rel_art == "前各条" {
                        let (tf, ok) = resolve_relative_article(-1, ctx);
                        target_file = tf;
                        resolved = ok;
                    } else if rel_art == "次条" {
                        let (tf, ok) = resolve_relative_article(1, ctx);
                        target_file = tf;
                        resolved = ok;
                    } else if rel_art == "同条" {
                        if let (Some(ref lf), Some(ref ll)) =
                            (&ctx.last_ref_file, &ctx.last_ref_law)
                        {
                            target_law = ll.clone();
                            target_title = ctx
                                .cat_idx
                                .get_title(ll)
                                .filter(|t| !t.is_empty())
                                .unwrap_or(ctx.current_law_title)
                                .to_string();
                            target_file = Some(lf.clone());
                            let t_idx = if ll == ctx.current_law {
                                ctx.current_dir_idx.clone()
                            } else {
                                ctx.cat_idx.get_dir_index(ll)
                            };
                            resolved = match t_idx {
                                Some(idx) => idx.all_files.contains(lf),
                                None => ll == ctx.current_law && lf == ctx.current_file,
                            };
                        }
                    } else if let Some(mid) =
                        rel_art.strip_prefix('前').and_then(|s| s.strip_suffix('条'))
                    {
                        let n = kanji_to_int(mid).unwrap_or(1) as isize;
                        let (mut tf, mut ok) = resolve_relative_article(-n, ctx);
                        if !ok && n > 1 {
                            let (tf2, ok2) = resolve_relative_article(-1, ctx);
                            tf = tf2;
                            ok = ok2;
                        }
                        target_file = tf;
                        resolved = ok;
                    } else if rel_art.starts_with('次') && rel_art.ends_with('条') {
                        let (tf, ok) = resolve_relative_article(1, ctx);
                        target_file = tf;
                        resolved = ok;
                    }

                    if target_file.is_some() {
                        ctx.last_ref_law = Some(target_law.clone());
                        ctx.last_ref_file = target_file.clone();
                        ctx.last_ref_para = target_para;
                    }

                    rs_out = Some((
                        m_start,
                        m_end,
                        RefSpan {
                            span_type: RefSpanType::Reference,
                            start: cmap.byte_to_char(m_start),
                            end: cmap.byte_to_char(m_end),
                            text: line[m_start..m_end].to_string(),
                            target_law: Some(target_law),
                            target_law_title: Some(target_title),
                            target_file,
                            target_para,
                            target_item,
                            resolved,
                            ref_kind: RefKind::Relative,
                        },
                    ));
                }
                // ---- Case C: Relative paragraph / items ----
                else if let Some(rp_m) = m.name("rel_para") {
                    let rel_para = rp_m.as_str();
                    let target_item = m.name("rel_p_item").map(|x| x.as_str().to_string());
                    let mut target_law = ctx.current_law.to_string();
                    let mut target_title = ctx.current_law_title.to_string();
                    let mut target_file = ctx.current_file.to_string();
                    let mut target_para: Option<i32> = None;
                    let mut resolved = false;

                    let cur_p = ctx.current_para;
                    if rel_para == "前項" {
                        if let Some(cp) = cur_p {
                            if cp > 1 {
                                let cand = cp - 1;
                                target_para = Some(cand);
                                resolved =
                                    ctx.valid_paras.is_empty() || ctx.valid_paras.contains(&cand);
                            }
                        }
                    } else if rel_para == "次項" {
                        if let Some(cp) = cur_p {
                            let cand = cp + 1;
                            if ctx.valid_paras.is_empty() || ctx.valid_paras.contains(&cand) {
                                target_para = Some(cand);
                                resolved = true;
                            }
                        }
                    } else if rel_para == "同項" {
                        if let (Some(lp_val), Some(ref lf)) =
                            (ctx.last_ref_para, &ctx.last_ref_file)
                        {
                            target_law = ctx
                                .last_ref_law
                                .clone()
                                .unwrap_or_else(|| ctx.current_law.to_string());
                            target_title = ctx
                                .cat_idx
                                .get_title(&target_law)
                                .filter(|t| !t.is_empty())
                                .unwrap_or(ctx.current_law_title)
                                .to_string();
                            target_file = lf.clone();
                            target_para = Some(lp_val);
                            if target_law == ctx.current_law && target_file == ctx.current_file {
                                resolved = ctx.valid_paras.is_empty()
                                    || ctx.valid_paras.contains(&lp_val);
                            } else {
                                let t_idx = if target_law == ctx.current_law {
                                    ctx.current_dir_idx.clone()
                                } else {
                                    ctx.cat_idx.get_dir_index(&target_law)
                                };
                                resolved = t_idx
                                    .map(|idx| idx.all_files.contains(&target_file))
                                    .unwrap_or(false);
                            }
                        }
                    } else if rel_para == "前各項" {
                        if let Some(cp) = cur_p {
                            if cp > 1 {
                                target_para = Some(1);
                                resolved =
                                    ctx.valid_paras.is_empty() || ctx.valid_paras.contains(&1);
                            }
                        }
                    } else if rel_para == "前各号" {
                        if let Some(cp) = cur_p {
                            target_para = Some(cp);
                            resolved = true;
                        }
                    } else if let Some(mid) =
                        rel_para.strip_prefix('前').and_then(|s| s.strip_suffix('項'))
                    {
                        let n = kanji_to_int(mid).unwrap_or(1) as i32;
                        if let Some(cp) = cur_p {
                            if cp > 1 {
                                let cand = (cp - n).max(1);
                                target_para = Some(cand);
                                resolved =
                                    ctx.valid_paras.is_empty() || ctx.valid_paras.contains(&cand);
                            }
                        }
                    }

                    if target_para.is_some() {
                        ctx.last_ref_law = Some(target_law.clone());
                        ctx.last_ref_file = Some(target_file.clone());
                        ctx.last_ref_para = target_para;
                    }

                    rs_out = Some((
                        m_start,
                        m_end,
                        RefSpan {
                            span_type: RefSpanType::Reference,
                            start: cmap.byte_to_char(m_start),
                            end: cmap.byte_to_char(m_end),
                            text: line[m_start..m_end].to_string(),
                            target_law: Some(target_law),
                            target_law_title: Some(target_title),
                            target_file: Some(target_file),
                            target_para,
                            target_item,
                            resolved,
                            ref_kind: RefKind::Relative,
                        },
                    ));
                }
                // ---- Case D: Paragraph number (`第一項`, `第二項`, `第一項から第三項まで`) ----
                else if let Some(lp_m) = m.name("local_para") {
                    if let Some(pnum_i64) = kanji_to_int(lp_m.as_str()) {
                        if pnum_i64 > 0 {
                            let pnum = pnum_i64 as i32;
                            let target_item =
                                m.name("local_p_item").map(|x| x.as_str().to_string());

                            let inherited = if chain
                                .as_ref()
                                .map(|c| c.file.is_some() && c.law.is_some())
                                .unwrap_or(false)
                            {
                                chain.clone()
                            } else {
                                enclosing_qualifier_chain(&chain_by_depth, depth, m_start)
                            };

                            let (target_law, target_title, target_file, ref_kind, resolved) =
                                if let Some(inh) = inherited.filter(|c| c.file.is_some() && c.law.is_some()) {
                                    let tl = inh.law.unwrap();
                                    let tf = inh.file.unwrap();
                                    let tt = inh
                                        .law_title
                                        .or_else(|| ctx.cat_idx.get_title(&tl).map(|s| s.to_string()))
                                        .unwrap_or_default();
                                    let rk = inh.ref_kind;
                                    let ok = if tl == ctx.current_law && tf == ctx.current_file {
                                        ctx.valid_paras.is_empty() || ctx.valid_paras.contains(&pnum)
                                    } else {
                                        let t_idx = if tl == ctx.current_law {
                                            ctx.current_dir_idx.clone()
                                        } else {
                                            ctx.cat_idx.get_dir_index(&tl)
                                        };
                                        t_idx.map(|idx| idx.all_files.contains(&tf)).unwrap_or(false)
                                    };
                                    (tl, tt, tf, rk, ok)
                                } else {
                                    let ok = ctx.valid_paras.is_empty()
                                        || ctx.valid_paras.contains(&pnum);
                                    (
                                        ctx.current_law.to_string(),
                                        ctx.current_law_title.to_string(),
                                        ctx.current_file.to_string(),
                                        RefKind::Relative,
                                        ok,
                                    )
                                };

                            ctx.last_ref_law = Some(target_law.clone());
                            ctx.last_ref_file = Some(target_file.clone());
                            ctx.last_ref_para = Some(pnum);

                            rs_out = Some((
                                m_start,
                                m_end,
                                RefSpan {
                                    span_type: RefSpanType::Reference,
                                    start: cmap.byte_to_char(m_start),
                                    end: cmap.byte_to_char(m_end),
                                    text: line[m_start..m_end].to_string(),
                                    target_law: Some(target_law),
                                    target_law_title: Some(target_title),
                                    target_file: Some(target_file),
                                    target_para: Some(pnum),
                                    target_item,
                                    resolved,
                                    ref_kind,
                                },
                            ));
                        }
                    }
                }
                // ---- Case E: Chained item ----
                else if m.name("chain_item").is_some() {
                    let item_src = if chain.as_ref().map(|c| c.item.is_some()).unwrap_or(false) {
                        chain.clone()
                    } else {
                        enclosing_qualifier_chain(&chain_by_depth, depth, m_start)
                            .filter(|c| c.file.is_some() && c.law.is_some())
                    };
                    if let Some(src) = item_src {
                        let item_num = m
                            .name("chain_item_num")
                            .map(|x| x.as_str().to_string());
                        rs_out = Some((
                            m_start,
                            m_end,
                            RefSpan {
                                span_type: RefSpanType::Reference,
                                start: cmap.byte_to_char(m_start),
                                end: cmap.byte_to_char(m_end),
                                text: line[m_start..m_end].to_string(),
                                target_law: src.law,
                                target_law_title: src.law_title,
                                target_file: src.file,
                                target_para: src.para,
                                target_item: item_num,
                                resolved: src.resolved,
                                ref_kind: src.ref_kind,
                            },
                        ));
                    }
                }

                if let Some((sb, eb, rs)) = rs_out {
                    set_chain(&mut chain_by_depth, depth, &rs, eb);
                    last_occupied_end = eb;
                    spans.push((sb, eb, rs));
                }
            }
        }
    }

    spans.sort_by_key(|(sb, _, _)| *sb);
    spans
}

// ---------------------------------------------------------------------------
// Definition Span Matching (Aho-Corasick Leftmost-Longest, Zero Overlap)
// ---------------------------------------------------------------------------

fn find_declaration_exclusions(
    line: &str,
    parens_bytes: &[(usize, usize, usize)],
) -> Vec<(usize, usize, Option<String>)> {
    let mut excl: Vec<(usize, usize, Option<String>)> = Vec::new();
    let lq = '「'.len_utf8();
    let rq = '」'.len_utf8();

    // `「〇〇」とは、` / `〇〇とは、` inside `この法律...`
    for intro_m in statutory_intro_re().find_iter(line) {
        let offset = intro_m.end();
        for tm in term_toha_re().captures_iter(&line[offset..]) {
            if let Some(qm) = tm.name("qterm") {
                excl.push((
                    offset + qm.start().saturating_sub(lq),
                    offset + qm.end() + rq,
                    None,
                ));
            } else if let Some(bm) = tm.name("bterm") {
                excl.push((offset + bm.start(), offset + bm.end(), None));
            }
        }
    }

    // `以下「〇〇」という` (+ antecedent self-match for same term)
    for &(pr_start, pr_end, _) in parens_bytes {
        let inner_start = pr_start + '（'.len_utf8();
        let inner = &line[inner_start..pr_end - '）'.len_utf8()];
        for im in paren_ika_re().captures_iter(inner) {
            let Some(tm) = im.name("term") else {
                continue;
            };
            let term = tm.as_str().trim();
            let abs_s = inner_start + tm.start().saturating_sub(lq);
            let abs_e = inner_start + tm.end() + rq;
            excl.push((abs_s, abs_e, None));

            let (ant_s, ant_e, antecedent) = extract_antecedent_phrase(line, pr_start);
            if !antecedent.is_empty() && antecedent.contains(term) {
                excl.push((ant_s, ant_e, Some(term.to_string())));
            }
        }
    }

    // Inline glosses: `「〇〇」（...をいう。）` and `基準日（...をいう。...）`
    for &(pr_start, pr_end, _) in parens_bytes {
        let inner = &line[pr_start + '（'.len_utf8()..pr_end - '）'.len_utf8()];
        if let Some(top_inner) = strip_balanced_parens(inner) {
            if inline_gloss_end_re().is_match(top_inner.trim()) {
                let before = &line[..pr_start];
                if let Some(qm) = quoted_before_paren_re().find(before) {
                    excl.push((qm.start(), qm.end(), None));
                } else if let Some(um) = unquoted_term_before_paren_re().captures(before) {
                    if let Some(t) = um.name("term") {
                        excl.push((t.start(), t.end(), None));
                    }
                }
            }
        }
    }

    // Item-list definition heading: `- 一　会社　...をいう。`
    if let Some(em) = item_def_entry_space_re().captures(line) {
        let body_text = em.name("body_text").map(|m| m.as_str()).unwrap_or("");
        if body_text.contains("をいう")
            || body_text.contains("とする")
            || body_text.contains("に該当する")
        {
            if let Some(qm) = em.name("qterm") {
                excl.push((qm.start().saturating_sub(lq), qm.end() + rq, None));
            } else if let Some(bm) = em.name("bterm") {
                excl.push((bm.start(), bm.end(), None));
            }
        }
    }

    excl
}

fn match_definitions_on_line(
    line: &str,
    skip_prefix_byte_end: usize,
    parens_bytes: &[(usize, usize, usize)],
    ref_spans_bytes: &[(usize, usize, RefSpan)],
    ac: &AhoCorasick,
    def_by_term: &HashMap<String, &DefinitionInfo>,
    cmap: &CharMap,
) -> Vec<DefSpan> {
    if line.is_empty() || skip_prefix_byte_end >= line.len() {
        return Vec::new();
    }

    let mut blocked: Vec<(usize, usize, Option<String>)> = ref_spans_bytes
        .iter()
        .map(|&(s, e, _)| (s, e, None))
        .collect();
    blocked.extend(find_declaration_exclusions(line, parens_bytes));

    let overlaps_blocked =
        |blocked: &[(usize, usize, Option<String>)], s: usize, e: usize, term: &str| -> bool {
            blocked.iter().any(|(bs, be, tfilter)| {
                if s < *be && e > *bs {
                    tfilter.as_deref().map(|tf| tf == term).unwrap_or(true)
                } else {
                    false
                }
            })
        };

    let mut out: Vec<DefSpan> = Vec::new();
    let slice = &line[skip_prefix_byte_end..];
    for m in ac.find_iter(slice) {
        let s = skip_prefix_byte_end + m.start();
        let e = skip_prefix_byte_end + m.end();
        let term = &line[s..e];
        if overlaps_blocked(&blocked, s, e, term) {
            continue;
        }
        let Some(info) = def_by_term.get(term) else {
            continue;
        };
        out.push(DefSpan {
            span_type: DefSpanType::Definition,
            start: cmap.byte_to_char(s),
            end: cmap.byte_to_char(e),
            text: term.to_string(),
            term: term.to_string(),
            def_kind: info.def_kind.clone(),
            def_law: info.def_law.clone(),
            def_file: info.def_file.clone(),
            def_article_num: info.def_article_num.clone(),
            def_para: info.def_para,
            def_text: info.def_text.clone(),
        });
        blocked.push((s, e, None));
    }
    out
}

fn merge_spans_non_overlapping(
    mut ref_spans: Vec<RefSpan>,
    mut def_spans: Vec<DefSpan>,
) -> Vec<ArticleSpan> {
    ref_spans.sort_by_key(|s| (s.start, Reverse(s.end.saturating_sub(s.start))));
    let mut accepted: Vec<ArticleSpan> = Vec::with_capacity(ref_spans.len() + def_spans.len());
    let mut prev_end = 0usize;
    for r in ref_spans {
        if r.end <= r.start {
            continue;
        }
        if !accepted.is_empty() && r.start < prev_end {
            continue;
        }
        prev_end = r.end;
        accepted.push(ArticleSpan::Reference(r));
    }

    def_spans.sort_by_key(|s| (s.start, Reverse(s.end.saturating_sub(s.start))));
    for d in def_spans {
        if d.end <= d.start {
            continue;
        }
        if accepted
            .iter()
            .any(|ex| d.start < ex.end() && d.end > ex.start())
        {
            continue;
        }
        accepted.push(ArticleSpan::Definition(d));
    }

    accepted.sort_by_key(|s| s.start());
    accepted
}

// ---------------------------------------------------------------------------
// Main Public API: parse_article
// ---------------------------------------------------------------------------

/// Parse a Japanese law article Markdown string into structured paragraphs, spans, and parens.
pub fn parse_article(
    raw_markdown: &str,
    law_path: &str,
    file_name: &str,
    catalog: &LawCatalogIndex,
    law_definitions: &[DefinitionInfo],
    law_aliases: &HashMap<String, String>,
) -> ParsedArticleResult {
    parse_article_with_options(
        raw_markdown,
        law_path,
        file_name,
        catalog,
        law_definitions,
        law_aliases,
        true,
    )
}

/// Parse an article with optional definition matching toggle (`include_definitions = false`
/// skips Aho-Corasick definition scanning for fast incoming-ref sweeps).
pub fn parse_article_with_options(
    raw_markdown: &str,
    law_path: &str,
    file_name: &str,
    catalog: &LawCatalogIndex,
    law_definitions: &[DefinitionInfo],
    law_aliases: &HashMap<String, String>,
    include_definitions: bool,
) -> ParsedArticleResult {
    let (article_num, caption, structs, valid_paras) =
        parse_markdown_structure(raw_markdown, file_name);
    let current_law_title = catalog.get_title(law_path).unwrap_or("");
    let current_dir_idx = catalog.get_dir_index(law_path);

    let (local_defs_raw, local_raw_aliases) =
        extract_definitions_and_raw_aliases_from_article(raw_markdown, law_path, file_name);

    let mut merged_aliases = law_aliases.clone();
    if !local_raw_aliases.is_empty() {
        for (alias, lp) in resolve_raw_aliases(&local_raw_aliases, Some(catalog)) {
            merged_aliases.entry(alias).or_insert(lp);
        }
    }

    let (alias_trie, _alias_map) = build_alias_trie(&merged_aliases, catalog);

    let stopwords = definition_stopwords();
    let mut def_by_term: HashMap<String, &DefinitionInfo> = HashMap::new();
    let mut def_ac: Option<AhoCorasick> = None;

    if include_definitions {
        let mut candidates: Vec<&DefinitionInfo> = Vec::new();
        for d in law_definitions {
            if d.scope == "article" && d.def_file != file_name {
                continue;
            }
            candidates.push(d);
        }
        for d in &local_defs_raw {
            candidates.push(d);
        }
        for d in candidates {
            let term = d.term.trim();
            if term.chars().count() < 2 || stopwords.contains(term) {
                continue;
            }
            match def_by_term.get(term) {
                None => {
                    def_by_term.insert(term.to_string(), d);
                }
                Some(prev) => {
                    if def_kind_rank(&d.def_kind) < def_kind_rank(&prev.def_kind) {
                        def_by_term.insert(term.to_string(), d);
                    }
                }
            }
        }

        if !def_by_term.is_empty() {
            let mut sorted_terms: Vec<&str> = def_by_term.keys().map(|s| s.as_str()).collect();
            sorted_terms.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
            if let Ok(ac) = AhoCorasickBuilder::new()
                .match_kind(MatchKind::LeftmostLongest)
                .build(&sorted_terms)
            {
                def_ac = Some(ac);
            }
        }
    }

    let mut ctx = RefContext {
        current_law: law_path,
        current_law_title,
        current_file: file_name,
        current_para: None,
        valid_paras: &valid_paras,
        cat_idx: catalog,
        current_dir_idx,
        alias_trie,
        last_cross_law_by_depth: HashMap::new(),
        last_ref_law: None,
        last_ref_file: None,
        last_ref_para: None,
    };

    let mut parsed_paragraphs: Vec<ParsedParagraph> = Vec::with_capacity(structs.len());
    let mut outgoing_refs: Vec<ReferenceSummary> = Vec::new();
    let mut used_def_keys: HashSet<(String, String, Option<i32>)> = HashSet::new();
    let mut used_defs: Vec<DefinitionInfo> = Vec::new();

    for st in structs {
        ctx.current_para = st.effective_para_num;
        let cmap = CharMap::new(&st.text);
        let parens: Vec<ParenRange> = st
            .parens_bytes
            .iter()
            .map(|&(sb, eb, depth)| ParenRange {
                start: cmap.byte_to_char(sb),
                end: cmap.byte_to_char(eb),
                depth,
            })
            .collect();

        if st.kind == ParagraphKind::Blank
            || (st.kind == ParagraphKind::Heading && !st.parse_refs_in_heading)
        {
            parsed_paragraphs.push(ParsedParagraph {
                line_no: st.line_no,
                para_num: st.para_num,
                text: st.text,
                kind: st.kind,
                indent_level: st.indent_level,
                spans: Vec::new(),
                parens,
            });
            continue;
        }

        let ref_spans_bytes = extract_refs_on_line(
            &st.text,
            st.skip_prefix_byte_end,
            &st.parens_bytes,
            &cmap,
            &mut ctx,
        );

        let def_spans = if include_definitions && st.kind != ParagraphKind::Heading {
            if let Some(ref ac) = def_ac {
                match_definitions_on_line(
                    &st.text,
                    st.skip_prefix_byte_end,
                    &st.parens_bytes,
                    &ref_spans_bytes,
                    ac,
                    &def_by_term,
                    &cmap,
                )
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

        let ref_spans: Vec<RefSpan> = ref_spans_bytes.into_iter().map(|(_, _, r)| r).collect();
        let merged_spans = merge_spans_non_overlapping(ref_spans, def_spans);

        for sp in &merged_spans {
            match sp {
                ArticleSpan::Reference(r) => {
                    outgoing_refs.push(ReferenceSummary {
                        text: r.text.clone(),
                        target_law: r.target_law.clone(),
                        target_law_title: r.target_law_title.clone(),
                        target_file: r.target_file.clone(),
                        target_para: r.target_para,
                        target_item: r.target_item.clone(),
                        resolved: r.resolved,
                        ref_kind: r.ref_kind,
                        line_no: st.line_no,
                    });
                }
                ArticleSpan::Definition(d) => {
                    let dk = (d.term.clone(), d.def_file.clone(), d.def_para);
                    if used_def_keys.insert(dk) {
                        let scope = def_by_term
                            .get(&d.term)
                            .map(|src| src.scope.clone())
                            .unwrap_or_else(|| "law".to_string());
                        used_defs.push(DefinitionInfo {
                            term: d.term.clone(),
                            def_kind: d.def_kind.clone(),
                            def_law: d.def_law.clone(),
                            def_file: d.def_file.clone(),
                            def_article_num: d.def_article_num.clone(),
                            def_para: d.def_para,
                            def_text: d.def_text.clone(),
                            scope,
                        });
                    }
                }
            }
        }

        parsed_paragraphs.push(ParsedParagraph {
            line_no: st.line_no,
            para_num: st.para_num,
            text: st.text,
            kind: st.kind,
            indent_level: st.indent_level,
            spans: merged_spans,
            parens,
        });
    }

    // Combine definitions declared in this article + definitions referenced in this article
    let mut definitions_in_article: Vec<DefinitionInfo> = Vec::new();
    let mut seen_art_defs: HashSet<(String, String, Option<i32>)> = HashSet::new();
    for d in local_defs_raw {
        let dk = (d.term.clone(), d.def_file.clone(), d.def_para);
        if seen_art_defs.insert(dk) {
            definitions_in_article.push(d);
        }
    }
    for ud in used_defs {
        let dk = (ud.term.clone(), ud.def_file.clone(), ud.def_para);
        if seen_art_defs.insert(dk) {
            definitions_in_article.push(ud);
        }
    }

    ParsedArticleResult {
        article_num,
        caption,
        paragraphs: parsed_paragraphs,
        definitions_in_article,
        outgoing_refs,
    }
}

// ---------------------------------------------------------------------------
// Same-Law Incoming References (`find_incoming_references`)
// ---------------------------------------------------------------------------

fn make_snippet_chars(line: &str, match_char_start: usize, match_char_end: usize, max_len: usize) -> String {
    let stripped = line.trim();
    let chars: Vec<char> = stripped.chars().collect();
    if chars.len() <= max_len {
        return stripped.to_string();
    }
    let lead_ws = line.chars().take_while(|c| c.is_whitespace()).count();
    let rel_s = match_char_start.saturating_sub(lead_ws);
    let rel_e = match_char_end.saturating_sub(lead_ws).max(rel_s);
    let half = max_len / 2;
    let center = (rel_s + rel_e) / 2;
    let mut start = center.saturating_sub(half);
    let end = (start + max_len).min(chars.len());
    if end - start < max_len {
        start = end.saturating_sub(max_len);
    }
    let mut snippet: String = chars[start..end].iter().collect();
    if start > 0 {
        snippet.insert(0, '…');
    }
    if end < chars.len() {
        snippet.push('…');
    }
    snippet
}

/// Find all other articles in `law_dir` that cite `target_file`.
///
/// Uses a fast substring pre-filter (Kanji article number + adjacent articles for
/// `前条`/`次条`/`前N条`) before invoking full reference parsing on candidate files.
pub fn find_incoming_references(
    law_dir: &Path,
    law_path: &str,
    law_title: &str,
    target_file: &str,
    target_article_num: &str,
    catalog: &LawCatalogIndex,
    law_aliases: &HashMap<String, String>,
) -> Vec<IncomingReference> {
    if !law_dir.is_dir() {
        return Vec::new();
    }
    let norm_target = normalize_rel_file(target_file);
    let Some(dir_idx) = get_law_dir_index(Some(law_dir), None) else {
        return Vec::new();
    };

    let mut needles: Vec<String> = Vec::new();
    let t_clean = target_article_num.trim();
    if !t_clean.is_empty() {
        needles.push(t_clean.to_string());
        if let Some(rest) = t_clean.strip_prefix("附則") {
            needles.push(rest.to_string());
        }
    }
    if let Some((key, is_suppl)) = filename_to_article_key(&norm_target) {
        let kanji_core = article_key_to_kanji(&key, false);
        if !needles.contains(&kanji_core) {
            needles.push(kanji_core.clone());
        }
        if is_suppl {
            let s = format!("附則{}", kanji_core);
            if !needles.contains(&s) {
                needles.push(s);
            }
        }
    }

    let prev_adjacent = dir_idx.relative_file(&norm_target, -1).map(|s| s.to_string());
    let mut next_adjacents: HashSet<String> = HashSet::new();
    for offset in 1..=5isize {
        if let Some(adj) = dir_idx.relative_file(&norm_target, offset) {
            next_adjacents.insert(adj.to_string());
        }
    }

    // Ensure the catalog has `law_dir` for `law_path` if caller passed a partial catalog
    let fallback_catalog: Option<LawCatalogIndex> = if catalog
        .get_entry(law_path)
        .and_then(|e| e.law_dir.as_ref())
        .is_some()
    {
        None
    } else {
        let mut entries: Vec<_> = catalog.entries().values().cloned().collect();
        entries.retain(|e| e.law_path != law_path);
        let mut entry = catalog.get_entry(law_path).cloned().unwrap_or_default();
        entry.law_path = law_path.to_string();
        if entry.title.is_empty() {
            entry.title = law_title.to_string();
        }
        entry.law_dir = Some(law_dir.to_path_buf());
        entries.push(entry);
        Some(LawCatalogIndex::new(&entries))
    };
    let effective_cat = fallback_catalog.as_ref().unwrap_or(catalog);

    let mut ordered_files: Vec<String> = dir_idx.ordered_main_files.clone();
    let mut seen_f: HashSet<String> = ordered_files.iter().cloned().collect();
    if dir_idx.all_files.contains("main.md") && seen_f.insert("main.md".to_string()) {
        ordered_files.insert(0, "main.md".to_string());
    }
    for sf in &dir_idx.all_suppl_files {
        if seen_f.insert(sf.clone()) {
            ordered_files.push(sf.clone());
        }
    }
    let mut appdx_files: Vec<String> = dir_idx
        .all_files
        .iter()
        .filter(|f| f.starts_with("appdx/"))
        .cloned()
        .collect();
    appdx_files.sort();
    for af in appdx_files {
        if seen_f.insert(af.clone()) {
            ordered_files.push(af);
        }
    }

    let mut results: Vec<IncomingReference> = Vec::new();
    let empty_defs: [DefinitionInfo; 0] = [];

    for rel_file in ordered_files {
        if rel_file == norm_target {
            continue;
        }
        let fp = law_dir.join(&rel_file);
        let Ok(content) = std::fs::read_to_string(&fp) else {
            continue;
        };

        let mut is_candidate = needles.iter().any(|n| content.contains(n.as_str()));
        if !is_candidate {
            let prev_hit =
                prev_adjacent.as_deref() == Some(rel_file.as_str()) && content.contains("次条");
            let next_hit = next_adjacents.contains(&rel_file)
                && (content.contains("前条")
                    || content.contains("前二条")
                    || content.contains("前三条")
                    || content.contains("前四条")
                    || content.contains("前五条")
                    || content.contains("前各条"));
            if prev_hit || next_hit {
                is_candidate = true;
            }
        }
        if !is_candidate {
            continue;
        }

        let parsed = parse_article_with_options(
            &content,
            law_path,
            &rel_file,
            effective_cat,
            &empty_defs,
            law_aliases,
            false,
        );

        let mut seen_lines: HashSet<i32> = HashSet::new();
        for para in &parsed.paragraphs {
            for sp in &para.spans {
                let ArticleSpan::Reference(r) = sp else {
                    continue;
                };
                if r.target_law.as_deref() == Some(law_path)
                    && r.target_file.as_deref() == Some(norm_target.as_str())
                {
                    if seen_lines.insert(para.line_no) {
                        results.push(IncomingReference {
                            source_law: law_path.to_string(),
                            source_law_title: law_title.to_string(),
                            source_file: rel_file.clone(),
                            source_article_num: parsed.article_num.clone(),
                            source_caption: parsed.caption.clone(),
                            line_no: para.line_no,
                            snippet: make_snippet_chars(&para.text, r.start, r.end, 140),
                            source_kind_label: None,
                            is_junyo: false,
                        });
                    }
                    break;
                }
            }
        }
    }

    results
}

// ---------------------------------------------------------------------------
// Fast Cross-Law Reference Extractor (For `lawide-db` Parallel Rayon Indexing)
// ---------------------------------------------------------------------------

const MAX_CROSSREF_RANGE_EXPAND: i64 = 6;

const COMMON_STATUTE_ABBREVS: &[(&str, &str)] = &[
    ("個人情報保護法", "個人情報の保護に関する法律"),
    ("特定商取引法", "特定商取引に関する法律"),
    (
        "労働者派遣法",
        "労働者派遣事業の適正な運営の確保及び派遣労働者の保護等に関する法律",
    ),
    (
        "男女雇用機会均等法",
        "雇用の分野における男女の均等な機会及び待遇の確保等に関する法律",
    ),
    (
        "育児介護休業法",
        "育児休業、介護休業等育児又は家族介護を行う労働者の福祉に関する法律",
    ),
    (
        "独占禁止法",
        "私的独占の禁止及び公正取引の確保に関する法律",
    ),
    ("独禁法", "私的独占の禁止及び公正取引の確保に関する法律"),
    (
        "プロバイダ責任制限法",
        "特定電気通信役務提供者の損害賠償責任の制限及び発信者情報の開示に関する法律",
    ),
];

fn crossref_alias_stopwords() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "法令", "法律", "前項", "次項", "同項", "前条", "次条", "同条", "同法", "本法",
            "各号", "条約", "規定", "もの", "こと",
        ]
        .into_iter()
        .collect()
    })
}

const SELF_DEMONSTRATIVE_PREFIXES: &[&str] = &["この", "その", "当該", "他の", "別の", "本", "同"];
const ALLOWED_MODIFIER_PREFIXES: &[&str] = &["改正前", "改正後", "現行", "旧", "新"];

fn cr_law_num_paren_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"（(?P<inner>[^（）]{{0,140}}?(?:明治|大正|昭和|平成|令和)(?:元|{0}+)年[^\s第（）()「」。、]+?第{0}+号[^（）]{{0,80}})）",
            NUM_CHAR_CLASS
        ))
        .unwrap()
    })
}

fn cr_alias_paren_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"（(?P<inner>[^（）]{0,180}?以下(?P<scope>[^「」]{0,24}?)?(?:単に)?「(?P<alias>[^「」]{1,24})」と(?:いう|略称する|称する)[^（）]{0,20})）",
        )
        .unwrap()
    })
}

fn cr_local_alias_scope_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"(?:この(?:条|項|号)|前条|次条|本条|前項|次項|第{}+(?:条|項|号))",
            NUM_CHAR_CLASS
        ))
        .unwrap()
    })
}

fn cr_art_token_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let n = NUM_CHAR_CLASS;
        let br = format!(r"(?:の{0}+)*", n);
        let tail = format!(
            r"(?:第{0}+項(?:から第{0}+項まで)?(?:第{0}+(?:の{0}+)*号|各号)?|第{0}+(?:の{0}+)*号)?",
            n
        );
        Regex::new(&format!(
            r"(?P<suppl>附則)?第(?P<art_num>{n}+)条(?P<branches>{br})(?:から(?P<end_suppl>附則)?第(?P<end_art>{n}+)条(?P<end_br>{br})まで|{tail})",
            n = n,
            br = br,
            tail = tail
        ))
        .unwrap()
    })
}

fn cr_chain_qual_strip_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let n = NUM_CHAR_CLASS;
        Regex::new(&format!(
            r"(?:第{0}+(?:の{0}+)*(?:項|号)(?:から第{0}+(?:の{0}+)*(?:項|号)まで)?|各号|本文|ただし書)",
            n
        ))
        .unwrap()
    })
}

fn cr_chain_conj_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:及び|並びに|又は|若しくは|、)+$").unwrap())
}

fn cr_bare_law_anchor_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?:の規定|の適用|の定め|に規定する|による|に基づく)").unwrap()
    })
}

fn cr_era_prefixed_title_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:明治|大正|昭和|平成|令和).+?号[（(](.+)[）)]$").unwrap())
}

fn cr_impl_ordinance_title_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(.+?)(施行令|施行規則|施行細則)$").unwrap())
}

#[inline]
fn is_kanji_ext(ch: char) -> bool {
    let code = ch as u32;
    (0x4E00..=0x9FFF).contains(&code) || (0x3400..=0x4DBF).contains(&code) || matches!(ch, '々' | 'ヶ')
}

#[inline]
fn is_alnum_or_kata(ch: char) -> bool {
    let code = ch as u32;
    (0x30A0..=0x30FF).contains(&code)
        || (0x30..=0x39).contains(&code)
        || (0x41..=0x5A).contains(&code)
        || (0x61..=0x7A).contains(&code)
        || (0xFF10..=0xFF19).contains(&code)
        || (0xFF21..=0xFF3A).contains(&code)
        || (0xFF41..=0xFF5A).contains(&code)
}

fn has_valid_crossref_boundary(text: &str, byte_start: usize, matched: &str, is_alias: bool) -> bool {
    if byte_start == 0 {
        return true;
    }
    let prefix_str = &text[..byte_start];
    let Some(prev_ch) = prefix_str.chars().next_back() else {
        return true;
    };

    if matched == "個人情報の保護に関する法律" && prefix_str.ends_with("保有する") {
        return false;
    }

    let matched_chars = matched.chars().count();
    if is_alias && matched_chars <= 2 {
        for dem in SELF_DEMONSTRATIVE_PREFIXES {
            if prefix_str.ends_with(dem) {
                return false;
            }
        }
    }

    if matched_chars == 1 {
        if is_kanji_ext(prev_ch) || is_alnum_or_kata(prev_ch) {
            return false;
        }
        return true;
    }

    if is_kanji_ext(prev_ch) {
        for mod_prefix in ALLOWED_MODIFIER_PREFIXES {
            if prefix_str.ends_with(mod_prefix) {
                return true;
            }
        }
        return false;
    }

    true
}

fn longest_valid_trie_match<'a>(
    trie: &'a ReverseTrie,
    text: &'a str,
    byte_end: usize,
    is_alias: bool,
) -> Option<(usize, &'a str, &'a str)> {
    for (s_b, matched, lp) in trie.matches_ending_at(text, byte_end) {
        if has_valid_crossref_boundary(text, s_b, matched, is_alias) {
            return Some((s_b, matched, lp));
        }
    }
    None
}

/// Lightweight pre-loaded target file lookup table for a single law (zero per-ref disk syscalls).
#[derive(Debug, Clone, Default)]
pub struct FastLawFiles {
    pub main_map: HashMap<String, String>,
    pub suppl_map: HashMap<String, String>,
    pub suppl_original: Option<String>,
    pub has_main_md: bool,
}

impl FastLawFiles {
    pub fn build_from_files<I, S>(rel_files: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut main_map: HashMap<String, String> = HashMap::new();
        let mut suppl_map: HashMap<String, String> = HashMap::new();
        let mut suppl_original: Option<String> = None;
        let mut has_main_md = false;

        for rf_raw in rel_files {
            let rf = normalize_rel_file(rf_raw.as_ref());
            if rf == "main.md" {
                has_main_md = true;
                continue;
            }
            if rf == "suppl/original.md" {
                suppl_original = Some(rf);
                continue;
            }
            if let Some(rm) = art_range_filename_re().captures(&rf) {
                let prefix = rm.name("prefix").map(|m| m.as_str()).unwrap_or("");
                let is_suppl = prefix == "suppl" || prefix.starts_with("suppl/");
                let s_main: i64 = rm
                    .name("start_main")
                    .and_then(|m| m.as_str().parse().ok())
                    .unwrap_or(0);
                let e_main: i64 = rm
                    .name("end_main")
                    .and_then(|m| m.as_str().parse().ok())
                    .unwrap_or(0);
                let s_br = rm.name("start_br").map(|m| m.as_str()).unwrap_or("");
                let e_br = rm.name("end_br").map(|m| m.as_str()).unwrap_or("");
                let s_key = if s_br.is_empty() {
                    s_main.to_string()
                } else {
                    let brs: Vec<String> = s_br
                        .trim_start_matches('-')
                        .split('-')
                        .filter(|s| !s.is_empty())
                        .filter_map(|s| s.parse::<i64>().ok().map(|v| v.to_string()))
                        .collect();
                    format!("{}-{}", s_main, brs.join("-"))
                };
                let target_dict = if is_suppl {
                    &mut suppl_map
                } else {
                    &mut main_map
                };
                if s_br.is_empty() && e_br.is_empty() && e_main > s_main && e_main - s_main <= 50 {
                    for k in s_main..=e_main {
                        target_dict.entry(k.to_string()).or_insert_with(|| rf.clone());
                    }
                } else {
                    target_dict.entry(s_key).or_insert_with(|| rf.clone());
                }
                continue;
            }

            if let Some((key, is_suppl)) = filename_to_article_key(&rf) {
                let target_dict = if is_suppl {
                    &mut suppl_map
                } else {
                    &mut main_map
                };
                target_dict.entry(key).or_insert(rf);
            }
        }

        Self {
            main_map,
            suppl_map,
            suppl_original,
            has_main_md,
        }
    }

    pub fn resolve(&self, article_key: &str, is_suppl: bool) -> Option<&str> {
        if is_suppl {
            self.suppl_map
                .get(article_key)
                .map(|s| s.as_str())
                .or(self.suppl_original.as_deref())
        } else {
            self.main_map.get(article_key).map(|s| s.as_str())
        }
    }
}

/// Pre-compiled, `Send + Sync` global index for blazing-fast parallel cross-law reference extraction.
#[derive(Debug)]
pub struct CrossRefCatalogIndex {
    pub by_law_num: HashMap<String, String>,
    pub by_title: HashMap<String, String>,
    pub title_trie: ReverseTrie,
    pub title_end_chars: HashSet<char>,
    pub law_files_index: HashMap<String, FastLawFiles>,
}

impl CrossRefCatalogIndex {
    /// Build from a `LawCatalogIndex` and pre-loaded per-law file lists (`law_path -> rel_files`).
    pub fn build(
        catalog: &LawCatalogIndex,
        law_files_by_path: HashMap<String, Vec<String>>,
    ) -> Self {
        let mut sorted: Vec<_> = catalog.entries().values().collect();
        sorted.sort_by(|a, b| {
            let ka = (
                kind_priority(&a.kind),
                a.title.chars().count(),
                a.law_path.as_str(),
            );
            let kb = (
                kind_priority(&b.kind),
                b.title.chars().count(),
                b.law_path.as_str(),
            );
            ka.cmp(&kb)
        });

        let stopwords = generic_law_stopwords();
        let mut by_law_num: HashMap<String, String> = HashMap::with_capacity(sorted.len() * 2);
        let mut by_title: HashMap<String, String> = HashMap::with_capacity(sorted.len());
        let mut title_trie = ReverseTrie::new();

        for law in &sorted {
            let lp = &law.law_path;
            let raw_num = law.law_num.trim();
            if !raw_num.is_empty() {
                let norm = normalize_law_num(raw_num);
                by_law_num.entry(norm).or_insert_with(|| lp.clone());
                by_law_num
                    .entry(raw_num.to_string())
                    .or_insert_with(|| lp.clone());
            }

            let title = law.title.trim();
            if !title.is_empty() && !stopwords.contains(title) {
                by_title.entry(title.to_string()).or_insert_with(|| lp.clone());
                if title.chars().count() >= 2 {
                    title_trie.insert(title, lp);
                }
            }

            if let Some(em) = cr_era_prefixed_title_re().captures(title) {
                let inner = em.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                if inner.chars().count() >= 2 && !stopwords.contains(inner) && !by_title.contains_key(inner)
                {
                    by_title.insert(inner.to_string(), lp.clone());
                    title_trie.insert(inner, lp);
                }
            }
        }

        if let Some(const_lp) = by_title.get("日本国憲法").cloned() {
            if !by_title.contains_key("憲法") {
                by_title.insert("憲法".to_string(), const_lp.clone());
                title_trie.insert("憲法", &const_lp);
            }
        }

        for &(abbr, official) in COMMON_STATUTE_ABBREVS {
            if let Some(target_lp) = by_title.get(official).cloned() {
                if !by_title.contains_key(abbr) {
                    by_title.insert(abbr.to_string(), target_lp.clone());
                    title_trie.insert(abbr, &target_lp);
                }
            }
        }

        if catalog.contains_law("act/1947/054") {
            for alias in [
                "独占禁止法",
                "独禁法",
                "私的独占の禁止及び公正取引の確保に関する法律",
            ] {
                if !by_title.contains_key(alias) {
                    by_title.insert(alias.to_string(), "act/1947/054".to_string());
                    title_trie.insert(alias, "act/1947/054");
                }
            }
        }

        let title_end_chars = title_trie.end_chars();
        let law_files_index: HashMap<String, FastLawFiles> = law_files_by_path
            .into_iter()
            .map(|(lp, files)| (lp, FastLawFiles::build_from_files(files)))
            .collect();

        Self {
            by_law_num,
            by_title,
            title_trie,
            title_end_chars,
            law_files_index,
        }
    }

    pub fn lookup_law_num(&self, raw_law_num: &str) -> Option<&str> {
        let trimmed = raw_law_num.trim();
        if trimmed.is_empty() {
            return None;
        }
        let norm = normalize_law_num(trimmed);
        self.by_law_num
            .get(&norm)
            .or_else(|| self.by_law_num.get(trimmed))
            .map(|s| s.as_str())
    }
}

/// One deduplicated cross-law reference row emitted by `extract_cross_law_refs_for_law`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedCrossRef {
    pub source_law: String,
    pub source_file: String,
    pub source_article_num: String,
    pub source_caption: String,
    pub target_law: String,
    pub target_file: String,
    pub target_article_num: String,
    pub ref_text: String,
    pub line_no: i32,
    pub snippet: String,
    pub is_junyo: bool,
}

fn is_junyo_context(line: &str, ref_byte_start: usize, ref_byte_end: usize) -> bool {
    if !line.contains("準用") {
        return false;
    }

    // 1. Immediate prefix right before the citation
    let before = &line[..ref_byte_start];
    if before.ends_with("準用する") || before.ends_with("準用される") {
        return true;
    }

    // 2. Ignore citations inside quoted `「...」` text
    if let Some(open_q) = before.rfind('「') {
        if !before[open_q..].contains('」') {
            if let Some(rel_close) = line[ref_byte_end..].find('」') {
                if !line[ref_byte_end..ref_byte_end + rel_close].contains("準用") {
                    return false;
                }
            }
        }
    }

    // 3. Scan forward in same sentence at same paren/quote level
    let sent_end = line[ref_byte_end..]
        .find('。')
        .map(|rel| ref_byte_end + rel)
        .unwrap_or(line.len());

    let mut top_chars = String::new();
    let mut p_depth = 0usize;
    let mut q_depth = 0usize;
    let mut count = 0usize;
    for ch in line[ref_byte_end..sent_end].chars() {
        if ch == '（' {
            p_depth += 1;
        } else if ch == '）' {
            if p_depth == 0 {
                break;
            }
            p_depth -= 1;
        } else if ch == '「' {
            q_depth += 1;
        } else if ch == '」' {
            if q_depth == 0 {
                break;
            }
            q_depth -= 1;
        } else if p_depth == 0 && q_depth == 0 {
            top_chars.push(ch);
            count += 1;
            if count >= 220 {
                break;
            }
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

fn extract_crossref_aliases_from_text(
    text: &str,
    cat_idx: &CrossRefCatalogIndex,
) -> (HashMap<String, String>, HashMap<String, String>) {
    let mut law_wide: HashMap<String, String> = HashMap::new();
    let mut file_local: HashMap<String, String> = HashMap::new();

    if !text.contains("以下") || !text.contains('「') {
        return (law_wide, file_local);
    }

    let stopwords = crossref_alias_stopwords();
    for caps in cr_alias_paren_re().captures_iter(text) {
        let full = caps.get(0).unwrap();
        let alias = caps.name("alias").map(|m| m.as_str().trim()).unwrap_or("");
        if alias.is_empty()
            || stopwords.contains(alias)
            || alias.chars().count() > 24
            || alias
                .chars()
                .any(|c| matches!(c, '条' | '項' | '号' | '、' | '。' | '（' | '）'))
        {
            continue;
        }

        let inner = caps.name("inner").map(|m| m.as_str()).unwrap_or("");
        let mut target_lp: Option<String> = None;
        if let Some(ln) = law_num_re().find(inner) {
            target_lp = cat_idx.lookup_law_num(ln.as_str()).map(|s| s.to_string());
        }
        if target_lp.is_none() {
            if let Some((_, _, lp)) =
                longest_valid_trie_match(&cat_idx.title_trie, text, full.start(), false)
            {
                target_lp = Some(lp.to_string());
            }
        }
        let Some(lp) = target_lp else {
            continue;
        };

        let scope_str = caps.name("scope").map(|m| m.as_str()).unwrap_or("");
        if cr_local_alias_scope_re().is_match(scope_str) {
            file_local.entry(alias.to_string()).or_insert(lp);
        } else {
            law_wide.entry(alias.to_string()).or_insert_with(|| lp.clone());
            file_local.entry(alias.to_string()).or_insert(lp);
        }
    }

    (law_wide, file_local)
}

fn parse_cr_art_key(art_num_str: &str, branches_str: &str) -> Option<String> {
    let main_n = kanji_to_int(art_num_str)?;
    if main_n <= 0 || main_n > 5000 {
        return None;
    }
    if branches_str.is_empty() {
        return Some(main_n.to_string());
    }
    let mut parts = vec![main_n.to_string()];
    for bm in branch_item_re().captures_iter(branches_str) {
        let sub_n = kanji_to_int(bm.get(1)?.as_str())?;
        if sub_n <= 0 || sub_n > 500 {
            return None;
        }
        parts.push(sub_n.to_string());
    }
    Some(parts.join("-"))
}

fn paren_depth_before_byte(line: &str, byte_pos: usize) -> usize {
    if !line.contains('（') {
        return 0;
    }
    let mut d = 0usize;
    for ch in line[..byte_pos].chars() {
        if ch == '（' {
            d += 1;
        } else if ch == '）' {
            d = d.saturating_sub(1);
        }
    }
    d
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars).collect()
    }
}

fn make_snippet_bytes(line: &str, byte_start: usize, byte_end: usize, max_len: usize) -> String {
    let cmap = CharMap::new(line);
    make_snippet_chars(
        line,
        cmap.byte_to_char(byte_start),
        cmap.byte_to_char(byte_end),
        max_len,
    )
}

#[allow(clippy::too_many_arguments)]
fn extract_cross_refs_from_article(
    source_law: &str,
    raw_text: &str,
    cat_idx: &CrossRefCatalogIndex,
    alias_trie: Option<&ReverseTrie>,
    alias_end_chars: &HashSet<char>,
) -> Vec<(String, String, String, String, i32, String, bool)> {
    let has_jo = raw_text.contains('条');
    let has_gou = raw_text.contains("号）") || raw_text.contains("号。");
    let has_bare = raw_text.contains("の規定")
        || raw_text.contains("による")
        || raw_text.contains("の適用")
        || raw_text.contains("に規定する");
    if !has_jo && !has_gou && !has_bare {
        return Vec::new();
    }

    type CrossRefDedupKey = (String, String);
    type CrossRefDedupVal = (String, String, i32, String, bool);
    // `(target_law, target_file) -> (target_art_num, ref_text, line_no, snippet, is_junyo)`
    let mut dedup: HashMap<CrossRefDedupKey, CrossRefDedupVal> = HashMap::new();
    // Track which target laws got an exact article citation so we don't emit redundant law-level rows
    let mut exact_target_laws: HashSet<String> = HashSet::new();

    let record = |dedup: &mut HashMap<CrossRefDedupKey, CrossRefDedupVal>,
                  exact_target_laws: &mut HashSet<String>,
                  target_lp: &str,
                  target_file: &str,
                  target_art_num: String,
                  ref_text: &str,
                  line_no: i32,
                  line: &str,
                  span_s: usize,
                  span_e: usize| {
        if target_lp.is_empty() || target_lp == source_law {
            return;
        }
        let junyo = is_junyo_context(line, span_s, span_e);
        if !target_file.is_empty() {
            exact_target_laws.insert(target_lp.to_string());
        }
        let key = (target_lp.to_string(), target_file.to_string());
        if let Some(existing) = dedup.get_mut(&key) {
            if junyo && !existing.4 {
                existing.1 = truncate_chars(ref_text, 120);
                existing.2 = line_no;
                existing.3 = make_snippet_bytes(line, span_s, span_e, 140);
                existing.4 = true;
            }
        } else {
            dedup.insert(
                key,
                (
                    target_art_num,
                    truncate_chars(ref_text, 120),
                    line_no,
                    make_snippet_bytes(line, span_s, span_e, 140),
                    junyo,
                ),
            );
        }
    };

    let mut last_cross_law_by_depth: HashMap<usize, String> = HashMap::new();
    let set_last_cross = |map: &mut HashMap<usize, String>, depth: usize, lp: String| {
        map.insert(depth, lp);
        map.retain(|&d, _| d <= depth);
    };
    let get_last_cross = |map: &HashMap<usize, String>, depth: usize| -> Option<String> {
        for d in (0..=depth).rev() {
            if let Some(lp) = map.get(&d) {
                return Some(lp.clone());
            }
        }
        None
    };

    for (idx, line) in split_lines_exact(raw_text).into_iter().enumerate() {
        let line_no = (idx + 1) as i32;
        if line.is_empty() {
            continue;
        }
        let stripped = line.trim_start();
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }

        let line_has_jo = line.contains('条');
        let line_has_paren = line.contains('（');

        // Step 1: Parenthetical law-number spans on this line
        let mut paren_law_by_end: HashMap<usize, (String, usize, usize)> = HashMap::new();
        let mut paren_law_spans: Vec<(usize, usize, String, usize)> = Vec::new();
        let mut locked_ranges: Vec<(usize, usize)> = Vec::new();

        if line_has_paren && line.contains('号') {
            for pm in cr_law_num_paren_re().captures_iter(line) {
                let inner = pm.name("inner").map(|m| m.as_str()).unwrap_or("");
                let Some(ln) = law_num_re().find(inner) else {
                    continue;
                };
                let Some(target_lp) = cat_idx.lookup_law_num(ln.as_str()) else {
                    continue;
                };
                let full = pm.get(0).unwrap();
                let p_start = full.start();
                let p_end = full.end();
                let t_start =
                    longest_valid_trie_match(&cat_idx.title_trie, line, p_start, false)
                        .map(|(s, _, _)| s)
                        .unwrap_or(p_start);
                let depth = paren_depth_before_byte(line, t_start);
                paren_law_by_end.insert(p_end, (target_lp.to_string(), t_start, depth));
                paren_law_spans.push((t_start, p_end, target_lp.to_string(), depth));
                locked_ranges.push((p_start, p_end));
            }
        }

        let mut consumed_paren_ends: HashSet<usize> = HashSet::new();
        let mut chain_by_depth: HashMap<usize, (String, usize)> = HashMap::new();

        // Step 2: Walk `第〇条` tokens left-to-right
        if line_has_jo {
            let mut p_idx = 0usize;
            let n_parens = paren_law_spans.len();

            for am in cr_art_token_re().captures_iter(line) {
                let full = am.get(0).unwrap();
                let a_start = full.start();
                let a_end = full.end();

                while p_idx < n_parens && paren_law_spans[p_idx].1 <= a_start {
                    let (_, _, ref p_lp, p_depth) = paren_law_spans[p_idx];
                    if p_lp != source_law {
                        set_last_cross(&mut last_cross_law_by_depth, p_depth, p_lp.clone());
                    }
                    p_idx += 1;
                }

                if locked_ranges.iter().any(|&(ls, le)| ls <= a_start && a_start < le) {
                    continue;
                }

                let depth = paren_depth_before_byte(line, a_start);
                let mut target_lp: Option<String> = None;
                let mut ref_start = a_start;

                // 2a. Immediately follows `〇〇法（...号...）`
                if let Some((p_lp, t_start, _)) = paren_law_by_end.get(&a_start) {
                    target_lp = Some(p_lp.clone());
                    ref_start = *t_start;
                    consumed_paren_ends.insert(a_start);
                }
                // 2b. Immediately follows `同法`
                else if line[..a_start].ends_with("同法") {
                    if let Some(prev_lp) = get_last_cross(&last_cross_law_by_depth, depth) {
                        target_lp = Some(prev_lp);
                        ref_start = a_start - "同法".len();
                    }
                }
                // 2c. Immediately follows pure-alias parenthetical `〇〇法（以下「法」という。）`
                else if line[..a_start].ends_with('）') {
                    let search_start = line[..a_start]
                        .char_indices()
                        .rev()
                        .nth(80)
                        .map(|(b, _)| b)
                        .unwrap_or(0);
                    if let Some(rel_open) = line[search_start..a_start].rfind('（') {
                        let open_p = search_start + rel_open;
                        let seg = &line[open_p..a_start];
                        if seg.contains("以下") && seg.contains('「') {
                            if let Some((ts, _, lp)) = longest_valid_trie_match(
                                &cat_idx.title_trie,
                                line,
                                open_p,
                                false,
                            ) {
                                target_lp = Some(lp.to_string());
                                ref_start = ts;
                            }
                        }
                    }
                }

                // 2d. Preceded by catalog law title or per-law alias
                if target_lp.is_none() && a_start > 0 {
                    if let Some(prev_ch) = line[..a_start].chars().next_back() {
                        let mut best_len = 0usize;
                        if cat_idx.title_end_chars.contains(&prev_ch) {
                            if let Some((ts, _, lp)) = longest_valid_trie_match(
                                &cat_idx.title_trie,
                                line,
                                a_start,
                                false,
                            ) {
                                best_len = a_start - ts;
                                target_lp = Some(lp.to_string());
                                ref_start = ts;
                            }
                        }
                        if let Some(a_trie) = alias_trie {
                            if alias_end_chars.contains(&prev_ch) {
                                if let Some((ts, _, lp)) =
                                    longest_valid_trie_match(a_trie, line, a_start, true)
                                {
                                    if (a_start - ts) > best_len {
                                        target_lp = Some(lp.to_string());
                                        ref_start = ts;
                                    }
                                }
                            }
                        }
                    }
                }

                // 2e. Conjunction chain continuation
                if target_lp.is_none() {
                    if let Some((c_lp, c_end)) = chain_by_depth.get(&depth) {
                        if *c_end <= a_start && line[*c_end..a_start].chars().count() <= 200 {
                            if let Some(stripped_b) = strip_balanced_parens(&line[*c_end..a_start])
                            {
                                let stripped_q =
                                    cr_chain_qual_strip_re().replace_all(&stripped_b, "");
                                if cr_chain_conj_re().is_match(&stripped_q) {
                                    target_lp = Some(c_lp.clone());
                                    ref_start = a_start;
                                }
                            }
                        }
                    }
                }

                if let Some(tlp) = target_lp {
                    if tlp != source_law {
                        set_last_cross(&mut last_cross_law_by_depth, depth, tlp.clone());
                        chain_by_depth.insert(depth, (tlp.clone(), a_end));
                        chain_by_depth.retain(|&d, _| d <= depth);

                        if let Some(t_files) = cat_idx.law_files_index.get(&tlp) {
                            let suppl_flag = am.name("suppl").is_some();
                            let art_num_str = am.name("art_num").map(|m| m.as_str()).unwrap_or("");
                            let branches_str =
                                am.name("branches").map(|m| m.as_str()).unwrap_or("");
                            if let Some(start_key) = parse_cr_art_key(art_num_str, branches_str) {
                                let ref_text = &line[ref_start..a_end];
                                let mut keys_to_emit: Vec<(String, bool)> =
                                    vec![(start_key.clone(), suppl_flag)];

                                if let Some(end_art_m) = am.name("end_art") {
                                    let end_br_str =
                                        am.name("end_br").map(|m| m.as_str()).unwrap_or("");
                                    let end_suppl_flag = am.name("end_suppl").is_some();
                                    if let Some(end_key) =
                                        parse_cr_art_key(end_art_m.as_str(), end_br_str)
                                    {
                                        if branches_str.is_empty()
                                            && end_br_str.is_empty()
                                            && suppl_flag == end_suppl_flag
                                        {
                                            if let (Ok(s_i), Ok(e_i)) =
                                                (start_key.parse::<i64>(), end_key.parse::<i64>())
                                            {
                                                if e_i > s_i
                                                    && e_i - s_i <= MAX_CROSSREF_RANGE_EXPAND
                                                {
                                                    for k_i in (s_i + 1)..=e_i {
                                                        keys_to_emit
                                                            .push((k_i.to_string(), suppl_flag));
                                                    }
                                                } else if e_i > s_i {
                                                    keys_to_emit.push((end_key, end_suppl_flag));
                                                }
                                            }
                                        } else if end_key != start_key {
                                            keys_to_emit.push((end_key, end_suppl_flag));
                                        }
                                    }
                                }

                                let mut matched_any = false;
                                for (akey, is_sup) in keys_to_emit {
                                    if let Some(t_file) = t_files.resolve(&akey, is_sup) {
                                        matched_any = true;
                                        record(
                                            &mut dedup,
                                            &mut exact_target_laws,
                                            &tlp,
                                            t_file,
                                            article_key_to_kanji(&akey, is_sup),
                                            ref_text,
                                            line_no,
                                            line,
                                            ref_start,
                                            a_end,
                                        );
                                    }
                                }
                                if !matched_any {
                                    record(
                                        &mut dedup,
                                        &mut exact_target_laws,
                                        &tlp,
                                        "",
                                        String::new(),
                                        ref_text,
                                        line_no,
                                        line,
                                        ref_start,
                                        a_end,
                                    );
                                }
                            }
                        }
                    } else {
                        chain_by_depth.remove(&depth);
                    }
                } else {
                    chain_by_depth.remove(&depth);
                }
            }

            while p_idx < n_parens {
                let (_, _, ref p_lp, p_depth) = paren_law_spans[p_idx];
                if p_lp != source_law {
                    set_last_cross(&mut last_cross_law_by_depth, p_depth, p_lp.clone());
                }
                p_idx += 1;
            }
        }

        // Step 3: Law-level citations for any `〇〇法（...号）` not followed by an article number
        for (t_start, p_end, p_lp, p_depth) in paren_law_spans {
            if p_lp != source_law {
                set_last_cross(&mut last_cross_law_by_depth, p_depth, p_lp.clone());
                if !consumed_paren_ends.contains(&p_end) && !exact_target_laws.contains(&p_lp) {
                    record(
                        &mut dedup,
                        &mut exact_target_laws,
                        &p_lp,
                        "",
                        String::new(),
                        &line[t_start..p_end],
                        line_no,
                        line,
                        t_start,
                        p_end,
                    );
                }
            }
        }

        // Step 4: Bare law-level citations like `民法の規定による`
        if line.contains("の規定")
            || line.contains("の適用")
            || line.contains("の定め")
            || line.contains("に規定する")
            || line.contains("による")
            || line.contains("に基づく")
        {
            for bm in cr_bare_law_anchor_re().find_iter(line) {
                let pos = bm.start();
                if pos == 0 {
                    continue;
                }
                let Some(prev_ch) = line[..pos].chars().next_back() else {
                    continue;
                };
                if !cat_idx.title_end_chars.contains(&prev_ch) {
                    continue;
                }
                if let Some((t_start, _, target_lp)) =
                    longest_valid_trie_match(&cat_idx.title_trie, line, pos, false)
                {
                    if target_lp != source_law {
                        let d = paren_depth_before_byte(line, t_start);
                        set_last_cross(&mut last_cross_law_by_depth, d, target_lp.to_string());
                        if !exact_target_laws.contains(target_lp) {
                            record(
                                &mut dedup,
                                &mut exact_target_laws,
                                target_lp,
                                "",
                                String::new(),
                                &line[t_start..bm.end()],
                                line_no,
                                line,
                                t_start,
                                bm.end(),
                            );
                        }
                    }
                }
            }
        }
    }

    // Drop law-level placeholder `(lp, "")` if we also captured an exact article citation
    let mut results = Vec::with_capacity(dedup.len());
    for ((target_lp, target_file), (art_num, ref_text, line_no, snippet, is_junyo)) in dedup {
        if target_file.is_empty() && exact_target_laws.contains(&target_lp) {
            continue;
        }
        results.push((
            target_lp,
            target_file,
            art_num,
            ref_text,
            line_no,
            snippet,
            is_junyo,
        ));
    }
    results
}

fn is_indexable_crossref_file(rel_file: &str) -> bool {
    rel_file == "main.md"
        || (rel_file.starts_with("art-") && rel_file.ends_with(".md"))
        || (rel_file.starts_with("suppl/") && rel_file.ends_with(".md"))
}

fn article_order_rank(rel_file: &str) -> u8 {
    if rel_file == "enact.md" {
        0
    } else if rel_file == "main.md" {
        1
    } else if rel_file.starts_with("art-") {
        2
    } else {
        3
    }
}

/// Fast two-pass cross-law reference extractor for a single law (safe to invoke in parallel via `rayon`).
///
/// `articles`: slice of `(rel_file, article_num_or_empty, caption_or_empty, raw_markdown)`.
pub fn extract_cross_law_refs_for_law(
    source_law: &str,
    source_title: &str,
    source_kind: &str,
    articles: &[(String, String, String, String)],
    cross_idx: &CrossRefCatalogIndex,
) -> Vec<ExtractedCrossRef> {
    let mut ordered: Vec<&(String, String, String, String)> = articles.iter().collect();
    ordered.sort_by(|a, b| {
        article_order_rank(&a.0)
            .cmp(&article_order_rank(&b.0))
            .then_with(|| a.0.cmp(&b.0))
    });

    // Pass 1: Collect law-wide aliases from main articles (+ enact.md) & per-file aliases
    let mut main_aliases: HashMap<String, String> = HashMap::new();
    let mut file_local_aliases: HashMap<&str, HashMap<String, String>> = HashMap::new();

    for (rel_file, _art_num, _caption, body) in &ordered {
        let is_suppl = rel_file.starts_with("suppl/");
        let (lw_al, loc_al) = extract_crossref_aliases_from_text(body, cross_idx);
        if !is_suppl {
            for (k, v) in lw_al {
                main_aliases.entry(k).or_insert(v);
            }
        }
        if !loc_al.is_empty() {
            file_local_aliases.insert(rel_file.as_str(), loc_al);
        }
    }

    // Fallback parent-law alias for `〇〇施行令` / `〇〇施行規則` if `"法"` wasn't explicitly declared
    if !main_aliases.contains_key("法")
        && matches!(
            source_kind,
            "cabinet-order" | "ministerial-ordinance" | "rule"
        )
    {
        if let Some(im) = cr_impl_ordinance_title_re().captures(source_title) {
            let base_title = im.get(1).map(|m| m.as_str()).unwrap_or("");
            let suffix = im.get(2).map(|m| m.as_str()).unwrap_or("");
            if let Some(parent_lp) = cross_idx.by_title.get(base_title) {
                if parent_lp != source_law {
                    main_aliases.insert("法".to_string(), parent_lp.clone());
                }
            }
            if suffix == "施行規則" && !main_aliases.contains_key("令") {
                let ord_title = format!("{}施行令", base_title);
                if let Some(ord_lp) = cross_idx.by_title.get(&ord_title) {
                    if ord_lp != source_law {
                        main_aliases.insert("令".to_string(), ord_lp.clone());
                    }
                }
            }
        }
    }

    let build_trie = |map: &HashMap<String, String>| -> (Option<ReverseTrie>, HashSet<char>) {
        if map.is_empty() {
            return (None, HashSet::new());
        }
        let mut trie = ReverseTrie::new();
        let mut ends = HashSet::new();
        for (k, v) in map {
            if !k.is_empty() && !v.is_empty() {
                trie.insert(k, v);
                if let Some(c) = k.chars().next_back() {
                    ends.insert(c);
                }
            }
        }
        (Some(trie), ends)
    };

    let (main_alias_trie, main_alias_ends) = build_trie(&main_aliases);
    let mut rows_out: Vec<ExtractedCrossRef> = Vec::new();

    // Pass 2: Extract cross-law citations per article
    for (rel_file, art_num_in, caption_in, body) in ordered {
        if !is_indexable_crossref_file(rel_file) {
            continue;
        }

        let refs = if let Some(loc_al) = file_local_aliases.get(rel_file.as_str()) {
            let mut merged = main_aliases.clone();
            for (k, v) in loc_al {
                merged.insert(k.clone(), v.clone());
            }
            let (a_trie, a_ends) = build_trie(&merged);
            extract_cross_refs_from_article(source_law, body, cross_idx, a_trie.as_ref(), &a_ends)
        } else {
            extract_cross_refs_from_article(
                source_law,
                body,
                cross_idx,
                main_alias_trie.as_ref(),
                &main_alias_ends,
            )
        };

        if refs.is_empty() {
            continue;
        }

        let (mut art_num, caption) = if art_num_in.is_empty() {
            extract_quick_article_header(body, rel_file)
        } else {
            (art_num_in.clone(), caption_in.clone())
        };
        if rel_file == "main.md" && art_num == "main" {
            art_num = "本則".to_string();
        }

        for (target_law, target_file, target_article_num, ref_text, line_no, snippet, is_junyo) in
            refs
        {
            rows_out.push(ExtractedCrossRef {
                source_law: source_law.to_string(),
                source_file: rel_file.clone(),
                source_article_num: art_num.clone(),
                source_caption: caption.clone(),
                target_law,
                target_file,
                target_article_num,
                ref_text,
                line_no,
                snippet,
                is_junyo,
            });
        }
    }

    rows_out
}

/// Clear all internal parser caches (useful in tests or after repository updates).
pub fn clear_caches() {
    crate::numerals::clear_dir_cache();
    law_defs_cache().lock().clear();
}
