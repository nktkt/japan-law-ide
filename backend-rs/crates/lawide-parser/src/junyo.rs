//! Japanese Statutory Mutatis Mutandis (`準用`) & Substitution (`読替え`) Macro Expansion Engine.
//!
//! Detects operative `準用` and explicit `読替え適用` clauses, resolves relative, same-law,
//! range (capped at `MAX_RANGE_ARTICLES = 5`), and cross-law targets, parses both inline
//! substitution chains (supporting nested `「...」` quotes) and 2-column/3-column Markdown
//! pipe `読替え表` tables (including e-Gov rowspan continuation rows), and performs a single
//! non-recursive longest-first replacement pass producing exact diff segments.
//!
//! Decoupled from Git/DB via a generic target-article loader closure
//! `F: Fn(&str, &str) -> Option<(String, String)>` returning `(raw_markdown, law_title)`.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use lawide_models::{
    ArticleJunyoResponse, DiffOp, JunyoExpandedParagraph, JunyoExpansion, JunyoSegment,
    JunyoSubstitution, ParagraphKind,
};
use regex::Regex;

use crate::legal_parser::{
    article_core_pattern, build_alias_trie, check_title_boundary,
    extract_definitions_and_raw_aliases_from_article, extract_law_definitions_and_aliases,
    parse_markdown_structure, pure_law_alias_paren_re, resolve_raw_aliases, strip_balanced_parens,
};
use crate::numerals::{
    article_key_to_default_filename, filename_to_article_key, int_to_kanji, kanji_to_int,
    law_num_re, parse_article_num_to_key, LawCatalogIndex, LawDirIndex, ReverseTrie,
    NUM_CHAR_CLASS,
};

pub const MAX_RANGE_ARTICLES: usize = 5;
pub const MAX_TARGETS_PER_CLAUSE: usize = 15;

// ---------------------------------------------------------------------------
// Compiled Regexes
// ---------------------------------------------------------------------------

fn operative_junyo_end_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?:これを|それぞれ)?準用(?:する|される|するものとする|されるものとする|するほか|し、|するものとし、)")
            .unwrap()
    })
}

fn nested_junyo_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?:これを|それぞれ|について|に|を)準用(?:する|される|するものとする|されるものとする|し、)")
            .unwrap()
    })
}

fn yomikae_table_intro_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:次の表|読替えは、?次の表|読み替えるものとする|同表の中欄|同表の下欄|読み替えられる字句|読み替える字句)",
        )
        .unwrap()
    })
}

fn yomikae_tekiyo_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"の規定の適用については[、,]|を適用する場合においては[、,]").unwrap()
    })
}

fn leading_struct_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let art = article_core_pattern();
        Regex::new(&format!(
            r"^(?:(?:附則)?{0}(?:から{0}まで)?[　\s]+|(?:[0-9０-９]{{1,3}}|[①-⑳])[．.]?[　\s]+|(?:[-*+]\s+)?[一二三四五六七八九十百]+(?:の[一二三四五六七八九十百]+)*[　\s]+|(?:[-*+]\s+)?[イロハニホヘトチリヌルヲワカヨタレソツネナラム][　\s]+)",
            art
        ))
        .unwrap()
    })
}

fn target_item_num_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:[ \t]*)(?:[-*+]\s+)?(?:\*\*)?([一二三四五六七八九十百]+(?:の[一二三四五六七八九十百]+)*)(?:\*\*)?[．.]?[　\s]+",
        )
        .unwrap()
    })
}

fn md_table_sep_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\|[\s:\-]+(?:\|[\s:\-]+)*\|?$").unwrap())
}

fn junyo_conj_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:(?:本文|ただし書|但書|前段|後段|各号列記以外の部分|各号|の規定)*(?:及び|並びに|又は|若しくは|、|から))+$",
        )
        .unwrap()
    })
}

fn potential_law_alias_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"([一-龥ぁ-んァ-ヶー・々]{{1,20}}(?:法|令|則))第{}+条",
            NUM_CHAR_CLASS
        ))
        .unwrap()
    })
}

fn table_header_alias_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"読み替え(?:られる|る)([一-龥ぁ-んァ-ヶー・々]{2,30})の規定").unwrap()
    })
}

fn article_core_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(&article_core_pattern()).unwrap())
}

fn junyo_para_tail(p: &str) -> String {
    let n = NUM_CHAR_CLASS;
    format!(
        r"(?:第(?P<{p}_para>{n}+)項(?:から第(?P<{p}_para_end>{n}+)項まで)?(?:第(?P<{p}_item>{n}+(?:の{n}+)*)号(?:から第{n}+(?:の{n}+)*号まで)?|各号)?|第(?P<{p}_item_only>{n}+(?:の{n}+)*)号(?:から第{n}+(?:の{n}+)*号まで)?)?",
        p = p,
        n = n
    )
}

fn subj_token_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let art = article_core_pattern();
        let n = NUM_CHAR_CLASS;
        let abs = format!(
            r"(?P<abs_art>{0})(?:から(?P<abs_end_art>{0})まで|から(?P<abs_end_rel>前条|次条)まで|{1})",
            art,
            junyo_para_tail("aa")
        );
        let rel_art = format!(
            r"(?P<rel_art>前条|次条|同条|前{0}+条|次{0}+条|前各条){1}",
            n,
            junyo_para_tail("ra")
        );
        let rel_para = format!(
            r"(?P<rel_para>前項|次項|同項|前{0}+項|前各項)(?:第(?P<rp_item>{0}+(?:の{0}+)*)号|各号)?",
            n
        );
        let loc_para = format!(
            r"第(?P<loc_para>{0}+)項(?:から第(?P<loc_para_end>{0}+)項まで)?(?:第(?P<loc_item>{0}+(?:の{0}+)*)号|各号)?",
            n
        );
        Regex::new(&format!("{}|{}|{}|{}", abs, rel_art, rel_para, loc_para)).unwrap()
    })
}

fn clause_intro_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:場合においては|場合には|ときは|においては|については|に関しては|に対しては|ただし|但し|ほか|なお|かつ)[、,]",
        )
        .unwrap()
    })
}

fn domain_sep_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:について|につき|において|に)[、,]").unwrap())
}

fn ha_comma_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"は[、,]").unwrap())
}

fn wo_junyo_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"を(?:それぞれ)?準用").unwrap())
}

fn excl_tekiyo_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:適用しないものとし|適用せず|ものとし)[、,]").unwrap())
}

fn okeru_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:における|についての)").unwrap())
}

fn followup_zenkou_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:[0-9０-９]+[　\s]+)?前項(?:の場合において|の規定により準用する)")
            .unwrap()
    })
}

fn scope_intro_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:この場合において|前項の場合において|前各項の場合において|の規定の適用については|の適用については|を適用する場合においては|と|並びに|及び|ほか)[、,]",
        )
        .unwrap()
    })
}

fn scope_leading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:この場合において|前項の場合において)[、,]?").unwrap())
}

fn scope_to_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^と[、,]?").unwrap())
}

fn inline_toaru_mid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^とあるのは[、,]?\s*").unwrap())
}

fn inline_to_tail_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^と[、,]?").unwrap())
}

fn scope_general_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:これらの規定|当該規定|各規定|準用する規定|前項の規定|前各項の規定|同項の規定)(?:（[^（）]*）)?$",
        )
        .unwrap()
    })
}

fn scope_paren_strip_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"（[^（）]*）").unwrap())
}

fn scope_adnominal_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^.*?(?:の規定により読み替えて適用する|により読み替えて適用する|において準用する)")
            .unwrap()
    })
}

fn scope_art_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let art = article_core_pattern();
        let n = NUM_CHAR_CLASS;
        Regex::new(&format!(
            r"(?P<art>{art}|同条|前条|次条)(?:(?P<range>から(?:{art}|前条)まで)|(?P<tail>(?:第{n}+項(?:から第{n}+項まで)?|第{n}+(?:の{n}+)*号(?:から第{n}+(?:の{n}+)*号まで)?|各号列記以外の部分|本文|ただし書|但書|前段|後段|見出し|及び|並びに|、)*))?",
            art = art,
            n = n
        ))
        .unwrap()
    })
}

fn scope_range_end_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(r"から({}|前条)まで", article_core_pattern())).unwrap()
    })
}

fn scope_para_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"第(?P<p1>{0}+)項(?:から第(?P<p2>{0}+)項まで)?",
            NUM_CHAR_CLASS
        ))
        .unwrap()
    })
}

fn scope_rel_para_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"(?P<rp>同項|前項|前{}+項|前各項)",
            NUM_CHAR_CLASS
        ))
        .unwrap()
    })
}

fn scope_item_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let n = NUM_CHAR_CLASS;
        Regex::new(&format!(
            r"第(?P<i1>{n}+(?:の{n}+)*)号(?:から第(?P<i2>{n}+(?:の{n}+)*)号まで)?",
            n = n
        ))
        .unwrap()
    })
}

// ---------------------------------------------------------------------------
// Internal Data Structures
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct JunyoTarget {
    target_law: String,
    target_law_title: String,
    target_file: String,
    target_paras: Vec<i32>, // empty = whole article
    target_item: Option<String>,
}

