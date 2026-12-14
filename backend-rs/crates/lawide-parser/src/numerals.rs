//! Bidirectional Japanese statutory numerals, article keys, file layout index,
//! UTF-8 byte <-> Unicode scalar char index mapping, reverse tries, and law catalog index.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use lru::LruCache;
use parking_lot::{Mutex, RwLock};
use regex::Regex;

// ---------------------------------------------------------------------------
// Constants & Compiled Regexes
// ---------------------------------------------------------------------------

pub const NUM_CHAR_CLASS: &str = r"[〇○零一二三四五六七八九十百千万拾壱弐参0-9０-９]";

pub fn law_num_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"(?P<era>明治|大正|昭和|平成|令和)(?P<year>元|{0}+)年(?P<kind>[^\s第（）()「」。、]+?)第(?P<num>{0}+)号",
            NUM_CHAR_CLASS
        ))
        .expect("valid law_num_re")
    })
}

pub fn article_parse_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^(?P<suppl>附則)?第(?P<main>{0}+)条(?P<branches>(?:の{0}+)*)$",
            NUM_CHAR_CLASS
        ))
        .expect("valid article_parse_re")
    })
}

pub fn branch_item_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(r"の({0}+)", NUM_CHAR_CLASS)).expect("valid branch_item_re")
    })
}

pub fn art_filename_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:(?P<prefix>.+)/)?art-(?P<main>\d+)(?P<branches>(?:-\d+)*)\.md$")
            .expect("valid art_filename_re")
    })
}

pub fn art_range_filename_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:(?P<prefix>.+)/)?art-(?P<start_main>\d+)(?P<start_br>(?:-\d+)*)-to-(?P<end_main>\d+)(?P<end_br>(?:-\d+)*)\.md$",
        )
        .expect("valid art_range_filename_re")
    })
}

pub fn generic_law_stopwords() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "法", "令", "律", "則", "法律", "政令", "省令", "府令", "規則", "規程", "条例",
            "命令", "憲法", "本法", "同法", "前法", "旧法", "新法", "他法", "各法", "法令",
            "方法", "違法", "適法", "司法", "立法", "公法", "私法", "条約",
        ]
        .into_iter()
        .collect()
    })
}

pub fn kind_priority(kind: &str) -> u8 {
    match kind {
        "constitution" => 0,
        "act" => 1,
        "cabinet-order" => 2,
        "imperial-order" | "imperial-ordinance" => 3,
        "ministerial-ordinance" => 4,
        "rule" => 5,
        _ => 9,
    }
}

// ---------------------------------------------------------------------------
// Unicode Scalar Char Index Helper (CRITICAL for Frontend Slicing Parity)
// ---------------------------------------------------------------------------

/// Maps UTF-8 byte offsets <-> Unicode scalar `char` indices for a single string.
///
/// Frontend (`AnnotatedText.tsx`, `CaseViewer.tsx`) slices strings by Unicode scalar index
/// (`Array.from(text).slice(start, end)`), so EVERY `RefSpan`, `DefSpan`, and `ParenRange`
/// emitted by `lawide-parser` MUST use `CharMap::byte_to_char`.
#[derive(Debug, Clone)]
pub struct CharMap {
    byte_offsets: Vec<usize>,
}

impl CharMap {
    pub fn new(s: &str) -> Self {
        let mut byte_offsets = Vec::with_capacity(s.len() / 2 + 2);
        for (b, _) in s.char_indices() {
            byte_offsets.push(b);
        }
        byte_offsets.push(s.len());
        Self { byte_offsets }
    }

    #[inline]
    pub fn byte_to_char(&self, byte_idx: usize) -> usize {
        self.byte_offsets
            .binary_search(&byte_idx)
            .unwrap_or_else(|i| i)
    }

    #[inline]
    pub fn char_to_byte(&self, char_idx: usize) -> usize {
        let idx = char_idx.min(self.byte_offsets.len().saturating_sub(1));
        self.byte_offsets[idx]
    }

    #[inline]
    pub fn char_len(&self) -> usize {
        self.byte_offsets.len().saturating_sub(1)
    }
}

/// Convert a UTF-8 byte offset inside `s` to its Unicode scalar `char` index.
#[inline]
pub fn byte_to_char_idx(s: &str, byte_idx: usize) -> usize {
    s[..byte_idx].chars().count()
}

