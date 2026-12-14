//! Ultra-fast single-file line/paragraph parser for `/api/hover` popovers.
//!
//! 1:1 port of `_build_hover_paragraphs` from `backend/app/routers/articles.py`.

use std::sync::OnceLock;

use lawide_models::HoverParagraph;
use regex::Regex;

fn heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^#{1,6}\s+").unwrap())
}

fn caption_only_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[（(][^）)]+[）)]$").unwrap())
}

fn para_num_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^([２-９2-9]|[１-９1-9][０-９0-9]+)[　\s]+").unwrap())
}

fn item_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:[-*]\s+)?([一二三四五六七八九十百千]+(?:の[一二三四五六七八九十百千]+)*)[　\s]+")
            .unwrap()
    })
}

fn subitem_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:[-*]\s+)?(?:[イロハニホヘトチリヌルヲワカヨタレソツネナラムウヰノオクヤマケフコエテアサキユメミシヱヒモセス]|[（(][0-9０-９一二三四五六七八九十]+[）)])[　\s]+",
        )
        .unwrap()
    })
}

fn normalize_item_token(item_str: &str) -> String {
    let mut s = item_str.trim();
    if let Some(rest) = s.strip_prefix('第') {
        s = rest;
    }
    if let Some(rest) = s.strip_suffix('号') {
        s = rest;
    }
    s.to_string()
}

fn fullwidth_digits_to_i32(s: &str) -> Option<i32> {
    let ascii: String = s
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(('0' as u32) + (c as u32 - '０' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect();
    ascii.parse::<i32>().ok()
}

/// Parse article markdown into hover paragraphs with exact `line_no`, `para_num`,
/// and `highlighted` flags matching target paragraph/item.
pub fn build_hover_paragraphs(
    raw_markdown: &str,
    target_para: Option<i32>,
    target_item: Option<&str>,
) -> Vec<HoverParagraph> {
    let norm_item = target_item
        .map(normalize_item_token)
        .filter(|s| !s.is_empty());

    let mut result = Vec::new();
    let mut current_para: Option<i32> = None;
    let mut seen_first_para = false;
    let mut active_item_token: Option<String> = None;

    for (idx_zero, line) in raw_markdown.lines().enumerate() {
        let line_no = (idx_zero + 1) as i32;
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        if heading_re().is_match(s) || caption_only_re().is_match(s) {
            result.push(HoverParagraph {
                line_no,
                para_num: None,
                text: line.to_string(),
                highlighted: false,
            });
            continue;
        }

        // Inline markdown table rows belong to the preceding paragraph
        if s.starts_with('|') {
            let highlighted =
                target_para.is_some() && current_para == target_para && norm_item.is_none();
            result.push(HoverParagraph {
                line_no,
                para_num: current_para,
                text: line.to_string(),
                highlighted,
            });
            continue;
        }

        if subitem_prefix_re().is_match(s) {
            let highlighted = if let Some(ref ni) = norm_item {
                (target_para.is_none() || current_para == target_para)
                    && active_item_token.as_deref() == Some(ni.as_str())
            } else {
                target_para.is_some() && current_para == target_para
            };
            result.push(HoverParagraph {
                line_no,
                para_num: current_para,
                text: line.to_string(),
                highlighted,
            });
            continue;
        }

        if let Some(caps) = item_prefix_re().captures(s) {
            let token = caps.get(1).map(|m| m.as_str().to_string());
            active_item_token = token;
            let highlighted = if let Some(ref ni) = norm_item {
                (target_para.is_none() || current_para == target_para)
                    && active_item_token.as_deref() == Some(ni.as_str())
            } else {
                target_para.is_some() && current_para == target_para
            };
            result.push(HoverParagraph {
                line_no,
                para_num: current_para,
                text: line.to_string(),
                highlighted,
            });
            continue;
        }

        if let Some(caps) = para_num_re().captures(s) {
            if let Some(num) = caps.get(1).and_then(|m| fullwidth_digits_to_i32(m.as_str())) {
                current_para = Some(num);
                seen_first_para = true;
                active_item_token = None;
            }
        } else if !seen_first_para {
            current_para = Some(1);
            seen_first_para = true;
            active_item_token = None;
        } else {
            // Unnumbered subsequent paragraph (older Japanese statutes like 労働基準法 / 憲法)
            current_para = Some(current_para.unwrap_or(1) + 1);
            active_item_token = None;
        }

        let highlighted =
            target_para.is_some() && current_para == target_para && norm_item.is_none();
        result.push(HoverParagraph {
            line_no,
            para_num: current_para,
            text: line.to_string(),
            highlighted,
        });
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hover_paragraphs_numbered_and_items() {
        let md = "\
（年次有給休暇）
第三十九条　使用者は、その雇入れの日から起算して六箇月間継続勤務した労働者に対して、有給休暇を与えなければならない。
２　前項の規定にかかわらず、次の各号に掲げる者に対しては、それぞれ当該各号に定める日数とする。
- 一　週所定労働日数が四日の者
  - イ　継続勤務年数一年未満
- 二　週所定労働日数が三日の者
| 区分 | 日数 |
| --- | --- |
";
        let paras = build_hover_paragraphs(md, Some(2), Some("第一号"));
        assert_eq!(paras[0].para_num, None);
        assert!(!paras[0].highlighted);
        assert_eq!(paras[1].para_num, Some(1));
        assert!(!paras[1].highlighted);
        assert_eq!(paras[2].para_num, Some(2));
        assert!(!paras[2].highlighted);
        // Item 一 and its subitem イ highlighted!
        assert!(paras[3].highlighted);
        assert!(paras[4].highlighted);
        // Item 二 not highlighted
        assert!(!paras[5].highlighted);
        // Table belongs to para 2
        assert_eq!(paras[6].para_num, Some(2));
    }

    #[test]
    fn test_hover_paragraphs_unnumbered_legacy() {
        let md = "\
第九条　日本国民は、正義と秩序を基調とする国際平和を誠実に希求する。

前項の目的を達するため、陸海空軍その他の戦力は、これを保持しない。
";
        let paras = build_hover_paragraphs(md, Some(2), None);
        assert_eq!(paras.len(), 2);
        assert_eq!(paras[0].para_num, Some(1));
        assert!(!paras[0].highlighted);
        assert_eq!(paras[1].para_num, Some(2));
        assert!(paras[1].highlighted);
    }
}