#[derive(Debug, Clone)]
struct ParsedRule {
    old_text: String,
    new_text: String,
    scope_note: Option<String>,
    scope_files: Option<HashSet<String>>,
    scope_paras: Option<HashSet<i32>>,
    scope_items: Option<HashSet<String>>,
    scope_chapeau_only: bool,
    scope_is_general: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BodyLineKind {
    Paragraph,
    Item,
    Subitem,
    Table,
}

#[derive(Debug, Clone)]
struct TargetBodyLine {
    para_num: Option<i32>,
    effective_para_num: Option<i32>,
    item_num: Option<String>,
    kind: BodyLineKind,
    text: String,
}

// ---------------------------------------------------------------------------
// Low-Level Text / Paren / Quote Scanners (UTF-8 Byte Safe)
// ---------------------------------------------------------------------------

fn strip_parens_and_quotes_top(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut p_depth = 0usize;
    let mut q_depth = 0usize;
    for ch in text.chars() {
        if ch == '（' {
            p_depth += 1;
        } else if ch == '）' {
            p_depth = p_depth.saturating_sub(1);
        } else if ch == '「' {
            q_depth += 1;
        } else if ch == '」' {
            q_depth = q_depth.saturating_sub(1);
        } else if p_depth == 0 && q_depth == 0 {
            out.push(ch);
        }
    }
    out
}

fn split_sentences_top_level(text: &str) -> Vec<&str> {
    let mut sentences: Vec<&str> = Vec::new();
    let mut p_depth = 0usize;
    let mut q_depth = 0usize;
    let mut start = 0usize;
    for (b_idx, ch) in text.char_indices() {
        if ch == '（' {
            p_depth += 1;
        } else if ch == '）' {
            p_depth = p_depth.saturating_sub(1);
        } else if ch == '「' {
            q_depth += 1;
        } else if ch == '」' {
            q_depth = q_depth.saturating_sub(1);
        } else if ch == '。' && p_depth == 0 && q_depth == 0 {
            let end = b_idx + ch.len_utf8();
            let sent = &text[start..end];
            if !sent.trim().is_empty() {
                sentences.push(sent);
            }
            start = end;
        }
    }
    if start < text.len() {
        let tail = &text[start..];
        if !tail.trim().is_empty() {
            sentences.push(tail);
        }
    }
    sentences
}

fn paren_and_quote_depths_bytes(text: &str) -> (Vec<usize>, Vec<usize>) {
    let mut p_depths = vec![0usize; text.len() + 1];
    let mut q_depths = vec![0usize; text.len() + 1];
    let mut pd = 0usize;
    let mut qd = 0usize;
    for (b, ch) in text.char_indices() {
        if ch == '（' {
            p_depths[b] = pd;
            q_depths[b] = qd;
            pd += 1;
        } else if ch == '）' {
            pd = pd.saturating_sub(1);
            p_depths[b] = pd;
            q_depths[b] = qd;
        } else if ch == '「' {
            p_depths[b] = pd;
            q_depths[b] = qd;
            qd += 1;
        } else if ch == '」' {
            qd = qd.saturating_sub(1);
            p_depths[b] = pd;
            q_depths[b] = qd;
        } else {
            p_depths[b] = pd;
            q_depths[b] = qd;
        }
    }
    p_depths[text.len()] = pd;
    q_depths[text.len()] = qd;
    (p_depths, q_depths)
}

fn scan_balanced_paren_end(text: &str, start_b: usize) -> usize {
    if start_b >= text.len() || !text[start_b..].starts_with('（') {
        return start_b;
    }
    let mut depth = 0usize;
    for (rel_b, ch) in text[start_b..].char_indices() {
        if ch == '（' {
            depth += 1;
        } else if ch == '）' {
            depth -= 1;
            if depth == 0 {
                return start_b + rel_b + ch.len_utf8();
            }
        }
    }
    start_b
}

/// Given `text[open_b..]` starts with `'「'`, return `(close_end_exclusive_b, inner_str)`
/// supporting nested `「...」`.
fn scan_balanced_quote(text: &str, open_b: usize) -> Option<(usize, &str)> {
    if open_b >= text.len() || !text[open_b..].starts_with('「') {
        return None;
    }
    let mut depth = 0usize;
    for (rel_b, ch) in text[open_b..].char_indices() {
        if ch == '「' {
            depth += 1;
        } else if ch == '」' {
            depth -= 1;
            if depth == 0 {
                let inner_start = open_b + '「'.len_utf8();
                let inner_end = open_b + rel_b;
                return Some((inner_end + ch.len_utf8(), &text[inner_start..inner_end]));
            }
        }
    }
    None
}

fn is_operative_junyo_sentence(sent: &str) -> bool {
    if !sent.contains("準用") {
        return false;
    }
    let top = strip_parens_and_quotes_top(sent);
    operative_junyo_end_re().is_match(&top)
}

fn is_yomikae_sentence(sent: &str) -> bool {
    if sent.contains("とあるのは")
        && (sent.contains("読み替え") || sent.contains("とする") || sent.contains("として"))
    {
        return true;
    }
    if sent.contains("次の表")
        && (sent.contains("読み替え")
            || sent.contains("読替え")
            || sent.contains("中欄")
            || sent.contains("下欄"))
    {
        return true;
    }
    false
}

fn is_yomikae_tekiyo_sentence(sent: &str) -> bool {
    yomikae_tekiyo_re().is_match(sent) && is_yomikae_sentence(sent)
}

fn strip_clause_intro(clause: &str) -> String {
    let trimmed = clause.trim_start();
    let s = leading_struct_prefix_re().replace(trimmed, "");
    let s_ref = s.as_ref();
    let (p_depths, q_depths) = paren_and_quote_depths_bytes(s_ref);
    let mut cut = 0usize;
    for m in clause_intro_re().find_iter(s_ref) {
        if p_depths[m.start()] == 0 && q_depths[m.start()] == 0 {
            cut = m.end();
        }
    }
    s_ref[cut..].trim().to_string()
}

fn trim_source_clause(text: &str, max_chars: usize) -> String {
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
    if cleaned.chars().count() > max_chars {
        let trunc: String = cleaned.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", trunc.trim_end())
    } else {
        cleaned
    }
}

// ---------------------------------------------------------------------------
// Extracting Subject Clauses from Operative 準用 / 読替え適用 Sentences
// ---------------------------------------------------------------------------

fn find_top_level_kitei_markers(sent: &str, suffix_re: &Regex) -> Vec<(usize, usize)> {
    let (p_depths, q_depths) = paren_and_quote_depths_bytes(sent);
    let mut results = Vec::new();
    let kitei = "の規定";
    let mut pos = 0usize;
    while pos < sent.len() {
        let Some(rel) = sent[pos..].find(kitei) else {
            break;
        };
        let idx = pos + rel;
        if p_depths[idx] == 0 && q_depths[idx] == 0 {
            let mut after = idx + kitei.len();
            while after < sent.len() && sent[after..].starts_with('（') {
                let end_p = scan_balanced_paren_end(sent, after);
                if end_p > after {
                    after = end_p;
                } else {
                    break;
                }
            }
            if let Some(sm) = suffix_re.find(&sent[after..]) {
                let end_pos = after + sm.end();
                results.push((idx, end_pos));
                pos = end_pos;
                continue;
            }
        }
        pos = idx + kitei.len();
    }
    results
}

fn extract_junyo_subject_clauses(sent: &str) -> Vec<String> {
    static HA_SUFFIX_RE: OnceLock<Regex> = OnceLock::new();
    let ha_re = HA_SUFFIX_RE.get_or_init(|| Regex::new(r"^は[、,]?").unwrap());

    // Form A: `<SUBJECT>の規定（...）は、<DOMAIN>について（これを）準用する`
    let ha_markers = find_top_level_kitei_markers(sent, ha_re);
    if !ha_markers.is_empty() {
        let mut clauses = Vec::new();
        let (p_depths, q_depths) = paren_and_quote_depths_bytes(sent);
        let mut prev_end = 0usize;
        for (idx, &(m_start, m_end)) in ha_markers.iter().enumerate() {
            let raw_sub = if idx == 0 {
                strip_clause_intro(&sent[prev_end..m_start])
            } else {
                let between = &sent[prev_end..m_start];
                let mut cut = 0usize;
                for dm in domain_sep_re().find_iter(between) {
                    let abs_pos = prev_end + dm.start();
                    if p_depths[abs_pos] == 0 && q_depths[abs_pos] == 0 {
                        cut = dm.end();
                    }
                }
                between[cut..].trim().to_string()
            };
            if !raw_sub.is_empty() {
                clauses.push(raw_sub);
            }
            prev_end = m_end;
        }
        if !clauses.is_empty() {
            return clauses;
        }
    }

    // Form B: `<COND>ときは、<SUBJECT>の規定（...）を（それぞれ）準用する`
    static WO_SUFFIX_RE: OnceLock<Regex> = OnceLock::new();
    let wo_re =
        WO_SUFFIX_RE.get_or_init(|| Regex::new(r"^を(?:それぞれ|すべて)?(?:これを)?準用").unwrap());
    let wo_markers = find_top_level_kitei_markers(sent, wo_re);
    if !wo_markers.is_empty() {
        let mut clauses = Vec::new();
        let mut prev_end = 0usize;
        for &(m_start, m_end) in &wo_markers {
            let mut raw_sub = strip_clause_intro(&sent[prev_end..m_start]);
            let (p_d, q_d) = paren_and_quote_depths_bytes(&raw_sub);
            let mut last_wa: Option<usize> = None;
            for wm in ha_comma_re().find_iter(&raw_sub) {
                if p_d[wm.start()] == 0 && q_d[wm.start()] == 0 {
                    last_wa = Some(wm.end());
                }
            }
            if let Some(cut) = last_wa {
                raw_sub = raw_sub[cut..].trim().to_string();
            }
            if !raw_sub.is_empty() {
                clauses.push(raw_sub);
            }
            prev_end = m_end;
        }
        if !clauses.is_empty() {
            return clauses;
        }
    }

    // Form C: Shorthand without `の規定`
    let (p_depths, q_depths) = paren_and_quote_depths_bytes(sent);
    if let Some(m_wo) = wo_junyo_re().find(sent) {
        if p_depths[m_wo.start()] == 0 && q_depths[m_wo.start()] == 0 {
            let mut sub = strip_clause_intro(&sent[..m_wo.start()]);
            let (p_d, q_d) = paren_and_quote_depths_bytes(&sub);
            let mut last_wa: Option<usize> = None;
            for wm in ha_comma_re().find_iter(&sub) {
                if p_d[wm.start()] == 0 && q_d[wm.start()] == 0 {
                    last_wa = Some(wm.end());
                }
            }
            if let Some(cut) = last_wa {
                sub = sub[cut..].trim().to_string();
            }
            if !sub.is_empty() {
                return vec![sub];
            }
        }
    }

    for wm in ha_comma_re().find_iter(sent) {
        if p_depths[wm.start()] == 0 && q_depths[wm.start()] == 0 {
            let sub = strip_clause_intro(&sent[..wm.start()]);
            if !sub.is_empty() {
                return vec![sub];
            }
            break;
        }
    }

    Vec::new()
}

fn extract_tekiyo_subject_clauses(sent: &str) -> Vec<String> {
    let (p_depths, q_depths) = paren_and_quote_depths_bytes(sent);
    let Some(m) = yomikae_tekiyo_re().find(sent) else {
        return Vec::new();
    };
    if p_depths[m.start()] != 0 || q_depths[m.start()] != 0 {
        return Vec::new();
    }
    let mut before_raw = &sent[..m.start()];
    let (p_b, q_b) = paren_and_quote_depths_bytes(before_raw);
    let mut excl_cut = 0usize;
    for em in excl_tekiyo_re().find_iter(before_raw) {
        if p_b[em.start()] == 0 && q_b[em.start()] == 0 {
            excl_cut = em.end();
        }
    }
    if excl_cut > 0 {
        before_raw = &before_raw[excl_cut..];
    }

    let mut before = strip_clause_intro(before_raw);
    let (p_d, q_d) = paren_and_quote_depths_bytes(&before);
    let mut cut = 0usize;
    for sep in okeru_re().find_iter(&before) {
        if p_d[sep.start()] == 0 && q_d[sep.start()] == 0 {
            cut = sep.end();
        }
    }
    if cut > 0 {
        let tail = before[cut..].trim();
        if tail.starts_with("同項") || tail.starts_with("同条") {
            let head_part = &before[..cut];
            if tail.starts_with("同項") {
                if let Some(pm) = scope_para_re().find_iter(head_part).last() {
                    return vec![pm.as_str().to_string()];
                }
            }
            if tail.starts_with("同条") {
                if let Some(am) = article_core_re().find_iter(head_part).last() {
                    return vec![am.as_str().to_string()];
                }
            }
        }
        before = tail.to_string();
    }

    if before.is_empty() {
        Vec::new()
    } else {
        vec![before]
    }
}

// ---------------------------------------------------------------------------
// Target Reference Resolution (Chain-Preserving & Range-Expanding)
// ---------------------------------------------------------------------------

fn expand_article_range(
    start_file: &str,
    end_file: &str,
    dir_idx: Option<&LawDirIndex>,
    preferred_files: Option<&HashSet<String>>,
    cap: usize,
) -> Vec<String> {
    if start_file == end_file {
        return vec![start_file.to_string()];
    }

    let mut candidates: Vec<String> = Vec::new();
    if let Some(idx) = dir_idx {
        if !idx.ordered_main_files.is_empty() {
            if let (Some(i_s), Some(i_e)) = (
                idx.main_file_index(start_file),
                idx.main_file_index(end_file),
            ) {
                if i_s <= i_e {
                    candidates = idx.ordered_main_files[i_s..=i_e].to_vec();
                }
            }
        }
    }

    if candidates.is_empty() {
        if let (Some((s_key, is_suppl)), Some((e_key, _))) = (
            filename_to_article_key(start_file),
            filename_to_article_key(end_file),
        ) {
            let s_parts: Vec<i64> = s_key.split('-').filter_map(|x| x.parse().ok()).collect();
            let e_parts: Vec<i64> = e_key.split('-').filter_map(|x| x.parse().ok()).collect();
            let pad_w = dir_idx.map(|d| d.pad_width).unwrap_or(3);
            if s_parts.len() == 1 && e_parts.len() == 1 && s_parts[0] <= e_parts[0] {
                let max_end = e_parts[0].min(s_parts[0] + (cap as i64) * 3);
                for num in s_parts[0]..=max_end {
                    let key = num.to_string();
                    let fn_str = dir_idx
                        .and_then(|d| d.resolve_key(&key, is_suppl, None))
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| article_key_to_default_filename(&key, is_suppl, pad_w));
                    candidates.push(fn_str);
                }
            } else if s_parts.len() == 2
                && e_parts.len() == 2
                && s_parts[0] == e_parts[0]
                && s_parts[1] <= e_parts[1]
            {
                let max_end = e_parts[1].min(s_parts[1] + (cap as i64) * 3);
                for sub in s_parts[1]..=max_end {
                    let key = format!("{}-{}", s_parts[0], sub);
                    let fn_str = dir_idx
                        .and_then(|d| d.resolve_key(&key, is_suppl, None))
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| article_key_to_default_filename(&key, is_suppl, pad_w));
                    candidates.push(fn_str);
                }
            }
        }
    }

    if candidates.is_empty() {
        return vec![start_file.to_string(), end_file.to_string()];
    }

    if candidates.len() <= cap {
        return candidates;
    }

    if let Some(pref) = preferred_files {
        if !pref.is_empty() {
            let mut chosen: HashSet<&str> = HashSet::new();
            for fn_str in &candidates {
                if pref.contains(fn_str) && chosen.len() < cap {
                    chosen.insert(fn_str.as_str());
                }
            }
            for fn_str in &candidates {
                if chosen.len() >= cap {
                    break;
                }
                chosen.insert(fn_str.as_str());
            }
            return candidates
                .iter()
                .filter(|f| chosen.contains(f.as_str()))
                .cloned()
                .collect();
        }
    }

    candidates.truncate(cap);
    candidates
}