/// Split lines preserving exact parity with Python's `str.splitlines()` for LF/CRLF/CR text.
pub fn split_lines_exact(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return Vec::new();
    }
    let bytes = s.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            lines.push(&s[start..i]);
            i += 1;
            start = i;
        } else if bytes[i] == b'\r' {
            lines.push(&s[start..i]);
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        lines.push(&s[start..]);
    }
    lines
}

// ---------------------------------------------------------------------------
// Numeral & Article Key Conversion
// ---------------------------------------------------------------------------

#[inline]
fn kanji_digit(ch: char) -> Option<i64> {
    match ch {
        '〇' | '○' | '零' => Some(0),
        '一' | '壱' => Some(1),
        '二' | '弐' => Some(2),
        '三' | '参' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        _ => None,
    }
}

#[inline]
fn kanji_small_unit(ch: char) -> Option<i64> {
    match ch {
        '十' | '拾' => Some(10),
        '百' => Some(100),
        '千' => Some(1000),
        _ => None,
    }
}

#[inline]
fn kanji_large_unit(ch: char) -> Option<i64> {
    match ch {
        '万' => Some(10_000),
        '億' => Some(100_000_000),
        _ => None,
    }
}

/// Convert full-width ASCII digits `０`–`９` to half-width `0`–`9`.
pub fn fullwidth_to_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ('０'..='９').contains(&ch) {
            let ascii = ((ch as u32) - ('０' as u32) + ('0' as u32)) as u8 as char;
            out.push(ascii);
        } else {
            out.push(ch);
        }
    }
    out
}

/// Convert Japanese Kanji (or fullwidth/ASCII Arabic) numeral string to `i64`.
///
/// Supports standard statutory numerals (`一`..`九`, `十`, `百`, `千`, `万`, `億`, `〇`),
/// positional digit strings (`七〇九` -> 709, `三九` -> 39), `元` -> 1, and fullwidth/ASCII digits.
pub fn kanji_to_int(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let s = fullwidth_to_ascii(trimmed);
    if s.is_empty() {
        return None;
    }
    if s == "元" {
        return Some(1);
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        return s.parse::<i64>().ok();
    }

    // Purely positional kanji digits (e.g. `七〇九` -> 709, `三九` -> 39)
    if s.chars().all(|ch| kanji_digit(ch).is_some()) {
        let mut val: i64 = 0;
        for ch in s.chars() {
            let d = kanji_digit(ch)?;
            val = val.checked_mul(10)?.checked_add(d)?;
        }
        return Some(val);
    }

    let mut total: i64 = 0;
    let mut section: i64 = 0;
    let mut current_digit: Option<i64> = None;

    for ch in s.chars() {
        if let Some(d) = kanji_digit(ch) {
            current_digit = Some(match current_digit {
                Some(prev) => prev.checked_mul(10)?.checked_add(d)?,
                None => d,
            });
        } else if let Some(unit) = kanji_small_unit(ch) {
            let multiplier = current_digit.unwrap_or(1);
            section = section.checked_add(multiplier.checked_mul(unit)?)?;
            current_digit = None;
        } else if let Some(unit) = kanji_large_unit(ch) {
            if let Some(d) = current_digit {
                section = section.checked_add(d)?;
                current_digit = None;
            }
            if section == 0 {
                section = 1;
            }
            total = total.checked_add(section.checked_mul(unit)?)?;
            section = 0;
        } else if ch.is_ascii_digit() {
            let d = (ch as u8 - b'0') as i64;
            current_digit = Some(match current_digit {
                Some(prev) => prev.checked_mul(10)?.checked_add(d)?,
                None => d,
            });
        } else {
            return None;
        }
    }

    if let Some(d) = current_digit {
        section = section.checked_add(d)?;
    }
    total.checked_add(section)
}

