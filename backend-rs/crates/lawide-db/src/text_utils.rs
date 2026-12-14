//! Shared pure text, kanji numeral, snippet highlighting, and PostgreSQL COPY helpers.

use std::borrow::Cow;
use std::sync::OnceLock;

use regex::Regex;

pub const COURT_GROUP_ORDER: &[&str] = &[
    "supreme", "ip_high", "high", "district", "summary", "other",
];

pub fn court_group_label(group: &str) -> &'static str {
    match group {
        "supreme" => "最高裁",
        "ip_high" => "知財高裁",
        "high" => "高裁",
        "district" => "地裁",
        "summary" => "簡裁",
        _ => "その他",
    }
}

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

/// Curated 20 major Japanese laws prioritized in search scoring (mirrors `backend/app/config.py`).
pub const FEATURED_LAW_PATHS: &[&str] = &[
    "constitution/1946",
    "act/1896/089",
    "act/1907/045",
    "act/1899/048",
    "act/2005/086",
    "act/1996/109",
    "act/1948/131",
    "act/1947/049",
    "act/2007/128",
    "act/2003/057",
    "act/1970/048",
    "act/1993/088",
    "act/1947/054",
    "act/1948/025",
    "act/1991/090",
    "act/1976/057",
    "act/1988/108",
    "act/1965/033",
    "act/1965/034",
    "act/1960/105",
];

const KANJI_DIGITS: [&str; 10] = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九"];

/// Convert a positive integer (1..9999) into Japanese Kanji numerals (e.g. `39` -> `"三十九"`).
pub fn int_to_kanji(n: usize) -> String {
    if n == 0 || n >= 10000 {
        return n.to_string();
    }
    let mut out = String::new();
    let thousands = n / 1000;
    let rem = n % 1000;
    let hundreds = rem / 100;
    let rem = rem % 100;
    let tens = rem / 10;
    let ones = rem % 10;

    if thousands > 0 {
        if thousands > 1 {
            out.push_str(KANJI_DIGITS[thousands]);
        }
        out.push('千');
    }
    if hundreds > 0 {
        if hundreds > 1 {
            out.push_str(KANJI_DIGITS[hundreds]);
        }
        out.push('百');
    }
    if tens > 0 {
        if tens > 1 {
            out.push_str(KANJI_DIGITS[tens]);
        }
        out.push('十');
    }
    if ones > 0 {
        out.push_str(KANJI_DIGITS[ones]);
    }
    out
}

fn arabic_art_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"第?([0-9０-９]+)条").unwrap())
}