fn resolve_law_file(
    target_law: &str,
    article_key: &str,
    is_suppl: bool,
    cat_idx: &LawCatalogIndex,
    current_law: &str,
    current_file: &str,
) -> (Option<String>, bool) {
    if let Some(dir_idx) = cat_idx.get_dir_index(target_law) {
        let cf = if target_law == current_law {
            Some(current_file)
        } else {
            None
        };
        if let Some(hit) = dir_idx.resolve_key(article_key, is_suppl, cf) {
            return (Some(hit.to_string()), true);
        }
        return (
            Some(article_key_to_default_filename(
                article_key,
                is_suppl,
                dir_idx.pad_width,
            )),
            false,
        );
    }
    let fallback = article_key_to_default_filename(article_key, is_suppl, 3);
    let ok = target_law == current_law && fallback == current_file;
    (Some(fallback), ok)
}

fn resolve_relative_art_file(
    offset: isize,
    current_law: &str,
    current_file: &str,
    cat_idx: &LawCatalogIndex,
) -> Option<String> {
    if let Some(dir_idx) = cat_idx.get_dir_index(current_law) {
        if let Some(hit) = dir_idx.relative_file(current_file, offset) {
            return Some(hit.to_string());
        }
    }
    let (key, is_suppl) = filename_to_article_key(current_file)?;
    let parts: Vec<i64> = key.split('-').filter_map(|p| p.parse().ok()).collect();
    if parts.is_empty() {
        return None;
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
        return Some(article_key_to_default_filename(&new_key, is_suppl, 3));
    }
    let new_main = parts[0] + offset as i64;
    if new_main <= 0 {
        return None;
    }
    Some(article_key_to_default_filename(
        &new_main.to_string(),
        is_suppl,
        3,
    ))
}

fn detect_preceding_law_in_clause(
    clause: &str,
    art_byte_start: usize,
    cat_idx: &LawCatalogIndex,
    alias_trie: Option<&ReverseTrie>,
    last_cross_law: Option<&str>,
    min_byte_start: usize,
) -> Option<(String, String)> {
    if art_byte_start <= min_byte_start {
        return None;
    }

    // 1. `同法` immediately preceding
    let doho_len = "同法".len();
    if art_byte_start >= min_byte_start + doho_len
        && &clause[art_byte_start - doho_len..art_byte_start] == "同法"
    {
        if let Some(lcl) = last_cross_law {
            let title = cat_idx.get_title(lcl).filter(|t| !t.is_empty()).unwrap_or(lcl);
            return Some((lcl.to_string(), title.to_string()));
        }
    }

    // 2. Law parenthetical ending right at `art_byte_start`
    if clause[min_byte_start..art_byte_start].ends_with('）') {
        let mut depth = 0usize;
        let mut open_idx: Option<usize> = None;
        for (b_pos, ch) in clause[min_byte_start..art_byte_start].char_indices().rev() {
            let abs_b = min_byte_start + b_pos;
            if ch == '）' {
                depth += 1;
            } else if ch == '（' {
                depth -= 1;
                if depth == 0 {
                    open_idx = Some(abs_b);
                    break;
                }
            }
        }
        if let Some(oi) = open_idx {
            let inner = &clause[oi + '（'.len_utf8()..art_byte_start - '）'.len_utf8()];
            if let Some(ln) = law_num_re().find(inner) {
                if let Some(lp) = cat_idx.lookup_law_num(ln.as_str()) {
                    let title = cat_idx.get_title(lp).filter(|t| !t.is_empty()).unwrap_or(lp);
                    return Some((lp.to_string(), title.to_string()));
                }
            }
            if pure_law_alias_paren_re().is_match(inner.trim()) {
                if let Some((tm_s, tm_str, lp)) =
                    cat_idx.reverse_trie.longest_match_ending_at(clause, oi)
                {
                    if tm_s >= min_byte_start && check_title_boundary(clause, tm_s, tm_str, false) {
                        let title = cat_idx
                            .get_title(lp)
                            .filter(|t| !t.is_empty())
                            .unwrap_or(tm_str);
                        return Some((lp.to_string(), title.to_string()));
                    }
                }
            }
            if let Some((tm_s, tm_str, lp)) =
                cat_idx.reverse_trie.longest_match_ending_at(clause, oi)
            {
                if tm_s >= min_byte_start && check_title_boundary(clause, tm_s, tm_str, false) {
                    let title = cat_idx
                        .get_title(lp)
                        .filter(|t| !t.is_empty())
                        .unwrap_or(tm_str);
                    return Some((lp.to_string(), title.to_string()));
                }
            }
        }
    }

    let mut best: Option<(usize, String, String)> = None;

    // 3. Law alias trie
    if let Some(at) = alias_trie {
        if let Some((am_s, am_str, lp)) = at.longest_match_ending_at(clause, art_byte_start) {
            if am_s >= min_byte_start && check_title_boundary(clause, am_s, am_str, true) {
                let title = cat_idx
                    .get_title(lp)
                    .filter(|t| !t.is_empty())
                    .unwrap_or(am_str);
                best = Some((am_s, lp.to_string(), title.to_string()));
            }
        }
    }

    // 4. Full catalog title trie
    if let Some((cm_s, cm_str, lp)) =
        cat_idx
            .reverse_trie
            .longest_match_ending_at(clause, art_byte_start)
    {
        if cm_s >= min_byte_start && check_title_boundary(clause, cm_s, cm_str, false) {
            let take = match &best {
                None => true,
                Some((bs, _, _)) => (art_byte_start - cm_s) > (art_byte_start - *bs),
            };
            if take {
                let title = cat_idx
                    .get_title(lp)
                    .filter(|t| !t.is_empty())
                    .unwrap_or(cm_str);
                best = Some((cm_s, lp.to_string(), title.to_string()));
            }
        }
    }

    best.map(|(_, lp, title)| (lp, title))
}

fn parse_para_list(p1_str: Option<&str>, p2_str: Option<&str>) -> Vec<i32> {
    let Some(s1) = p1_str else {
        return Vec::new();
    };
    let Some(p1) = kanji_to_int(s1) else {
        return Vec::new();
    };
    if p1 <= 0 {
        return Vec::new();
    }
    if let Some(s2) = p2_str {
        if let Some(p2) = kanji_to_int(s2) {
            if p2 >= p1 {
                let end = p2.min(p1 + 30);
                return (p1..=end).map(|v| v as i32).collect();
            }
        }
    }
    vec![p1 as i32]
}

fn merge_targets(raw_targets: Vec<JunyoTarget>) -> Vec<JunyoTarget> {
    let mut merged: Vec<JunyoTarget> = Vec::new();
    let mut by_key: HashMap<(String, String), usize> = HashMap::new();

    for t in raw_targets {
        let key = (t.target_law.clone(), t.target_file.clone());
        if let Some(&idx) = by_key.get(&key) {
            let existing = &mut merged[idx];
            if existing.target_paras.is_empty() || t.target_paras.is_empty() {
                existing.target_paras.clear();
            } else {
                let mut set: HashSet<i32> = existing.target_paras.iter().copied().collect();
                set.extend(t.target_paras);
                let mut v: Vec<i32> = set.into_iter().collect();
                v.sort_unstable();
                existing.target_paras = v;
            }
            if existing.target_item != t.target_item {
                existing.target_item = None;
            }
        } else {
            let mut paras = t.target_paras;
            paras.sort_unstable();
            paras.dedup();
            by_key.insert(key, merged.len());
            merged.push(JunyoTarget {
                target_law: t.target_law,
                target_law_title: t.target_law_title,
                target_file: t.target_file,
                target_paras: paras,
                target_item: t.target_item,
            });
        }
    }
    merged
}