/// Convert a non-negative integer to standard Japanese statutory Kanji numerals.
pub fn int_to_kanji(n: i64) -> String {
    const DIGITS: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    if n <= 0 {
        return "〇".to_string();
    }

    fn under_10000(mut val: i64) -> String {
        let mut out = String::new();
        for (unit_val, unit_ch) in [(1000, '千'), (100, '百'), (10, '十')] {
            let q = val / unit_val;
            val %= unit_val;
            if q > 0 {
                if q > 1 {
                    out.push(DIGITS[q as usize]);
                }
                out.push(unit_ch);
            }
        }
        if val > 0 {
            out.push(DIGITS[val as usize]);
        }
        out
    }

    let mut parts = String::new();
    let oku = n / 100_000_000;
    let rem_oku = n % 100_000_000;
    if oku > 0 {
        parts.push_str(&under_10000(oku));
        parts.push('億');
    }
    let man = rem_oku / 10_000;
    let rem = rem_oku % 10_000;
    if man > 0 {
        parts.push_str(&under_10000(man));
        parts.push('万');
    }
    if rem > 0 {
        parts.push_str(&under_10000(rem));
    }
    parts
}

/// Parse a Japanese article designation (e.g. `第三十九条の二`, `附則第三条`).
/// Returns `(article_key, is_suppl)` where `article_key` is e.g. `"39-2"` or `"3"`.
pub fn parse_article_num_to_key(article_num: &str) -> Option<(String, bool)> {
    let s = article_num.trim();
    let caps = article_parse_re().captures(s)?;
    let main_n = kanji_to_int(caps.name("main")?.as_str())?;
    if main_n <= 0 {
        return None;
    }
    let mut parts = vec![main_n.to_string()];
    if let Some(branches) = caps.name("branches") {
        let br_str = branches.as_str();
        if !br_str.is_empty() {
            for bm in branch_item_re().captures_iter(br_str) {
                let sub_n = kanji_to_int(bm.get(1)?.as_str())?;
                parts.push(sub_n.to_string());
            }
        }
    }
    let is_suppl = caps.name("suppl").is_some();
    Some((parts.join("-"), is_suppl))
}

/// Convert an article key like `"39-2"` -> `"第三十九条の二"`.
pub fn article_key_to_kanji(article_key: &str, is_suppl: bool) -> String {
    let parts: Vec<i64> = article_key
        .split('-')
        .filter_map(|p| {
            if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
                p.parse::<i64>().ok()
            } else {
                None
            }
        })
        .collect();
    if parts.is_empty() {
        return article_key.to_string();
    }
    let mut result = format!("第{}条", int_to_kanji(parts[0]));
    for &sub in &parts[1..] {
        result.push('の');
        result.push_str(&int_to_kanji(sub));
    }
    if is_suppl {
        format!("附則{}", result)
    } else {
        result
    }
}

/// Return a numeric sort key for `"39-2"` -> `vec![39, 2]`.
pub fn article_key_sort_tuple(article_key: &str) -> Vec<i32> {
    article_key
        .split('-')
        .map(|part| {
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                part.parse::<i32>().unwrap_or(0)
            } else {
                0
            }
        })
        .collect()
}

/// Extract `(article_key, is_suppl)` from a filename like `art-039-2.md`,
/// `art-029-to-031.md`, or `suppl/art-003.md`.
pub fn filename_to_article_key(file_name: &str) -> Option<(String, bool)> {
    let norm = normalize_rel_file(file_name);

    if let Some(caps) = art_filename_re().captures(&norm) {
        let main_int: i64 = caps.name("main")?.as_str().parse().ok()?;
        let mut parts = vec![main_int.to_string()];
        if let Some(br) = caps.name("branches") {
            let br_s = br.as_str().trim_start_matches('-');
            if !br_s.is_empty() {
                for seg in br_s.split('-') {
                    if !seg.is_empty() {
                        let v: i64 = seg.parse().ok()?;
                        parts.push(v.to_string());
                    }
                }
            }
        }
        let prefix = caps.name("prefix").map(|m| m.as_str()).unwrap_or("");
        let is_suppl = prefix == "suppl" || prefix.starts_with("suppl/");
        return Some((parts.join("-"), is_suppl));
    }

    if let Some(caps) = art_range_filename_re().captures(&norm) {
        let start_int: i64 = caps.name("start_main")?.as_str().parse().ok()?;
        let mut parts = vec![start_int.to_string()];
        if let Some(br) = caps.name("start_br") {
            let br_s = br.as_str().trim_start_matches('-');
            if !br_s.is_empty() {
                for seg in br_s.split('-') {
                    if !seg.is_empty() {
                        let v: i64 = seg.parse().ok()?;
                        parts.push(v.to_string());
                    }
                }
            }
        }
        let prefix = caps.name("prefix").map(|m| m.as_str()).unwrap_or("");
        let is_suppl = prefix == "suppl" || prefix.starts_with("suppl/");
        return Some((parts.join("-"), is_suppl));
    }

    None
}