fn fullwidth_digits_to_ascii(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// Convert shorthand like `9条` or `第39条` or `３９条` to `第九条` / `第三十九条`.
pub fn normalize_article_query(query: &str) -> String {
    arabic_art_re()
        .replace_all(query, |caps: &regex::Captures| {
            let digits = fullwidth_digits_to_ascii(&caps[1]);
            if let Ok(num) = digits.parse::<usize>() {
                if (1..10000).contains(&num) {
                    return format!("第{}条", int_to_kanji(num));
                }
            }
            caps[0].to_string()
        })
        .into_owned()
}

/// Split a search query into non-empty tokens separated by ASCII or full-width whitespace.
pub fn split_query_tokens(query: &str) -> Vec<String> {
    query
        .split(|c: char| c.is_whitespace() || c == '\u{3000}')
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

/// HTML-escape `<`, `>`, `&` (matches Python's `html.escape(raw, quote=False)`).
pub fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Transform PGroonga's `pgroonga_snippet_html` output (`<span class="keyword">...</span>`)
/// into safe `<mark>...</mark>` HTML.
///
/// PGroonga already HTML-escapes the underlying text before wrapping matches with
/// `<span class="keyword">` / `</span>`.
pub fn transform_pgroonga_snippets(chunks: &[String]) -> Option<String> {
    let joined: Vec<String> = chunks
        .iter()
        .filter(|s| !s.trim().is_empty())
        .take(2)
        .map(|chunk| {
            // Collapse internal newlines cleanly for single-line search snippet display
            let single = chunk
                .replace(['\r', '\n'], " ")
                .replace("<span class=\"keyword\">", "<mark>")
                .replace("</span>", "</mark>");
            single.trim().to_string()
        })
        .filter(|s| !s.is_empty())
        .collect();

    if joined.is_empty() {
        return None;
    }

    let combined = joined.join(" … ");
    Some(combined)
}

/// Build an HTML-safe `<mark>` highlighted snippet in pure Rust around the first matching term.
/// Always slices on Unicode scalar character boundaries.
pub fn make_fallback_snippet(text: &str, terms: &[String], radius: usize) -> String {
    let clean: String = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if clean.is_empty() {
        return String::new();
    }

    let chars: Vec<char> = clean.chars().collect();
    let total_chars = chars.len();

    let lower = clean.to_lowercase();
    let mut hit_byte: Option<usize> = None;
    for t in terms {
        if t.is_empty() {
            continue;
        }
        let tl = t.to_lowercase();
        if let Some(pos) = lower.find(&tl) {
            if hit_byte.is_none_or(|cur| pos < cur) {
                hit_byte = Some(pos);
            }
        }
    }

    let Some(byte_pos) = hit_byte else {
        let cap = (radius * 2).min(total_chars);
        let excerpt: String = chars[..cap].iter().collect();
        let mut out = escape_html(&excerpt);
        if total_chars > cap {
            out.push('…');
        }
        return out;
    };

    // Map byte position in `lower` safely to char index (handling casefold length differences)
    let hit_char = lower
        .char_indices()
        .take_while(|(idx, _)| *idx < byte_pos)
        .count()
        .min(total_chars);

    let start_char = hit_char.saturating_sub(radius);
    let end_char = (hit_char + radius + 30).min(total_chars);
    let prefix = if start_char > 0 { "…" } else { "" };
    let suffix = if end_char < total_chars { "…" } else { "" };
    let chunk: String = chars[start_char..end_char].iter().collect();

    let mut sorted_terms: Vec<&str> = terms
        .iter()
        .map(String::as_str)
        .filter(|t| !t.is_empty())
        .collect();
    sorted_terms.sort_by_key(|b| std::cmp::Reverse(b.chars().count()));
    sorted_terms.dedup();

    if sorted_terms.is_empty() {
        return format!("{prefix}{}{suffix}", escape_html(&chunk));
    }

    let pattern_str = sorted_terms
        .iter()
        .map(|t| regex::escape(t))
        .collect::<Vec<_>>()
        .join("|");

    let Ok(re) = Regex::new(&format!("(?i){pattern_str}")) else {
        return format!("{prefix}{}{suffix}", escape_html(&chunk));
    };

    let mut out = String::with_capacity(chunk.len() + 32);
    out.push_str(prefix);
    let mut last = 0usize;
    for m in re.find_iter(&chunk) {
        if m.start() > last {
            out.push_str(&escape_html(&chunk[last..m.start()]));
        }
        out.push_str("<mark>");
        out.push_str(&escape_html(m.as_str()));
        out.push_str("</mark>");
        last = m.end();
    }
    if last < chunk.len() {
        out.push_str(&escape_html(&chunk[last..]));
    }
    out.push_str(suffix);
    out
}

/// Convert an article filename like `art-039.md` or `suppl/art-002-2.md` to `(article_key, is_suppl)`.
pub fn filename_to_article_key(rel_file: &str) -> Option<(String, bool)> {
    let norm = rel_file.replace('\\', "/");
    let norm = norm.trim_start_matches("./");
    let is_suppl = norm.starts_with("suppl/");
    let fname = norm.rsplit('/').next().unwrap_or(norm);

    static ART_RE: OnceLock<Regex> = OnceLock::new();
    let re = ART_RE.get_or_init(|| Regex::new(r"^art-(\d+)((?:-\d+)*)\.md$").unwrap());
    let caps = re.captures(fname)?;

    let main_n: usize = caps[1].parse().ok()?;
    let mut parts = vec![main_n.to_string()];
    let br = &caps[2];
    if !br.is_empty() {
        for seg in br.trim_start_matches('-').split('-') {
            if let Ok(sub) = seg.parse::<usize>() {
                parts.push(sub.to_string());
            }
        }
    }
    Some((parts.join("-"), is_suppl))
}

/// Format an article key like `"39-2"` into Japanese Kanji `"第三十九条の二"` (with optional `附則`).
pub fn article_key_to_kanji(key: &str, is_suppl: bool) -> String {
    let clean = key.strip_prefix("suppl-").unwrap_or(key);
    let mut parts = clean.split('-');
    let Some(first) = parts.next() else {
        return key.to_string();
    };
    let Ok(main_n) = first.parse::<usize>() else {
        return key.to_string();
    };

    let mut out = String::new();
    if is_suppl {
        out.push_str("附則");
    }
    out.push('第');
    out.push_str(&int_to_kanji(main_n));
    out.push('条');

    for sub in parts {
        if let Ok(sub_n) = sub.parse::<usize>() {
            out.push('の');
            out.push_str(&int_to_kanji(sub_n));
        }
    }
    out
}

/// Strip NUL bytes (`\0`), which PostgreSQL TEXT columns strictly forbid.
pub fn strip_nul(s: &str) -> Cow<'_, str> {
    if s.contains('\0') {
        Cow::Owned(s.replace('\0', ""))
    } else {
        Cow::Borrowed(s)
    }
}

/// Append a PostgreSQL `COPY ... FROM STDIN` (TEXT format) escaped string field into `buf`.
/// Strips NUL bytes and escapes `\`, `\t`, `\n`, `\r`.
pub fn push_copy_text(buf: &mut Vec<u8>, s: &str) {
    for &b in s.as_bytes() {
        match b {
            0 => {} // strip NUL bytes forbidden in PostgreSQL TEXT
            b'\\' => buf.extend_from_slice(b"\\\\"),
            b'\t' => buf.extend_from_slice(b"\\t"),
            b'\n' => buf.extend_from_slice(b"\\n"),
            b'\r' => buf.extend_from_slice(b"\\r"),
            _ => buf.push(b),
        }
    }
}

/// Append an optional string field to a PostgreSQL `COPY` TSV buffer (`\N` for `None`).
pub fn push_copy_opt_text(buf: &mut Vec<u8>, opt: Option<&str>) {
    match opt {
        Some(s) => push_copy_text(buf, s),
        None => buf.extend_from_slice(b"\\N"),
    }
}

/// Append an optional integer field to a PostgreSQL `COPY` TSV buffer (`\N` for `None`).
pub fn push_copy_opt_i32(buf: &mut Vec<u8>, opt: Option<i32>) {
    use std::io::Write;
    match opt {
        Some(v) => {
            let _ = write!(buf, "{v}");
        }
        None => buf.extend_from_slice(b"\\N"),
    }
}

/// Extract quick `(article_num, caption)` from article markdown (self-contained fallback matching Python).
pub fn extract_quick_article_header(raw_markdown: &str, rel_file: &str) -> (String, String) {
    static CAPTION_RE: OnceLock<Regex> = OnceLock::new();
    let cap_re = CAPTION_RE.get_or_init(|| Regex::new(r"^[（(]([^）)]+)[）)]$").unwrap());
    static ART_PREFIX_RE: OnceLock<Regex> = OnceLock::new();
    let art_re = ART_PREFIX_RE.get_or_init(|| {
        Regex::new(r"^(附則)?(第[〇○零一二三四五六七八九十百千万0-9０-９]+条(?:の[〇○零一二三四五六七八九十百千万0-9０-９]+)*)").unwrap()
    });

    let mut article_num = String::new();
    let mut caption = String::new();

    for line in raw_markdown.lines().take(20) {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        if let Some(heading) = s.strip_prefix('#') {
            let h = heading.trim_start_matches('#').trim();
            if h.is_empty() {
                continue;
            }
            if let Some(m) = art_re.find(h) {
                if article_num.is_empty() {
                    article_num = m.as_str().to_string();
                }
                let rest = h[m.end()..].trim();
                if caption.is_empty() {
                    if let Some(c) = cap_re.captures(rest) {
                        caption = c[1].trim().to_string();
                    }
                }
            } else if let Some(c) = cap_re.captures(h) {
                if caption.is_empty() {
                    caption = c[1].trim().to_string();
                }
            } else if article_num.is_empty() && (rel_file.starts_with("suppl/") || rel_file == "main.md") {
                article_num = h.to_string();
            }
            continue;
        }
        if caption.is_empty() {
            if let Some(c) = cap_re.captures(s) {
                caption = c[1].trim().to_string();
                continue;
            }
        }
        if article_num.is_empty() {
            if let Some(m) = art_re.find(s) {
                article_num = m.as_str().to_string();
                break;
            }
        }
        if !article_num.is_empty() {
            break;
        }
    }

    if article_num.is_empty() {
        if let Some((key, is_suppl)) = filename_to_article_key(rel_file) {
            article_num = article_key_to_kanji(&key, is_suppl);
        } else if rel_file == "main.md" {
            article_num = "本則".to_string();
        } else {
            article_num = std::path::Path::new(rel_file)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(rel_file)
                .to_string();
        }
    }

    (article_num, caption)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kanji_and_query_normalization() {
        assert_eq!(int_to_kanji(9), "九");
        assert_eq!(int_to_kanji(39), "三十九");
        assert_eq!(int_to_kanji(709), "七百九");
        assert_eq!(int_to_kanji(1001), "千一");
        assert_eq!(normalize_article_query("9条"), "第九条");
        assert_eq!(normalize_article_query("第39条 年次有給休暇"), "第三十九条 年次有給休暇");
        assert_eq!(normalize_article_query("７０９条"), "第七百九条");
    }

    #[test]
    fn test_pgroonga_snippet_transform() {
        let chunks = vec![
            "使用者は、<span class=\"keyword\">年次有給休暇</span>を与えなければならない。".to_string(),
        ];
        let out = transform_pgroonga_snippets(&chunks).unwrap();
        assert_eq!(out, "使用者は、<mark>年次有給休暇</mark>を与えなければならない。");
    }

    #[test]
    fn test_fallback_snippet_multibyte_and_html_escape() {
        let text = "故意又は過失によって他人の権利<test>&利益を侵害した者は、損害賠償責任を負う。";
        let out = make_fallback_snippet(text, &["侵害".to_string()], 15);
        assert!(out.contains("<mark>侵害</mark>"));
        assert!(out.contains("&lt;test&gt;&amp;"));
    }

    #[test]
    fn test_copy_tsv_escaping() {
        let mut buf = Vec::new();
        push_copy_text(&mut buf, "a\0b\tc\nd\\e\rf");
        assert_eq!(String::from_utf8(buf).unwrap(), r"ab\tc\nd\\e\rf");
    }

    #[test]
    fn test_filename_to_article_key() {
        assert_eq!(
            filename_to_article_key("art-039.md"),
            Some(("39".to_string(), false))
        );
        assert_eq!(
            filename_to_article_key("art-032-3-2.md"),
            Some(("32-3-2".to_string(), false))
        );
        assert_eq!(
            article_key_to_kanji("32-3-2", false),
            "第三十二条の三の二"
        );
        assert_eq!(
            article_key_to_kanji("709", false),
            "第七百九条"
        );
    }
}