#[allow(clippy::too_many_arguments)]
fn parse_targets_from_clauses(
    clauses: &[String],
    current_law: &str,
    current_law_title: &str,
    current_file: &str,
    current_para: Option<i32>,
    cat_idx: &LawCatalogIndex,
    alias_trie: Option<&ReverseTrie>,
    preferred_files: Option<&HashSet<String>>,
) -> Vec<JunyoTarget> {
    let mut raw_targets: Vec<JunyoTarget> = Vec::new();

    let mut last_law = current_law.to_string();
    let mut last_law_title = current_law_title.to_string();
    let mut last_file: Option<String> = None;
    let mut last_cross_law: Option<String> = None;

    for clause in clauses {
        let (p_depths, q_depths) = paren_and_quote_depths_bytes(clause);
        let mut prev_tok_end = 0usize;
        let mut chain_law: Option<String> = None;
        let mut chain_law_title: Option<String> = None;
        let mut chain_file: Option<String> = None;
        let mut chain_end: Option<usize> = None;

        for m in subj_token_re().captures_iter(clause) {
            let full = m.get(0).unwrap();
            let s_idx = full.start();
            let e_idx = full.end();
            if p_depths[s_idx] != 0 || q_depths[s_idx] != 0 {
                continue;
            }

            let mut is_chained = false;
            if let Some(ce) = chain_end {
                if s_idx >= ce {
                    let between = &clause[ce..s_idx];
                    if let Some(stripped_b) = strip_balanced_parens(between) {
                        if junyo_conj_re().is_match(stripped_b.trim()) {
                            is_chained = true;
                        }
                    }
                }
            }

            // ---- Case 1: Absolute article ----
            if let Some(abs_m) = m.name("abs_art") {
                let Some((art_key, is_suppl)) = parse_article_num_to_key(abs_m.as_str()) else {
                    continue;
                };

                let law_hit = detect_preceding_law_in_clause(
                    clause,
                    s_idx,
                    cat_idx,
                    alias_trie,
                    last_cross_law.as_deref(),
                    prev_tok_end,
                );
                let (t_law, t_title) = if let Some((tl, tt)) = law_hit {
                    (tl, tt)
                } else if is_chained
                    && chain_law
                        .as_deref()
                        .map(|l| l != current_law)
                        .unwrap_or(false)
                {
                    let cl = chain_law.clone().unwrap();
                    let ct = chain_law_title
                        .clone()
                        .or_else(|| cat_idx.get_title(&cl).map(|s| s.to_string()))
                        .unwrap_or_else(|| cl.clone());
                    (cl, ct)
                } else {
                    (current_law.to_string(), current_law_title.to_string())
                };

                if t_law != current_law {
                    last_cross_law = Some(t_law.clone());
                }

                let (Some(start_file), _) =
                    resolve_law_file(&t_law, &art_key, is_suppl, cat_idx, current_law, current_file)
                else {
                    continue;
                };

                let end_art_str = m.name("abs_end_art").map(|x| x.as_str());
                let end_rel_str = m.name("abs_end_rel").map(|x| x.as_str());
                if end_art_str.is_some() || end_rel_str.is_some() {
                    let mut end_file: Option<String> = None;
                    if let Some(eas) = end_art_str {
                        if let Some((ek, es)) = parse_article_num_to_key(eas) {
                            end_file = resolve_law_file(
                                &t_law,
                                &ek,
                                es,
                                cat_idx,
                                current_law,
                                current_file,
                            )
                            .0;
                        }
                    } else if end_rel_str == Some("前条") {
                        end_file = resolve_relative_art_file(-1, &t_law, current_file, cat_idx);
                    } else if end_rel_str == Some("次条") {
                        end_file = resolve_relative_art_file(1, &t_law, current_file, cat_idx);
                    }

                    let dir_idx = cat_idx.get_dir_index(&t_law);
                    let range_files = if let Some(ref ef) = end_file {
                        expand_article_range(
                            &start_file,
                            ef,
                            dir_idx.as_deref(),
                            preferred_files,
                            MAX_RANGE_ARTICLES,
                        )
                    } else {
                        vec![start_file.clone()]
                    };
                    let last_rf = range_files.last().cloned().unwrap_or(start_file);
                    for rf in range_files {
                        raw_targets.push(JunyoTarget {
                            target_law: t_law.clone(),
                            target_law_title: t_title.clone(),
                            target_file: rf,
                            target_paras: Vec::new(),
                            target_item: None,
                        });
                    }
                    last_law = t_law.clone();
                    last_law_title = t_title.clone();
                    last_file = Some(last_rf.clone());
                    chain_law = Some(t_law);
                    chain_law_title = Some(t_title);
                    chain_file = Some(last_rf);
                    chain_end = Some(e_idx);
                } else {
                    let paras = parse_para_list(
                        m.name("aa_para").map(|x| x.as_str()),
                        m.name("aa_para_end").map(|x| x.as_str()),
                    );
                    let item_num = m
                        .name("aa_item")
                        .or_else(|| m.name("aa_item_only"))
                        .map(|x| x.as_str().to_string());
                    raw_targets.push(JunyoTarget {
                        target_law: t_law.clone(),
                        target_law_title: t_title.clone(),
                        target_file: start_file.clone(),
                        target_paras: paras,
                        target_item: item_num,
                    });
                    last_law = t_law.clone();
                    last_law_title = t_title.clone();
                    last_file = Some(start_file.clone());
                    chain_law = Some(t_law);
                    chain_law_title = Some(t_title);
                    chain_file = Some(start_file);
                    chain_end = Some(e_idx);
                }
                prev_tok_end = e_idx;
            }
            // ---- Case 2: Relative article ----
            else if let Some(rel_m) = m.name("rel_art") {
                let rel = rel_m.as_str();
                let paras = parse_para_list(
                    m.name("ra_para").map(|x| x.as_str()),
                    m.name("ra_para_end").map(|x| x.as_str()),
                );
                let item_num = m
                    .name("ra_item")
                    .or_else(|| m.name("ra_item_only"))
                    .map(|x| x.as_str().to_string());

                if rel == "同条" {
                    if let Some(ref lf) = last_file {
                        raw_targets.push(JunyoTarget {
                            target_law: last_law.clone(),
                            target_law_title: last_law_title.clone(),
                            target_file: lf.clone(),
                            target_paras: paras,
                            target_item: item_num,
                        });
                        chain_law = Some(last_law.clone());
                        chain_law_title = Some(last_law_title.clone());
                        chain_file = Some(lf.clone());
                        chain_end = Some(e_idx);
                    }
                } else if rel == "前条" || rel == "前各条" {
                    if let Some(tf) =
                        resolve_relative_art_file(-1, current_law, current_file, cat_idx)
                    {
                        raw_targets.push(JunyoTarget {
                            target_law: current_law.to_string(),
                            target_law_title: current_law_title.to_string(),
                            target_file: tf.clone(),
                            target_paras: paras,
                            target_item: if rel == "前条" { item_num } else { None },
                        });
                        last_law = current_law.to_string();
                        last_law_title = current_law_title.to_string();
                        last_file = Some(tf.clone());
                        chain_law = Some(current_law.to_string());
                        chain_law_title = Some(current_law_title.to_string());
                        chain_file = Some(tf);
                        chain_end = Some(e_idx);
                    }
                } else if rel == "次条" {
                    if let Some(tf) =
                        resolve_relative_art_file(1, current_law, current_file, cat_idx)
                    {
                        raw_targets.push(JunyoTarget {
                            target_law: current_law.to_string(),
                            target_law_title: current_law_title.to_string(),
                            target_file: tf.clone(),
                            target_paras: paras,
                            target_item: item_num,
                        });
                        last_law = current_law.to_string();
                        last_law_title = current_law_title.to_string();
                        last_file = Some(tf.clone());
                        chain_law = Some(current_law.to_string());
                        chain_law_title = Some(current_law_title.to_string());
                        chain_file = Some(tf);
                        chain_end = Some(e_idx);
                    }
                } else if let Some(mid) = rel.strip_prefix('前').and_then(|s| s.strip_suffix('条'))
                {
                    let n_arts = (kanji_to_int(mid).unwrap_or(1) as usize).min(MAX_RANGE_ARTICLES);
                    let mut added: Vec<String> = Vec::new();
                    for off in -(n_arts as isize)..0isize {
                        if let Some(tf) =
                            resolve_relative_art_file(off, current_law, current_file, cat_idx)
                        {
                            added.push(tf.clone());
                            raw_targets.push(JunyoTarget {
                                target_law: current_law.to_string(),
                                target_law_title: current_law_title.to_string(),
                                target_file: tf,
                                target_paras: paras.clone(),
                                target_item: None,
                            });
                        }
                    }
                    if let Some(last_tf) = added.last().cloned() {
                        last_law = current_law.to_string();
                        last_law_title = current_law_title.to_string();
                        last_file = Some(last_tf.clone());
                        chain_law = Some(current_law.to_string());
                        chain_law_title = Some(current_law_title.to_string());
                        chain_file = Some(last_tf);
                        chain_end = Some(e_idx);
                    }
                }
                prev_tok_end = e_idx;
            }
            // ---- Case 3: Relative paragraph ----
            else if let Some(rp_m) = m.name("rel_para") {
                let rp = rp_m.as_str();
                let item_num = m.name("rp_item").map(|x| x.as_str().to_string());
                let mut paras: Vec<i32> = Vec::new();
                if rp == "前項" {
                    if let Some(cp) = current_para {
                        if cp > 1 {
                            paras.push(cp - 1);
                        }
                    }
                } else if rp == "次項" {
                    if let Some(cp) = current_para {
                        paras.push(cp + 1);
                    }
                } else if rp == "前各項" {
                    if let Some(cp) = current_para {
                        if cp > 1 {
                            paras = (1..cp).collect();
                        }
                    }
                } else if rp == "同項" {
                    // no-op
                } else if let Some(mid) = rp.strip_prefix('前').and_then(|s| s.strip_suffix('項'))
                {
                    let n_p = kanji_to_int(mid).unwrap_or(1) as i32;
                    if let Some(cp) = current_para {
                        if cp > 1 {
                            let start_p = (cp - n_p).max(1);
                            paras = (start_p..cp).collect();
                        }
                    }
                }

                if !paras.is_empty() {
                    raw_targets.push(JunyoTarget {
                        target_law: current_law.to_string(),
                        target_law_title: current_law_title.to_string(),
                        target_file: current_file.to_string(),
                        target_paras: paras,
                        target_item: item_num,
                    });
                    last_law = current_law.to_string();
                    last_law_title = current_law_title.to_string();
                    last_file = Some(current_file.to_string());
                    chain_law = Some(current_law.to_string());
                    chain_law_title = Some(current_law_title.to_string());
                    chain_file = Some(current_file.to_string());
                    chain_end = Some(e_idx);
                }
                prev_tok_end = e_idx;
            }
            // ---- Case 4: Local/chained paragraph ----
            else if let Some(lp_m) = m.name("loc_para") {
                let paras = parse_para_list(
                    Some(lp_m.as_str()),
                    m.name("loc_para_end").map(|x| x.as_str()),
                );
                let item_num = m.name("loc_item").map(|x| x.as_str().to_string());
                if paras.is_empty() {
                    continue;
                }
                let (t_law, t_title, t_file) =
                    if is_chained && chain_file.is_some() && chain_law.is_some() {
                        let cl = chain_law.clone().unwrap();
                        let ct = chain_law_title
                            .clone()
                            .or_else(|| cat_idx.get_title(&cl).map(|s| s.to_string()))
                            .unwrap_or_else(|| cl.clone());
                        (cl, ct, chain_file.clone().unwrap())
                    } else {
                        (
                            current_law.to_string(),
                            current_law_title.to_string(),
                            current_file.to_string(),
                        )
                    };
                raw_targets.push(JunyoTarget {
                    target_law: t_law.clone(),
                    target_law_title: t_title.clone(),
                    target_file: t_file.clone(),
                    target_paras: paras,
                    target_item: item_num,
                });
                last_law = t_law.clone();
                last_law_title = t_title.clone();
                last_file = Some(t_file.clone());
                chain_law = Some(t_law);
                chain_law_title = Some(t_title);
                chain_file = Some(t_file);
                chain_end = Some(e_idx);
                prev_tok_end = e_idx;
            }
        }
    }

    merge_targets(raw_targets)
}