/// Format `"39-2"` -> `"art-039-2.md"` (or `"suppl/art-039-2.md"`).
pub fn article_key_to_default_filename(
    article_key: &str,
    is_suppl: bool,
    pad_width: usize,
) -> String {
    let parts: Vec<i64> = article_key
        .split('-')
        .filter_map(|p| {
            if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
                p.parse::<i64>().ok()
            } else {
                None
            }
        })
        .collect();
    if parts.is_empty() {
        return format!("art-{}.md", article_key);
    }
    let main_str = format!("{:0width$}", parts[0], width = pad_width);
    let mut fname = format!("art-{}", main_str);
    for sub in &parts[1..] {
        fname.push('-');
        fname.push_str(&sub.to_string());
    }
    fname.push_str(".md");
    if is_suppl {
        format!("suppl/{}", fname)
    } else {
        fname
    }
}

/// Normalize a Japanese law number to canonical Arabic-digit form for matching.
///
/// Example: `"昭和二十二年法律第四十九号"` and `"昭和22年法律第49号"` both map
/// to `"昭和22年法律第49号"`.
pub fn normalize_law_num(law_num: &str) -> String {
    let no_ws: String = law_num
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let s = fullwidth_to_ascii(&no_ws);
    if let Some(caps) = law_num_re().captures(&s) {
        let era = caps.name("era").map(|m| m.as_str()).unwrap_or("");
        let year = caps.name("year").and_then(|m| kanji_to_int(m.as_str()));
        let kind = caps.name("kind").map(|m| m.as_str()).unwrap_or("");
        let num = caps.name("num").and_then(|m| kanji_to_int(m.as_str()));
        if let (Some(y), Some(n)) = (year, num) {
            return format!("{}{}年{}第{}号", era, y, kind, n);
        }
    }
    s
}

#[inline]
pub(crate) fn normalize_rel_file(file_name: &str) -> String {
    let replaced = file_name.replace('\\', "/");
    replaced
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

// ---------------------------------------------------------------------------
// Law Directory Index (Cached for Sub-Millisecond Lookups)
// ---------------------------------------------------------------------------

/// Pre-indexed article file layout for a single law directory.
#[derive(Debug, Clone)]
pub struct LawDirIndex {
    pub all_files: HashSet<String>,
    pub main_key_to_file: HashMap<String, String>,
    pub suppl_key_to_file: HashMap<String, String>,
    pub suppl_dir_maps: HashMap<String, HashMap<String, String>>,
    pub suppl_original_file: Option<String>,
    pub ordered_main_files: Vec<String>,
    ordered_main_pos: HashMap<String, usize>,
    pub ordered_suppl_groups: HashMap<String, Vec<String>>,
    pub all_suppl_files: Vec<String>,
    pub first_article_file: Option<String>,
    pub pad_width: usize,
}

impl LawDirIndex {
    pub fn build_from_files<I, S>(files: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut norm_files: Vec<String> = files
            .into_iter()
            .map(|f| normalize_rel_file(f.as_ref()))
            .filter(|f| !f.is_empty())
            .collect();
        norm_files.sort();
        norm_files.dedup();

        let all_files: HashSet<String> = norm_files.iter().cloned().collect();
        let mut main_items: Vec<(Vec<i32>, String, String)> = Vec::new();
        let mut main_key_to_file: HashMap<String, String> = HashMap::new();
        let mut suppl_key_to_file: HashMap<String, String> = HashMap::new();
        let mut suppl_dir_items: HashMap<String, Vec<(Vec<i32>, String, String)>> = HashMap::new();
        let mut suppl_dir_maps: HashMap<String, HashMap<String, String>> = HashMap::new();
        let mut all_suppl_files: Vec<String> = Vec::new();
        let mut suppl_original_file: Option<String> = None;
        let mut pad_width: usize = 3;

        for f in &norm_files {
            if f.starts_with("suppl/") && f.ends_with(".md") {
                all_suppl_files.push(f.clone());
                if f == "suppl/original.md" {
                    suppl_original_file = Some(f.clone());
                }
            }

            if let Some(rm) = art_range_filename_re().captures(f) {
                let prefix = rm.name("prefix").map(|m| m.as_str()).unwrap_or("");
                let is_suppl = prefix == "suppl" || prefix.starts_with("suppl/");
                let start_main: i64 = rm
                    .name("start_main")
                    .and_then(|m| m.as_str().parse().ok())
                    .unwrap_or(0);
                let end_main: i64 = rm
                    .name("end_main")
                    .and_then(|m| m.as_str().parse().ok())
                    .unwrap_or(0);
                let start_br = rm.name("start_br").map(|m| m.as_str()).unwrap_or("");
                let end_br = rm.name("end_br").map(|m| m.as_str()).unwrap_or("");

                let start_key = if start_br.is_empty() {
                    start_main.to_string()
                } else {
                    let br_parts: Vec<String> = start_br
                        .trim_start_matches('-')
                        .split('-')
                        .filter(|s| !s.is_empty())
                        .filter_map(|s| s.parse::<i64>().ok().map(|v| v.to_string()))
                        .collect();
                    format!("{}-{}", start_main, br_parts.join("-"))
                };
                let sort_t = article_key_sort_tuple(&start_key);
                if !is_suppl {
                    main_items.push((sort_t, start_key.clone(), f.clone()));
                    if start_br.is_empty()
                        && end_br.is_empty()
                        && end_main > start_main
                        && end_main - start_main <= 50
                    {
                        for k_int in start_main..=end_main {
                            main_key_to_file
                                .entry(k_int.to_string())
                                .or_insert_with(|| f.clone());
                        }
                    } else {
                        main_key_to_file
                            .entry(start_key)
                            .or_insert_with(|| f.clone());
                    }
                } else {
                    let parent = f
                        .rsplit_once('/')
                        .map(|(p, _)| p.to_string())
                        .unwrap_or_else(|| "suppl".to_string());
                    suppl_dir_items.entry(parent.clone()).or_default().push((
                        sort_t,
                        start_key.clone(),
                        f.clone(),
                    ));
                    suppl_dir_maps
                        .entry(parent)
                        .or_default()
                        .entry(start_key.clone())
                        .or_insert_with(|| f.clone());
                    suppl_key_to_file
                        .entry(start_key)
                        .or_insert_with(|| f.clone());
                }
                continue;
            }

            let Some((key, is_suppl)) = filename_to_article_key(f) else {
                continue;
            };
            if let Some(m) = art_filename_re().captures(f) {
                if !is_suppl {
                    let main_digits = m.name("main").map(|x| x.as_str()).unwrap_or("");
                    if main_digits.starts_with('0') {
                        pad_width = pad_width.max(main_digits.len());
                    }
                }
            }
            let sort_t = article_key_sort_tuple(&key);
            if !is_suppl {
                main_key_to_file
                    .entry(key.clone())
                    .or_insert_with(|| f.clone());
                main_items.push((sort_t, key, f.clone()));
            } else {
                let parent = f
                    .rsplit_once('/')
                    .map(|(p, _)| p.to_string())
                    .unwrap_or_else(|| "suppl".to_string());
                suppl_dir_items
                    .entry(parent.clone())
                    .or_default()
                    .push((sort_t, key.clone(), f.clone()));
                suppl_dir_maps
                    .entry(parent)
                    .or_default()
                    .entry(key.clone())
                    .or_insert_with(|| f.clone());
                let replace = match suppl_key_to_file.get(&key) {
                    None => true,
                    Some(prev) => f.matches('/').count() < prev.matches('/').count(),
                };
                if replace {
                    suppl_key_to_file.insert(key, f.clone());
                }
            }
        }

        main_items.sort_by(|a, b| a.0.cmp(&b.0));
        let ordered_main_files: Vec<String> = main_items.into_iter().map(|(_, _, f)| f).collect();
        let ordered_main_pos: HashMap<String, usize> = ordered_main_files
            .iter()
            .enumerate()
            .map(|(i, f)| (f.clone(), i))
            .collect();

        let mut ordered_suppl_groups: HashMap<String, Vec<String>> = HashMap::new();
        for (parent, mut items) in suppl_dir_items {
            items.sort_by(|a, b| a.0.cmp(&b.0));
            ordered_suppl_groups.insert(parent, items.into_iter().map(|(_, _, f)| f).collect());
        }

        let first_article_file = if let Some(first) = ordered_main_files.first() {
            Some(first.clone())
        } else {
            norm_files
                .iter()
                .find(|f| {
                    f.ends_with(".md")
                        && !f.eq_ignore_ascii_case("readme.md")
                        && !f.eq_ignore_ascii_case("toc.md")
                })
                .cloned()
        };

        Self {
            all_files,
            main_key_to_file,
            suppl_key_to_file,
            suppl_dir_maps,
            suppl_original_file,
            ordered_main_files,
            ordered_main_pos,
            ordered_suppl_groups,
            all_suppl_files,
            first_article_file,
            pad_width,
        }
    }

    pub fn from_dir(law_dir: &Path) -> Option<Self> {
        if !law_dir.is_dir() {
            return None;
        }
        let mut found = Vec::new();
        walk_md_files(law_dir, law_dir, &mut found);
        Some(Self::build_from_files(found))
    }

    pub fn resolve_key(
        &self,
        article_key: &str,
        is_suppl: bool,
        current_file: Option<&str>,
    ) -> Option<&str> {
        if is_suppl {
            if let Some(cf) = current_file {
                if let Some((parent, _)) = cf.rsplit_once('/') {
                    if let Some(sub_map) = self.suppl_dir_maps.get(parent) {
                        if let Some(hit) = sub_map.get(article_key) {
                            return Some(hit.as_str());
                        }
                    }
                }
            }
            if let Some(hit) = self.suppl_key_to_file.get(article_key) {
                return Some(hit.as_str());
            }
            return self.suppl_original_file.as_deref();
        }
        self.main_key_to_file.get(article_key).map(|s| s.as_str())
    }

    pub fn relative_file(&self, current_file: &str, offset: isize) -> Option<&str> {
        let norm = normalize_rel_file(current_file);
        if let Some(&idx) = self.ordered_main_pos.get(&norm) {
            let target = idx as isize + offset;
            if target >= 0 && (target as usize) < self.ordered_main_files.len() {
                return Some(self.ordered_main_files[target as usize].as_str());
            }
            return None;
        }
        if let Some((parent, _)) = norm.rsplit_once('/') {
            if let Some(group) = self.ordered_suppl_groups.get(parent) {
                if let Some(idx) = group.iter().position(|f| f == &norm) {
                    let target = idx as isize + offset;
                    if target >= 0 && (target as usize) < group.len() {
                        return Some(group[target as usize].as_str());
                    }
                }
            }
        }
        None
    }

    pub fn main_file_index(&self, file_name: &str) -> Option<usize> {
        self.ordered_main_pos.get(file_name).copied()
    }
}

fn walk_md_files(base: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            walk_md_files(base, &path, out);
        } else if ft.is_file() && name_str.ends_with(".md") {
            if let Ok(rel) = path.strip_prefix(base) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

fn dir_cache() -> &'static Mutex<LruCache<PathBuf, Arc<LawDirIndex>>> {
    static CACHE: OnceLock<Mutex<LruCache<PathBuf, Arc<LawDirIndex>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::new(NonZeroUsize::new(1024).unwrap())))
}