// ---------------------------------------------------------------------------
// Substitution (読替え) Rule Extraction — Inline & Pipe Table
// ---------------------------------------------------------------------------

fn clean_scope_note(prefix: &str) -> Option<String> {
    let (p_depths, q_depths) = paren_and_quote_depths_bytes(prefix);
    let mut naka_idx: Option<usize> = None;
    for (b, ch) in prefix.char_indices().rev() {
        if ch == '中' && p_depths[b] == 0 && q_depths[b] == 0 {
            naka_idx = Some(b);
            break;
        }
    }
    let ni = naka_idx?;
    let mut cand = prefix[..ni].trim().to_string();
    let (p_d, q_d) = paren_and_quote_depths_bytes(&cand);
    let mut cut = 0usize;
    for m in scope_intro_re().find_iter(&cand) {
        if p_d[m.start()] == 0 && q_d[m.start()] == 0 {
            cut = m.end();
        }
    }
    if cut > 0 {
        cand = cand[cut..].trim().to_string();
    }
    cand = cand.trim_matches(&['、', ',', '　', ' '][..]).to_string();
    cand = scope_leading_re().replace(&cand, "").trim().to_string();
    cand = scope_to_re().replace(&cand, "").trim().to_string();
    if cand.is_empty() {
        None
    } else {
        Some(cand)
    }
}

fn parse_inline_yomikae_rules(text: &str) -> Vec<ParsedRule> {
    if !text.contains("とあるのは") || !text.contains('「') {
        return Vec::new();
    }

    let mut rules: Vec<ParsedRule> = Vec::new();
    let n = text.len();
    let mut pos = 0usize;
    let mut last_rule_end = 0usize;
    let mut active_scope: Option<String> = None;

    while pos < n {
        let Some(rel_q) = text[pos..].find('「') else {
            break;
        };
        let q_start = pos + rel_q;
        let Some((old_end, old_text)) = scan_balanced_quote(text, q_start) else {
            pos = q_start + '「'.len_utf8();
            continue;
        };

        let Some(m_mid) = inline_toaru_mid_re().find(&text[old_end..]) else {
            pos = old_end;
            continue;
        };

        let new_q_start = old_end + m_mid.end();
        if new_q_start >= n || !text[new_q_start..].starts_with('「') {
            pos = new_q_start;
            continue;
        }

        let Some((new_end, new_text)) = scan_balanced_quote(text, new_q_start) else {
            pos = new_q_start + '「'.len_utf8();
            continue;
        };

        let prefix = &text[last_rule_end..q_start];
        if let Some(ns) = clean_scope_note(prefix) {
            active_scope = Some(ns);
        }

        if !old_text.is_empty() {
            rules.push(ParsedRule {
                old_text: old_text.to_string(),
                new_text: new_text.to_string(),
                scope_note: active_scope.clone(),
                scope_files: None,
                scope_paras: None,
                scope_items: None,
                scope_chapeau_only: false,
                scope_is_general: false,
            });
        }

        let tail_advance = inline_to_tail_re()
            .find(&text[new_end..])
            .map(|m| m.end())
            .unwrap_or(0);
        last_rule_end = new_end + tail_advance;
        pos = last_rule_end;
    }

    rules
}

fn split_pipe_cells(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if let Some(rest) = s.strip_prefix('|') {
        s = rest;
    }
    if let Some(rest) = s.strip_suffix('|') {
        s = rest;
    }
    s.split('|').map(|c| c.trim().to_string()).collect()
}

fn parse_yomikae_table_rules(table_lines: &[String], intro_hint: bool) -> Vec<ParsedRule> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for raw in table_lines {
        let s = raw.trim();
        if !s.starts_with('|') || md_table_sep_re().is_match(s) {
            continue;
        }
        let cells = split_pipe_cells(s);
        if cells.len() >= 2 {
            rows.push(cells);
        }
    }
    if rows.len() < 2 {
        return Vec::new();
    }

    let header = &rows[0];
    let header_joined: String = header.concat();
    let has_yomikae_header = header_joined.contains("読み替えられる")
        || header_joined.contains("読み替える字句")
        || header_joined.contains("読み替える語句")
        || header_joined.contains("読替えられる")
        || (header_joined.contains("中欄") && header_joined.contains("下欄"));
    if !has_yomikae_header && !intro_hint {
        return Vec::new();
    }

    let header_len = header.len();
    let mut old_col: Option<usize> = None;
    let mut new_col: Option<usize> = None;
    let mut scope_col: Option<usize> = None;

    for (idx, cell) in header.iter().enumerate() {
        if idx == 0 && (cell.contains("規定") || cell.contains("条項") || cell.contains("上欄")) {
            scope_col = Some(0);
        } else if cell.contains("読み替えられる")
            || cell.contains("読替えられる")
            || cell.contains("中欄")
        {
            if old_col.is_none() {
                old_col = Some(idx);
            }
        } else if (cell.contains("読み替える字句")
            || cell.contains("読み替える語句")
            || cell.contains("読み替える")
            || cell.contains("下欄"))
            && new_col.is_none()
        {
            new_col = Some(idx);
        }
    }

    let (mut scope_col, old_col, new_col) = match (old_col, new_col) {
        (Some(oc), Some(nc)) => (scope_col, oc, nc),
        _ => {
            if header_len == 2 {
                (None, 0, 1)
            } else if header_len >= 3 {
                (Some(0), 1, 2)
            } else {
                return Vec::new();
            }
        }
    };

    if scope_col.is_none() && old_col >= 1 {
        scope_col = Some(0);
    }

    let mut rules: Vec<ParsedRule> = Vec::new();
    let mut last_scope: Option<String> = None;

    for cells in &rows[1..] {
        let mut row_scope: Option<String> = None;
        let old_val: &str;
        let new_val: &str;

        if let Some(sc) = scope_col {
            if cells.len() >= header_len {
                let cand_scope = cells[sc].trim();
                if !cand_scope.is_empty() {
                    last_scope = Some(cand_scope.to_string());
                }
                row_scope = last_scope.clone();
                old_val = cells[old_col].trim();
                new_val = cells[new_col].trim();
            } else if cells.len() == header_len - 1 && old_col >= 1 {
                // e-Gov XML->MD rowspan quirk: col 0 omitted when spanning from previous row
                row_scope = last_scope.clone();
                old_val = cells[old_col - 1].trim();
                new_val = cells[new_col - 1].trim();
            } else {
                continue;
            }
        } else if cells.len() >= 2 {
            old_val = cells[old_col].trim();
            new_val = cells[new_col].trim();
        } else {
            continue;
        }

        if old_val.is_empty() {
            continue;
        }

        rules.push(ParsedRule {
            old_text: old_val.to_string(),
            new_text: new_val.to_string(),
            scope_note: row_scope,
            scope_files: None,
            scope_paras: None,
            scope_items: None,
            scope_chapeau_only: false,
            scope_is_general: false,
        });
    }

    rules
}