pub fn get_law_dir_index(
    law_dir: Option<&Path>,
    explicit_files: Option<&[String]>,
) -> Option<Arc<LawDirIndex>> {
    if let Some(files) = explicit_files {
        return Some(Arc::new(LawDirIndex::build_from_files(files)));
    }
    let dir = law_dir?;
    {
        let mut cache = dir_cache().lock();
        if let Some(hit) = cache.get(dir) {
            return Some(Arc::clone(hit));
        }
    }
    let idx = Arc::new(LawDirIndex::from_dir(dir)?);
    {
        let mut cache = dir_cache().lock();
        cache.put(dir.to_path_buf(), Arc::clone(&idx));
    }
    Some(idx)
}

pub fn clear_dir_cache() {
    dir_cache().lock().clear();
}

/// Resolve an article key (`"39"`, `"39-2"`) to an exact filename inside `law_dir`
/// or `available_files`, falling back to canonical zero-padded `art-039.md`.
pub fn article_key_to_filename(
    article_key: &str,
    law_dir: Option<&Path>,
    available_files: Option<&[String]>,
    is_suppl: bool,
) -> String {
    if let Some(idx) = get_law_dir_index(law_dir, available_files) {
        if let Some(hit) = idx.resolve_key(article_key, is_suppl, None) {
            return hit.to_string();
        }
        return article_key_to_default_filename(article_key, is_suppl, idx.pad_width);
    }
    article_key_to_default_filename(article_key, is_suppl, 3)
}

// ---------------------------------------------------------------------------
// Fast Arena-Backed Reverse Character Trie (O(max_title_len), UTF-8 Native)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum TrieChildren {
    Small(Vec<(char, u32)>),
    Map(HashMap<char, u32>),
}

impl Default for TrieChildren {
    fn default() -> Self {
        Self::Small(Vec::new())
    }
}

impl TrieChildren {
    #[inline]
    fn get(&self, ch: char) -> Option<u32> {
        match self {
            Self::Small(v) => v.iter().find(|&&(c, _)| c == ch).map(|&(_, id)| id),
            Self::Map(m) => m.get(&ch).copied(),
        }
    }

    fn insert(&mut self, ch: char, id: u32) {
        match self {
            Self::Small(v) => {
                if v.len() >= 10 {
                    let mut m: HashMap<char, u32> = v.drain(..).collect();
                    m.insert(ch, id);
                    *self = Self::Map(m);
                } else {
                    v.push((ch, id));
                }
            }
            Self::Map(m) => {
                m.insert(ch, id);
            }
        }
    }

    fn keys(&self) -> HashSet<char> {
        match self {
            Self::Small(v) => v.iter().map(|&(c, _)| c).collect(),
            Self::Map(m) => m.keys().copied().collect(),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct TrieNode {
    children: TrieChildren,
    value: Option<String>,
}

/// Reverse character trie walking `&str` UTF-8 backwards from `byte_end`.
///
/// Supports both `longest_match_ending_at` (matching Python `_ReverseTrie`) and
/// `matches_ending_at` (matching Python `_MultiMatchReverseTrie`, longest-first).
#[derive(Debug, Clone)]
pub struct ReverseTrie {
    nodes: Vec<TrieNode>,
}

impl Default for ReverseTrie {
    fn default() -> Self {
        Self::new()
    }
}

impl ReverseTrie {
    pub fn new() -> Self {
        Self {
            nodes: vec![TrieNode::default()],
        }
    }

    pub fn insert(&mut self, key: &str, value: &str) {
        if key.is_empty() {
            return;
        }
        let mut node_idx: usize = 0;
        for ch in key.chars().rev() {
            let next_idx = if let Some(id) = self.nodes[node_idx].children.get(ch) {
                id as usize
            } else {
                let new_id = self.nodes.len() as u32;
                self.nodes.push(TrieNode::default());
                self.nodes[node_idx].children.insert(ch, new_id);
                new_id as usize
            };
            node_idx = next_idx;
        }
        if self.nodes[node_idx].value.is_none() {
            self.nodes[node_idx].value = Some(value.to_string());
        }
    }

    /// Return the set of last characters of all keys in this trie (for O(1) pre-filtering).
    pub fn end_chars(&self) -> HashSet<char> {
        self.nodes[0].children.keys()
    }

    /// Find longest registered key ending at UTF-8 byte offset `byte_end` in `text`.
    /// Returns `(byte_start, matched_slice, value)`.
    pub fn longest_match_ending_at<'a>(
        &'a self,
        text: &'a str,
        byte_end: usize,
    ) -> Option<(usize, &'a str, &'a str)> {
        let mut node_idx: usize = 0;
        let mut best: Option<(usize, &'a str, &'a str)> = None;
        for (byte_pos, ch) in text[..byte_end].char_indices().rev() {
            let Some(next_id) = self.nodes[node_idx].children.get(ch) else {
                break;
            };
            node_idx = next_id as usize;
            if let Some(ref val) = self.nodes[node_idx].value {
                best = Some((byte_pos, &text[byte_pos..byte_end], val.as_str()));
            }
        }
        best
    }

    /// Return all registered keys ending at UTF-8 byte offset `byte_end`, sorted longest-first.
    pub fn matches_ending_at<'a>(
        &'a self,
        text: &'a str,
        byte_end: usize,
    ) -> Vec<(usize, &'a str, &'a str)> {
        let mut node_idx: usize = 0;
        let mut hits: Vec<(usize, &'a str, &'a str)> = Vec::new();
        for (byte_pos, ch) in text[..byte_end].char_indices().rev() {
            let Some(next_id) = self.nodes[node_idx].children.get(ch) else {
                break;
            };
            node_idx = next_id as usize;
            if let Some(ref val) = self.nodes[node_idx].value {
                hits.push((byte_pos, &text[byte_pos..byte_end], val.as_str()));
            }
        }
        hits.reverse(); // longest first
        hits
    }
}

// ---------------------------------------------------------------------------
// Law Catalog Index (Shared Across All Parsers)
// ---------------------------------------------------------------------------

/// Metadata entry for a single Japanese law used by `lawide-parser`.
#[derive(Debug, Clone, Default)]
pub struct CatalogEntry {
    pub law_path: String,
    pub title: String,
    pub law_num: String,
    pub kind: String,
    pub law_dir: Option<PathBuf>,
    pub files: Option<Vec<String>>,
}

/// Pre-compiled, thread-safe lookup tables over the full law catalog.
#[derive(Debug)]
pub struct LawCatalogIndex {
    entries: HashMap<String, CatalogEntry>,
    pub by_law_num: HashMap<String, String>,
    pub by_title: HashMap<String, String>,
    pub reverse_trie: ReverseTrie,
    dir_cache: RwLock<HashMap<String, Option<Arc<LawDirIndex>>>>,
}

impl Default for LawCatalogIndex {
    fn default() -> Self {
        Self::new(&[])
    }
}

impl LawCatalogIndex {
    pub fn new(items: &[CatalogEntry]) -> Self {
        let mut entries: HashMap<String, CatalogEntry> = HashMap::with_capacity(items.len());
        for item in items {
            entries.insert(item.law_path.clone(), item.clone());
        }

        let mut sorted: Vec<&CatalogEntry> = entries.values().collect();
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
        let mut by_law_num: HashMap<String, String> = HashMap::with_capacity(items.len() * 2);
        let mut by_title: HashMap<String, String> = HashMap::with_capacity(items.len());
        let mut reverse_trie = ReverseTrie::new();

        for info in sorted {
            let lp = &info.law_path;
            let raw_num = info.law_num.trim();
            if !raw_num.is_empty() {
                let norm_num = normalize_law_num(raw_num);
                by_law_num.entry(norm_num).or_insert_with(|| lp.clone());
                by_law_num
                    .entry(raw_num.to_string())
                    .or_insert_with(|| lp.clone());
            }

            let title = info.title.trim();
            if !title.is_empty() && !stopwords.contains(title) {
                if !by_title.contains_key(title) {
                    by_title.insert(title.to_string(), lp.clone());
                }
                if title.chars().count() >= 2 {
                    reverse_trie.insert(title, lp);
                }
            }
        }

        // Register common statutory short name "憲法" -> 日本国憲法 if present
        if let Some(const_lp) = by_title.get("日本国憲法").cloned() {
            if !by_title.contains_key("憲法") {
                by_title.insert("憲法".to_string(), const_lp.clone());
                reverse_trie.insert("憲法", &const_lp);
            }
        }

        Self {
            entries,
            by_law_num,
            by_title,
            reverse_trie,
            dir_cache: RwLock::new(HashMap::new()),
        }
    }