fn extract_table_target_law_from_header(
    table_lines: &[String],
    intro_text: &str,
    cat_idx: &LawCatalogIndex,
    alias_trie: Option<&ReverseTrie>,
) -> Option<String> {
    let mut candidates: Vec<String> = vec![intro_text.to_string()];
    for raw in table_lines {
        let s = raw.trim();
        if s.starts_with('|') && !md_table_sep_re().is_match(s) {
            let cells = split_pipe_cells(s);
            if let Some(first) = cells.into_iter().next() {
                candidates.insert(0, first);
            }
            break;
        }
    }

    for text in &candidates {
        let mut pos = 0usize;
        while let Some(rel) = text[pos..].find("の規定") {
            let idx = pos + rel;
            if let Some(at) = alias_trie {
                if let Some((s_b, matched, lp)) = at.longest_match_ending_at(text, idx) {
                    if check_title_boundary(text, s_b, matched, true) {
                        return Some(lp.to_string());
                    }
                }
            }
            if let Some((s_b, matched, lp)) = cat_idx.reverse_trie.longest_match_ending_at(text, idx)
            {
                if check_title_boundary(text, s_b, matched, false) {
                    return Some(lp.to_string());
                }
            }
            pos = idx + "の規定".len();
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Attaching Structured Scopes to Substitution Rules
// ---------------------------------------------------------------------------

fn extract_hint_files_from_rules(
    rules: &[ParsedRule],
    default_law: &str,
    cat_idx: &LawCatalogIndex,
    current_law: &str,
    current_file: &str,
) -> HashSet<String> {
    let mut hints = HashSet::new();
    for r in rules {
        let Some(ref note) = r.scope_note else {
            continue;
        };
        for am in article_core_re().find_iter(note) {
            if let Some((akey, is_suppl)) = parse_article_num_to_key(am.as_str()) {
                if let (Some(fn_str), _) = resolve_law_file(
                    default_law,
                    &akey,
                    is_suppl,
                    cat_idx,
                    current_law,
                    current_file,
                ) {
                    hints.insert(fn_str);
                }
            }
        }
    }
    hints
}

fn attach_structured_scopes(
    rules: &mut [ParsedRule],
    targets: &[JunyoTarget],
    current_law: &str,
    current_file: &str,
    current_para: Option<i32>,
    cat_idx: &LawCatalogIndex,
) {
    if rules.is_empty() {
        return;
    }

    let mut unique_laws: Vec<String> = Vec::new();
    for t in targets {
        if !unique_laws.contains(&t.target_law) {
            unique_laws.push(t.target_law.clone());
        }
    }
    let default_target_law = if unique_laws.len() == 1 {
        unique_laws[0].as_str()
    } else {
        current_law
    };
    let default_last_file: Option<String> = targets.last().map(|t| t.target_file.clone());
    let default_last_paras: Option<HashSet<i32>> =
        if targets.len() == 1 && !targets[0].target_paras.is_empty() {
            Some(targets[0].target_paras.iter().copied().collect())
        } else {
            None
        };
    let default_last_items: Option<HashSet<String>> = if targets.len() == 1 {
        targets[0]
            .target_item
            .as_ref()
            .map(|it| std::iter::once(it.clone()).collect())
    } else {
        None
    };

    let mut last_scope_files: Option<HashSet<String>> =
        default_last_file.map(|f| std::iter::once(f).collect());
    let mut last_scope_paras: Option<HashSet<i32>> = default_last_paras;
    let mut last_scope_items: Option<HashSet<String>> = default_last_items;

    for r in rules.iter_mut() {
        let note = r.scope_note.as_deref().unwrap_or("").trim();
        if note.is_empty() {
            r.scope_is_general = true;
            continue;
        }

        let core_raw = strip_balanced_parens(note)
            .unwrap_or_else(|| scope_paren_strip_re().replace_all(note, "").into_owned());
        let core_note = scope_adnominal_re().replace(&core_raw, "").trim().to_string();

        if core_note.is_empty() || scope_general_re().is_match(&core_note) {
            r.scope_is_general = true;
            continue;
        }

        if core_note.contains("各号列記以外の部分") {
            r.scope_chapeau_only = true;
        }

        let mut scope_files: HashSet<String> = HashSet::new();
        let mut found_art_mention = false;
        let mut per_art_paras: HashSet<i32> = HashSet::new();
        let mut multi_art_mixed = false;

        let art_matches: Vec<_> = scope_art_re().captures_iter(&core_note).collect();
        if !art_matches.is_empty() {
            found_art_mention = true;
            for am in &art_matches {
                let art_tok = am.name("art").map(|m| m.as_str()).unwrap_or("");
                if art_tok == "同条" {
                    if let Some(ref lsf) = last_scope_files {
                        scope_files.extend(lsf.iter().cloned());
                    }
                } else if art_tok == "前条" {
                    if let Some(rf) =
                        resolve_relative_art_file(-1, current_law, current_file, cat_idx)
                    {
                        scope_files.insert(rf);
                    }
                } else if art_tok == "次条" {
                    if let Some(rf) =
                        resolve_relative_art_file(1, current_law, current_file, cat_idx)
                    {
                        scope_files.insert(rf);
                    }
                } else if let Some((akey, is_suppl)) = parse_article_num_to_key(art_tok) {
                    let mut matched_file: Option<String> = None;
                    let search_laws: Vec<&str> = if unique_laws.is_empty() {
                        vec![default_target_law]
                    } else {
                        unique_laws.iter().map(|s| s.as_str()).collect()
                    };
                    for cand_law in search_laws {
                        let (fn_opt, ok) = resolve_law_file(
                            cand_law,
                            &akey,
                            is_suppl,
                            cat_idx,
                            current_law,
                            current_file,
                        );
                        if let Some(fn_s) = fn_opt {
                            if ok || targets.iter().any(|t| t.target_file == fn_s) {
                                matched_file = Some(fn_s);
                                break;
                            }
                        }
                    }
                    if matched_file.is_none() {
                        matched_file = resolve_law_file(
                            default_target_law,
                            &akey,
                            is_suppl,
                            cat_idx,
                            current_law,
                            current_file,
                        )
                        .0;
                    }
                    if let Some(mf) = matched_file {
                        scope_files.insert(mf.clone());
                        if let Some(range_m) = am.name("range") {
                            if let Some(rm) = scope_range_end_re().captures(range_m.as_str()) {
                                let end_tok = rm.get(1).map(|m| m.as_str()).unwrap_or("");
                                let end_fn = if end_tok == "前条" {
                                    resolve_relative_art_file(
                                        -1,
                                        current_law,
                                        current_file,
                                        cat_idx,
                                    )
                                } else {
                                    parse_article_num_to_key(end_tok).and_then(|(ek, es)| {
                                        resolve_law_file(
                                            default_target_law,
                                            &ek,
                                            es,
                                            cat_idx,
                                            current_law,
                                            current_file,
                                        )
                                        .0
                                    })
                                };
                                if let Some(ef) = end_fn {
                                    let dir_idx = cat_idx.get_dir_index(default_target_law);
                                    for rf in expand_article_range(
                                        &mf,
                                        &ef,
                                        dir_idx.as_deref(),
                                        None,
                                        15,
                                    ) {
                                        scope_files.insert(rf);
                                    }
                                }
                            }
                        }
                    }
                }

                let tail = am.name("tail").map(|m| m.as_str()).unwrap_or("");
                let mut tail_paras: HashSet<i32> = HashSet::new();
                for pm in scope_para_re().captures_iter(tail) {
                    tail_paras.extend(parse_para_list(
                        pm.name("p1").map(|x| x.as_str()),
                        pm.name("p2").map(|x| x.as_str()),
                    ));
                }
                if !tail_paras.is_empty() {
                    per_art_paras.extend(tail_paras);
                } else if art_matches.len() > 1 {
                    multi_art_mixed = true;
                }
            }
        }

        let mut scope_paras: HashSet<i32> = HashSet::new();
        if found_art_mention {
            if !per_art_paras.is_empty() && !multi_art_mixed {
                scope_paras = per_art_paras;
            }
        } else {
            for pm in scope_para_re().captures_iter(&core_note) {
                scope_paras.extend(parse_para_list(
                    pm.name("p1").map(|x| x.as_str()),
                    pm.name("p2").map(|x| x.as_str()),
                ));
            }
            if scope_paras.is_empty() {
                if let Some(rpm) = scope_rel_para_re().captures(&core_note) {
                    let rp = rpm.name("rp").map(|m| m.as_str()).unwrap_or("");
                    if rp == "同項" {
                        if let Some(ref lsp) = last_scope_paras {
                            scope_paras.extend(lsp.iter().copied());
                        }
                        if scope_files.is_empty() {
                            if let Some(ref lsf) = last_scope_files {
                                scope_files.extend(lsf.iter().cloned());
                            }
                        }
                    } else if rp == "前項" {
                        if let Some(cp) = current_para {
                            if cp > 1 {
                                scope_paras.insert(cp - 1);
                            }
                        }
                    } else if rp == "前各項" {
                        if let Some(cp) = current_para {
                            if cp > 1 {
                                scope_paras.extend(1..cp);
                            }
                        }
                    } else if let Some(mid) =
                        rp.strip_prefix('前').and_then(|s| s.strip_suffix('項'))
                    {
                        let n_p = kanji_to_int(mid).unwrap_or(1) as i32;
                        if let Some(cp) = current_para {
                            if cp > 1 {
                                scope_paras.extend((cp - n_p).max(1)..cp);
                            }
                        }
                    }
                }
            }
        }

        let mut scope_items: HashSet<String> = HashSet::new();
        for im in scope_item_re().captures_iter(&core_note) {
            if let Some(i1_m) = im.name("i1") {
                let i1 = i1_m.as_str();
                if let Some(i2_m) = im.name("i2") {
                    let i2 = i2_m.as_str();
                    if let (Some(n1), Some(n2)) = (kanji_to_int(i1), kanji_to_int(i2)) {
                        if n1 <= n2 && n2 <= n1 + 30 {
                            for k in n1..=n2 {
                                scope_items.insert(int_to_kanji(k));
                            }
                        } else {
                            scope_items.insert(i1.to_string());
                            scope_items.insert(i2.to_string());
                        }
                    } else {
                        scope_items.insert(i1.to_string());
                        scope_items.insert(i2.to_string());
                    }
                } else {
                    scope_items.insert(i1.to_string());
                }
            }
        }
        if scope_items.is_empty() && core_note.contains("同号") {
            if let Some(ref lsi) = last_scope_items {
                scope_items.extend(lsi.iter().cloned());
            }
            if scope_files.is_empty() {
                if let Some(ref lsf) = last_scope_files {
                    scope_files.extend(lsf.iter().cloned());
                }
            }
            if scope_paras.is_empty() {
                if let Some(ref lsp) = last_scope_paras {
                    scope_paras.extend(lsp.iter().copied());
                }
            }
        }

        r.scope_files = if scope_files.is_empty() {
            None
        } else {
            Some(scope_files)
        };
        r.scope_paras = if scope_paras.is_empty() {
            None
        } else {
            Some(scope_paras)
        };
        r.scope_items = if scope_items.is_empty() {
            None
        } else {
            Some(scope_items)
        };

        if let Some(ref sf) = r.scope_files {
            last_scope_files = Some(sf.clone());
            last_scope_paras = r.scope_paras.clone();
            last_scope_items = r.scope_items.clone();
        } else if let Some(ref sp) = r.scope_paras {
            last_scope_paras = Some(sp.clone());
            last_scope_items = r.scope_items.clone();
        } else if let Some(ref si) = r.scope_items {
            last_scope_items = Some(si.clone());
        }
    }
}

// ---------------------------------------------------------------------------
// Target Body Line Extraction & Non-Recursive Substitution Engine
// ---------------------------------------------------------------------------

fn extract_target_body_lines(
    raw_markdown: &str,
    target_file: &str,
    target_paras: &[i32],
) -> (String, String, Vec<TargetBodyLine>) {
    let (article_num, caption, structs, _valid_paras) =
        parse_markdown_structure(raw_markdown, target_file);
    let allowed_paras: Option<HashSet<i32>> = if target_paras.is_empty() {
        None
    } else {
        Some(target_paras.iter().copied().collect())
    };

    let mut body: Vec<TargetBodyLine> = Vec::new();
    let mut active_item_num: Option<String> = None;

    for st in structs {
        if matches!(st.kind, ParagraphKind::Blank | ParagraphKind::Heading) {
            continue;
        }
        let kind = match st.kind {
            ParagraphKind::Paragraph => {
                if st.text.trim_start().starts_with('|') {
                    BodyLineKind::Table
                } else {
                    active_item_num = None;
                    BodyLineKind::Paragraph
                }
            }
            ParagraphKind::Item => {
                active_item_num = target_item_num_re()
                    .captures(&st.text)
                    .and_then(|c| c.get(1).map(|m| m.as_str().to_string()));
                BodyLineKind::Item
            }
            _ => BodyLineKind::Subitem,
        };

        let eff_para = st.effective_para_num;
        if let Some(ref allowed) = allowed_paras {
            if !eff_para.map(|p| allowed.contains(&p)).unwrap_or(false) {
                continue;
            }
        }

        body.push(TargetBodyLine {
            para_num: if kind == BodyLineKind::Paragraph {
                st.para_num
            } else {
                None
            },
            effective_para_num: eff_para,
            item_num: if matches!(kind, BodyLineKind::Item | BodyLineKind::Subitem) {
                active_item_num.clone()
            } else {
                None
            },
            kind,
            text: st.text,
        });
    }

    (article_num, caption, body)
}

fn rule_matches_line(rule: &ParsedRule, line: &TargetBodyLine) -> bool {
    if let Some(ref sp) = rule.scope_paras {
        if !line
            .effective_para_num
            .map(|p| sp.contains(&p))
            .unwrap_or(false)
        {
            return false;
        }
    }
    if rule.scope_chapeau_only && line.kind != BodyLineKind::Paragraph {
        return false;
    }
    if let Some(ref si) = rule.scope_items {
        if !line
            .item_num
            .as_deref()
            .map(|it| si.contains(it))
            .unwrap_or(false)
        {
            return false;
        }
    }
    true
}

fn apply_substitutions_to_line(
    text: &str,
    indexed_rules: &[(usize, &ParsedRule)],
    applied_counts: &mut [i32],
) -> (String, Vec<JunyoSegment>) {
    if text.is_empty() {
        return (String::new(), Vec::new());
    }
    if indexed_rules.is_empty() {
        return (
            text.to_string(),
            vec![JunyoSegment {
                op: DiffOp::Equal,
                text: text.to_string(),
                rule_index: None,
            }],
        );
    }

    // Sort longest `old_text` (in chars) first; tie-break scoped ahead of general, then rule_idx
    let mut ordered: Vec<(usize, &ParsedRule)> = indexed_rules.to_vec();
    ordered.sort_by_key(|&(idx, r)| {
        (
            Reverse(r.old_text.chars().count()),
            if r.scope_is_general { 1u8 } else { 0u8 },
            idx,
        )
    });

    // (byte_start, byte_end, rule_idx, old_text, new_text)
    let mut accepted: Vec<(usize, usize, usize, &str, &str)> = Vec::new();

    for (rule_idx, rule) in ordered {
        let old = rule.old_text.as_str();
        if old.is_empty() {
            continue;
        }
        let mut search_pos = 0usize;
        while search_pos <= text.len() {
            let Some(rel_idx) = text[search_pos..].find(old) else {
                break;
            };
            let idx = search_pos + rel_idx;
            let end = idx + old.len();
            let overlaps = accepted.iter().any(|&(a_s, a_e, _, _, _)| idx < a_e && end > a_s);
            if !overlaps {
                accepted.push((idx, end, rule_idx, old, rule.new_text.as_str()));
            }
            search_pos = end;
        }
    }

    if accepted.is_empty() {
        return (
            text.to_string(),
            vec![JunyoSegment {
                op: DiffOp::Equal,
                text: text.to_string(),
                rule_index: None,
            }],
        );
    }

    accepted.sort_by_key(|&(s, _, _, _, _)| s);

    let mut segments: Vec<JunyoSegment> = Vec::with_capacity(accepted.len() * 3 + 1);
    let mut expanded = String::with_capacity(text.len() + 32);
    let mut cursor = 0usize;

    for (start, end, rule_idx, old_txt, new_txt) in accepted {
        if start > cursor {
            let eq = &text[cursor..start];
            segments.push(JunyoSegment {
                op: DiffOp::Equal,
                text: eq.to_string(),
                rule_index: None,
            });
            expanded.push_str(eq);
        }
        segments.push(JunyoSegment {
            op: DiffOp::Delete,
            text: old_txt.to_string(),
            rule_index: Some(rule_idx as i32),
        });
        segments.push(JunyoSegment {
            op: DiffOp::Insert,
            text: new_txt.to_string(),
            rule_index: Some(rule_idx as i32),
        });
        expanded.push_str(new_txt);
        applied_counts[rule_idx] += 1;
        cursor = end;
    }

    if cursor < text.len() {
        let tail = &text[cursor..];
        segments.push(JunyoSegment {
            op: DiffOp::Equal,
            text: tail.to_string(),
            rule_index: None,
        });
        expanded.push_str(tail);
    }

    (expanded, segments)
}

fn select_rules_for_target<'a>(rules: &'a [ParsedRule], target: &JunyoTarget) -> Vec<&'a ParsedRule> {
    let target_para_set: Option<HashSet<i32>> = if target.target_paras.is_empty() {
        None
    } else {
        Some(target.target_paras.iter().copied().collect())
    };
    rules
        .iter()
        .filter(|r| {
            if let Some(ref sf) = r.scope_files {
                if !sf.contains(&target.target_file) {
                    return false;
                }
            }
            if let (Some(ref tp), Some(ref sp)) = (&target_para_set, &r.scope_paras) {
                if tp.is_disjoint(sp) {
                    return false;
                }
            }
            true
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Lazy Alias Resolution
// ---------------------------------------------------------------------------

fn resolve_aliases_lazily(
    raw_markdown: &str,
    law_path: &str,
    file_name: &str,
    cat_idx: &LawCatalogIndex,
    explicit_aliases: Option<&HashMap<String, String>>,
) -> Option<ReverseTrie> {
    let (_local_defs, local_raw_aliases) =
        extract_definitions_and_raw_aliases_from_article(raw_markdown, law_path, file_name);
    let mut merged: HashMap<String, String> = if !local_raw_aliases.is_empty() {
        resolve_raw_aliases(&local_raw_aliases, Some(cat_idx))
    } else {
        HashMap::new()
    };

    if let Some(ext) = explicit_aliases {
        for (k, v) in ext {
            merged.entry(k.clone()).or_insert_with(|| v.clone());
        }
        return build_alias_trie(&merged, cat_idx).0;
    }

    let mut needs_law_scan = false;
    for caps in potential_law_alias_re().captures_iter(raw_markdown) {
        let Some(m1) = caps.get(1) else {
            continue;
        };
        let cand = m1.as_str();
        if matches!(
            cand,
            "同法" | "本法" | "この法律" | "当該法律" | "前法" | "旧法" | "新法"
        ) {
            continue;
        }
        if merged.contains_key(cand) || cat_idx.lookup_title(cand).is_some() {
            continue;
        }
        if let Some((cm_s, cm_str, _)) = cat_idx
            .reverse_trie
            .longest_match_ending_at(raw_markdown, m1.end())
        {
            if check_title_boundary(raw_markdown, cm_s, cm_str, false) {
                continue;
            }
        }
        needs_law_scan = true;
        break;
    }

    if !needs_law_scan && raw_markdown.contains("の規定") && raw_markdown.contains('|') {
        for caps in table_header_alias_re().captures_iter(raw_markdown) {
            if let Some(m1) = caps.get(1) {
                let cand = m1.as_str();
                if !merged.contains_key(cand) && cat_idx.lookup_title(cand).is_none() {
                    needs_law_scan = true;
                    break;
                }
            }
        }
    }

    if needs_law_scan {
        if let Some(law_dir) = cat_idx
            .get_entry(law_path)
            .and_then(|e| e.law_dir.as_deref())
        {
            if law_dir.is_dir() {
                let (_defs, law_aliases) =
                    extract_law_definitions_and_aliases(law_dir, law_path, Some(cat_idx));
                for (k, v) in law_aliases {
                    merged.entry(k).or_insert(v);
                }
            }
        }
    }

    build_alias_trie(&merged, cat_idx).0
}

// ---------------------------------------------------------------------------
// Public Helpers & Main Entrypoint
// ---------------------------------------------------------------------------

/// Default disk loader for `analyze_article_junyo` when reading current `main` articles
/// straight from `CatalogEntry::law_dir`.
pub fn load_target_from_catalog(
    catalog: &LawCatalogIndex,
    target_law: &str,
    target_file: &str,
) -> Option<(String, String)> {
    let entry = catalog.get_entry(target_law)?;
    let dir = entry.law_dir.as_deref()?;
    let fp = dir.join(target_file);
    let md = std::fs::read_to_string(&fp).ok()?;
    Some((md, entry.title.clone()))
}

/// Analyze a Japanese statute article for `準用` & `読替え` clauses and return macro expansions.
///
/// `load_target_article(target_law, target_file)` returns `Option<(raw_markdown, law_title)>`,
/// keeping `lawide-parser` decoupled from Git (time-travel) and DB storage.
pub fn analyze_article_junyo<F>(
    raw_markdown: &str,
    law_path: &str,
    file_name: &str,
    catalog: &LawCatalogIndex,
    law_aliases: Option<&HashMap<String, String>>,
    as_of_date: Option<&str>,
    load_target_article: F,
) -> ArticleJunyoResponse
where
    F: Fn(&str, &str) -> Option<(String, String)>,
{
    let (article_num, _caption, structs, _valid_paras) =
        parse_markdown_structure(raw_markdown, file_name);

    let has_signal = raw_markdown.contains("準用")
        || raw_markdown.contains("読み替え")
        || raw_markdown.contains("読替え")
        || (raw_markdown.contains("とあるのは") && raw_markdown.contains("の適用については"));
    if !has_signal {
        return ArticleJunyoResponse {
            law_path: law_path.to_string(),
            file: file_name.to_string(),
            article_num,
            as_of_date: as_of_date.map(|s| s.to_string()),
            count: 0,
            expansions: Vec::new(),
        };
    }

    let current_law_title = catalog
        .get_title(law_path)
        .filter(|t| !t.is_empty())
        .unwrap_or(law_path);
    let alias_trie = resolve_aliases_lazily(raw_markdown, law_path, file_name, catalog, law_aliases);

    // Pre-group consecutive pipe-table lines attached to each struct index
    // (`data/japan-law` puts blank lines between table rows!)
    let mut attached_tables: HashMap<usize, Vec<String>> = HashMap::new();
    let mut owner_idx: Option<usize> = None;
    for (idx, st) in structs.iter().enumerate() {
        if st.kind == ParagraphKind::Blank {
            continue;
        }
        if st.text.trim_start().starts_with('|') {
            if let Some(oi) = owner_idx {
                attached_tables.entry(oi).or_default().push(st.text.clone());
            }
        } else if matches!(
            st.kind,
            ParagraphKind::Paragraph | ParagraphKind::Item | ParagraphKind::Subitem
        ) {
            owner_idx = Some(idx);
        } else {
            owner_idx = None;
        }
    }

    let prose_indices: Vec<usize> = structs
        .iter()
        .enumerate()
        .filter_map(|(i, st)| {
            if matches!(
                st.kind,
                ParagraphKind::Paragraph | ParagraphKind::Item | ParagraphKind::Subitem
            ) && !st.text.trim_start().starts_with('|')
            {
                Some(i)
            } else {
                None
            }
        })
        .collect();

    let mut next_prose_map: HashMap<usize, usize> = HashMap::new();
    for pair in prose_indices.windows(2) {
        next_prose_map.insert(pair[0], pair[1]);
    }

    let mut expansions: Vec<JunyoExpansion> = Vec::new();
    let mut consumed_yomikae_indices: HashSet<usize> = HashSet::new();
    let mut exp_seq: usize = 0;

    for idx in prose_indices {
        if consumed_yomikae_indices.contains(&idx) {
            continue;
        }
        let st = &structs[idx];
        let line_text = &st.text;
        if !line_text.contains("準用")
            && !line_text.contains("読み替え")
            && !line_text.contains("読替え")
            && !line_text.contains("とあるのは")
        {
            continue;
        }

        let sentences = split_sentences_top_level(line_text);
        let table_lines = attached_tables.get(&idx).cloned().unwrap_or_default();
        let mut s_idx = 0usize;

        while s_idx < sentences.len() {
            let sent = sentences[s_idx];
            let is_junyo = is_operative_junyo_sentence(sent);
            let is_tekiyo = !is_junyo && is_yomikae_tekiyo_sentence(sent);
            if !is_junyo && !is_tekiyo {
                s_idx += 1;
                continue;
            }

            let mut yomikae_texts: Vec<String> = Vec::new();
            let mut clause_parts: Vec<String> = vec![sent.to_string()];
            let mut extra_table_lines: Vec<String> = table_lines.clone();

            if is_yomikae_sentence(sent) {
                yomikae_texts.push(sent.to_string());
            }

            let mut next_s_idx = s_idx + 1;
            while next_s_idx < sentences.len() {
                let cand_sent = sentences[next_s_idx];
                if is_operative_junyo_sentence(cand_sent) {
                    break;
                }
                if is_yomikae_sentence(cand_sent) {
                    yomikae_texts.push(cand_sent.to_string());
                    clause_parts.push(cand_sent.to_string());
                    next_s_idx += 1;
                } else {
                    break;
                }
            }

            // Check next paragraph for standalone follow-up `前項の場合において...読み替える`
            if is_junyo && yomikae_texts.is_empty() && next_s_idx == sentences.len() {
                if let Some(&nxt_p) = next_prose_map.get(&idx) {
                    if !consumed_yomikae_indices.contains(&nxt_p) {
                        let nxt_text = &structs[nxt_p].text;
                        if !is_operative_junyo_sentence(nxt_text)
                            && followup_zenkou_re().is_match(nxt_text.trim())
                            && is_yomikae_sentence(nxt_text)
                        {
                            yomikae_texts.push(nxt_text.clone());
                            if let Some(tbl) = attached_tables.get(&nxt_p) {
                                extra_table_lines.extend(tbl.iter().cloned());
                            }
                            consumed_yomikae_indices.insert(nxt_p);
                        }
                    }
                }
            }

            // Parse substitution rules (inline + pipe table)
            let mut parsed_rules: Vec<ParsedRule> = Vec::new();
            for yt in &yomikae_texts {
                parsed_rules.extend(parse_inline_yomikae_rules(yt));
            }
            if !extra_table_lines.is_empty() {
                let joined_intro = format!("{}{}", clause_parts.concat(), yomikae_texts.concat());
                let has_table_intro = yomikae_table_intro_re().is_match(&joined_intro);
                parsed_rules.extend(parse_yomikae_table_rules(
                    &extra_table_lines,
                    has_table_intro,
                ));
            }

            let subj_clauses = if is_junyo {
                extract_junyo_subject_clauses(sent)
            } else {
                extract_tekiyo_subject_clauses(sent)
            };

            let table_law_hint = if !extra_table_lines.is_empty() {
                extract_table_target_law_from_header(
                    &extra_table_lines,
                    &clause_parts.concat(),
                    catalog,
                    alias_trie.as_ref(),
                )
            } else {
                None
            };
            let hint_law = table_law_hint.as_deref().unwrap_or(law_path);
            let hint_files =
                extract_hint_files_from_rules(&parsed_rules, hint_law, catalog, law_path, file_name);

            let mut targets = parse_targets_from_clauses(
                &subj_clauses,
                law_path,
                current_law_title,
                file_name,
                st.effective_para_num,
                catalog,
                alias_trie.as_ref(),
                Some(&hint_files),
            );

            // Special case: `読替え適用` with a `読替え表` whose targets are in col 0 of the table
            if targets.is_empty()
                && is_tekiyo
                && !parsed_rules.is_empty()
                && !extra_table_lines.is_empty()
            {
                let tbl_law = table_law_hint.as_deref().unwrap_or(law_path);
                let tbl_law_title = catalog
                    .get_title(tbl_law)
                    .filter(|t| !t.is_empty())
                    .unwrap_or(tbl_law);
                let mut tbl_targets: Vec<JunyoTarget> = Vec::new();
                for r in &parsed_rules {
                    let Some(ref note) = r.scope_note else {
                        continue;
                    };
                    let scope_clean = scope_adnominal_re().replace(note, "").trim().to_string();
                    for am in article_core_re().find_iter(&scope_clean) {
                        let Some((akey, is_suppl)) = parse_article_num_to_key(am.as_str()) else {
                            continue;
                        };
                        let (tf_opt, ok) = resolve_law_file(
                            tbl_law,
                            &akey,
                            is_suppl,
                            catalog,
                            law_path,
                            file_name,
                        );
                        if let (Some(tf), true) = (tf_opt, ok) {
                            let mut paras: Vec<i32> = Vec::new();
                            for pm in scope_para_re().captures_iter(&scope_clean) {
                                paras.extend(parse_para_list(
                                    pm.name("p1").map(|x| x.as_str()),
                                    pm.name("p2").map(|x| x.as_str()),
                                ));
                            }
                            tbl_targets.push(JunyoTarget {
                                target_law: tbl_law.to_string(),
                                target_law_title: tbl_law_title.to_string(),
                                target_file: tf,
                                target_paras: paras,
                                target_item: None,
                            });
                        }
                    }
                }
                targets = merge_targets(tbl_targets);
            }

            if !targets.is_empty() {
                // Cap total targets per single clause while prioritizing substituted articles
                if targets.len() > MAX_TARGETS_PER_CLAUSE {
                    let scoped_hints = extract_hint_files_from_rules(
                        &parsed_rules,
                        &targets[0].target_law,
                        catalog,
                        law_path,
                        file_name,
                    );
                    let mut kept_idx: HashSet<usize> = HashSet::new();
                    for (t_i, t) in targets.iter().enumerate() {
                        if scoped_hints.contains(&t.target_file)
                            && kept_idx.len() < MAX_TARGETS_PER_CLAUSE
                        {
                            kept_idx.insert(t_i);
                        }
                    }
                    for t_i in 0..targets.len() {
                        if kept_idx.len() >= MAX_TARGETS_PER_CLAUSE {
                            break;
                        }
                        kept_idx.insert(t_i);
                    }
                    targets = targets
                        .into_iter()
                        .enumerate()
                        .filter(|(i, _)| kept_idx.contains(i))
                        .map(|(_, t)| t)
                        .collect();
                }

                attach_structured_scopes(
                    &mut parsed_rules,
                    &targets,
                    law_path,
                    file_name,
                    st.effective_para_num,
                    catalog,
                );

                let source_clause = clause_parts.concat();
                for target in &targets {
                    exp_seq += 1;

                    let loaded: Option<(String, String)> = if target.target_law == law_path
                        && target.target_file == file_name
                    {
                        Some((raw_markdown.to_string(), target.target_law_title.clone()))
                    } else {
                        load_target_article(&target.target_law, &target.target_file)
                    };

                    let Some((target_md, loaded_title)) = loaded else {
                        continue;
                    };
                    if target_md.is_empty() {
                        continue;
                    }

                    let (target_art_num, target_caption, body_lines) = extract_target_body_lines(
                        &target_md,
                        &target.target_file,
                        &target.target_paras,
                    );
                    if body_lines.is_empty() {
                        continue;
                    }

                    let target_rules = select_rules_for_target(&parsed_rules, target);
                    let mut applied_counts = vec![0i32; target_rules.len()];

                    let mut expanded_paragraphs: Vec<JunyoExpandedParagraph> =
                        Vec::with_capacity(body_lines.len());
                    let mut orig_texts: Vec<String> = Vec::with_capacity(body_lines.len());
                    let mut exp_texts: Vec<String> = Vec::with_capacity(body_lines.len());

                    for bl in &body_lines {
                        let line_rules: Vec<(usize, &ParsedRule)> = target_rules
                            .iter()
                            .enumerate()
                            .filter(|(_, r)| rule_matches_line(r, bl))
                            .map(|(i, &r)| (i, r))
                            .collect();
                        let (exp_line, segments) =
                            apply_substitutions_to_line(&bl.text, &line_rules, &mut applied_counts);
                        expanded_paragraphs.push(JunyoExpandedParagraph {
                            para_num: bl.para_num,
                            original_text: bl.text.clone(),
                            expanded_text: exp_line.clone(),
                            segments,
                        });
                        orig_texts.push(bl.text.clone());
                        exp_texts.push(exp_line);
                    }

                    let original_full = orig_texts.join("\n");
                    let expanded_full = exp_texts.join("\n");

                    let nested_note = if target.target_law != law_path
                        || target.target_file != file_name
                    {
                        if original_full.contains("準用")
                            && nested_junyo_re()
                                .is_match(&strip_parens_and_quotes_top(&original_full))
                        {
                            Some(format!(
                                "参照先条文（{}）にもさらに準用規定が含まれています",
                                target_art_num
                            ))
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    let sub_models: Vec<JunyoSubstitution> = target_rules
                        .iter()
                        .enumerate()
                        .map(|(i, r)| JunyoSubstitution {
                            old_text: r.old_text.clone(),
                            new_text: r.new_text.clone(),
                            scope_note: r.scope_note.clone(),
                            applied_count: applied_counts[i],
                        })
                        .collect();

                    let resolved_title = if !loaded_title.is_empty() {
                        loaded_title
                    } else if !target.target_law_title.is_empty() {
                        target.target_law_title.clone()
                    } else {
                        target.target_law.clone()
                    };

                    expansions.push(JunyoExpansion {
                        id: format!("junyo-L{}-{}", st.line_no, exp_seq),
                        source_line_no: st.line_no,
                        source_para_num: st.effective_para_num,
                        source_clause: trim_source_clause(&source_clause, 260),
                        target_law: target.target_law.clone(),
                        target_law_title: resolved_title,
                        target_file: target.target_file.clone(),
                        target_article_num: target_art_num,
                        target_caption: if target_caption.is_empty() {
                            None
                        } else {
                            Some(target_caption)
                        },
                        target_paras: target.target_paras.clone(),
                        substitutions: sub_models,
                        original_text: original_full,
                        expanded_text: expanded_full,
                        expanded_paragraphs,
                        nested_junyo_note: nested_note,
                    });
                }
            }

            s_idx = next_s_idx;
        }
    }

    ArticleJunyoResponse {
        law_path: law_path.to_string(),
        file: file_name.to_string(),
        article_num,
        as_of_date: as_of_date.map(|s| s.to_string()),
        count: expansions.len() as i64,
        expansions,
    }
}