    pub fn from_map(map: &HashMap<String, CatalogEntry>) -> Self {
        let items: Vec<CatalogEntry> = map.values().cloned().collect();
        Self::new(&items)
    }

    pub fn entries(&self) -> &HashMap<String, CatalogEntry> {
        &self.entries
    }

    pub fn contains_law(&self, law_path: &str) -> bool {
        self.entries.contains_key(law_path)
    }

    pub fn get_entry(&self, law_path: &str) -> Option<&CatalogEntry> {
        self.entries.get(law_path)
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

    pub fn lookup_title(&self, title: &str) -> Option<&str> {
        self.by_title.get(title.trim()).map(|s| s.as_str())
    }

    pub fn get_title(&self, law_path: &str) -> Option<&str> {
        self.entries.get(law_path).map(|e| e.title.as_str())
    }

    pub fn get_dir_index(&self, law_path: &str) -> Option<Arc<LawDirIndex>> {
        {
            let guard = self.dir_cache.read();
            if let Some(hit) = guard.get(law_path) {
                return hit.clone();
            }
        }
        let entry = self.entries.get(law_path)?;
        let built = get_law_dir_index(entry.law_dir.as_deref(), entry.files.as_deref());
        {
            let mut guard = self.dir_cache.write();
            guard.insert(law_path.to_string(), built.clone());
        }
        built
    }
}
