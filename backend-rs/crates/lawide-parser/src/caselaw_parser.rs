//! Japanese Case Law parser: metadata, court normalization, case-type classification,
//! vertically-split 1-char PDF heading detection, section outline, and statutory citation extractor.
//!
//! Matches `backend/app/services/caselaw_parser.py` 1:1 with exact Unicode scalar char
//! indices (`Array.from(text).slice(start, end)`) and zero-overlap guarantees.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use lawide_models::{
    CaseLine, CaseLineKind, CaseSection, CitedStatute, RefKind, RefSpan, RefSpanType,
};
use regex::Regex;

use crate::numerals::{
    article_key_to_kanji, generic_law_stopwords, kanji_to_int, law_num_re, CatalogEntry, CharMap,
    LawCatalogIndex, ReverseTrie,
};

// ---------------------------------------------------------------------------
// Common Japanese Legal Abbreviations
// ---------------------------------------------------------------------------

const COMMON_LAW_ABBREVS: &[(&str, &str)] = &[
    ("憲法", "日本国憲法"),
    ("労基法", "労働基準法"),
    ("労契法", "労働契約法"),
    ("労組法", "労働組合法"),
    ("労安法", "労働安全衛生法"),
    ("安衛法", "労働安全衛生法"),
    ("労災保険法", "労働者災害補償保険法"),
    ("労災法", "労働者災害補償保険法"),
    ("最賃法", "最低賃金法"),
    ("民訴法", "民事訴訟法"),
    ("民執法", "民事執行法"),
    ("民保法", "民事保全法"),
    ("刑訴法", "刑事訴訟法"),
    ("行訴法", "行政事件訴訟法"),
    ("行手法", "行政手続法"),
    ("行審法", "行政不服審査法"),
    ("国賠法", "国家賠償法"),
    ("個人情報保護法", "個人情報の保護に関する法律"),
    ("個情法", "個人情報の保護に関する法律"),
    ("特定商取引法", "特定商取引に関する法律"),
    ("特商法", "特定商取引に関する法律"),
    ("金商法", "金融商品取引法"),
    ("道交法", "道路交通法"),
    ("不競法", "不正競争防止法"),
    ("地公法", "地方公務員法"),
    ("国公法", "国家公務員法"),
    ("自賠法", "自動車損害賠償保障法"),
    ("建基法", "建築基準法"),
    ("都計法", "都市計画法"),
    ("廃掃法", "廃棄物の処理及び清掃に関する法律"),
    ("風営法", "風俗営業等の規制及び業務の適正化等に関する法律"),
    ("入管法", "出入国管理及び難民認定法"),
    (
        "薬機法",
        "医薬品、医療機器等の品質、有効性及び安全性の確保等に関する法律",
    ),
    ("景表法", "不当景品類及び不当表示防止法"),
    (
        "育児介護休業法",
        "育児休業、介護休業等育児又は家族介護を行う労働者の福祉に関する法律",
    ),
    (
        "男女雇用機会均等法",
        "雇用の分野における男女の均等な機会及び待遇の確保等に関する法律",
    ),
    (
        "均等法",
        "雇用の分野における男女の均等な機会及び待遇の確保等に関する法律",
    ),
    (
        "パートタイム労働法",
        "短時間労働者及び有期雇用労働者の雇用管理の改善等に関する法律",
    ),
    ("下請法", "下請代金支払遅延等防止法"),
    (
        "出資法",
        "出資の受入れ、預り金及び金利等の取締りに関する法律",
    ),
    ("犯収法", "犯罪による収益の移転防止に関する法律"),
    (
        "暴対法",
        "暴力団員による不当な行為の防止等に関する法律",
    ),
    ("銃刀法", "銃砲刀剣類所持等取締法"),
    ("覚せい剤取締法", "覚醒剤取締法"),
    ("麻薬取締法", "麻薬及び向精神薬取締法"),
    (
        "ストーカー規制法",
        "ストーカー行為等の規制等に関する法律",
    ),
    ("公選法", "公職選挙法"),
    ("地自法", "地方自治法"),
    ("自治法", "地方自治法"),
    ("税通法", "国税通則法"),
    ("措置法", "租税特別措置法"),
    ("労基則", "労働基準法施行規則"),
    ("民訴規則", "民事訴訟規則"),
    ("刑訴規則", "刑事訴訟規則"),
    ("非訟法", "非訟事件手続法"),
];

const COMMON_LAW_PATH_ABBREVS: &[(&str, &str)] = &[
    ("独禁法", "act/1947/054"),
    ("独占禁止法", "act/1947/054"),
    ("私的独占の禁止及び公正取引の確保に関する法律", "act/1947/054"),
    ("プロバイダ責任制限法", "act/2001/137"),
    (
        "特定電気通信役務提供者の損害賠償責任の制限及び発信者情報の開示に関する法律",
        "act/2001/137",
    ),
];

const SPECIAL_OTHER_SYMBOLS: &[&str] = &["秩ち", "医へ", "医ほ", "分", "秩ほ"];
const DECISION_ORDER_SYMBOLS: &[&str] = &[
    "し", "ク", "許", "ラ", "ヨ", "行ク", "行ス", "行フ", "行ト", "行タ", "く", "モ", "む",
    "き", "つ", "す", "み", "も", "ろ",
];
const MAJOR_SECTION_TITLES: &[&str] = &[
    "主文",
    "理由",
    "事実及び理由",
    "事実",
    "事実並びに理由",
    "判示事項",
    "裁判要旨",
    "別紙",
];
const DECISION_TYPE_TOKENS: &[&str] = &["判決", "決定", "命令"];
const META_LINE_PREFIXES: &[&str] = &[
    "原告",
    "被告",
    "控訴人",
    "被控訴人",
    "上告人",
    "被上告人",
    "抗告人",
    "相手方",
    "申立人",
    "被告人",
    "弁護人",
    "訴訟代理人",
    "同訴訟代理人",
    "指定代理人",
    "同指定代理人",
    "口頭弁論終結",
    "言渡",
    "裁判長",
    "裁判官",
    "主たる事務所",
    "当事者の表示",
];
const AMENDMENT_PAREN_MARKERS: &[&str] =
    &["改正前", "改正後", "による改正", "による廃止", "改正法"];
const ALLOWED_MODIFIER_PREFIXES: &[&str] = &["改正前", "改正後", "現行", "旧", "新"];
const BAD_AFTER_JO: &str = "件例約目理市通駅城町区村県";
const NUM_CHARS_STR: &str = "0123456789０１２３４５６７８９一二三四五六七八九十百千万〇○零";
const LAW_END_CHARS_STR: &str = "法令則規憲第のノ";
const CIT_CONT_CHARS_STR: &str = "条項号第のノ法令則";

// ---------------------------------------------------------------------------
// Compiled Regexes
// ---------------------------------------------------------------------------

fn era_prefixed_title_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:明治|大正|昭和|平成|令和).+?号[（(](.+)[）)]$").unwrap())
}

fn filename_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(\d{4}-\d{2}-\d{2})_(.+)_(\d+)\.txt$").unwrap())
}

fn case_no_looks_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:明治|大正|昭和|平成|令和)\d+[^\s_]*[（(][^）)]+[）)]\d*$").unwrap()
    })
}

fn era_year_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:明治|大正|昭和|平成|令和)\d+").unwrap())
}

fn iso_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap())
}

fn case_symbol_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[（(]([^）)]{1,12})[）)]").unwrap())
}

fn hiragana_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[ぁ-んー]+$").unwrap())
}

fn katakana_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[ァ-ヶー]+$").unwrap())
}

fn ip_case_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"特許|商標|著作権|意匠|不正競争|審決取消|職務発明|実用新案|育成者権|回路配置",
        )
        .unwrap()
    })
}

fn labor_case_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"労働|解雇|賃金|残業|割増賃金|退職金|退職手当|懲戒|雇止|労災|安全配慮|不当労働行為|団体交渉|整理解雇|有給休暇|年休|就業規則|配転|出向|降格|降職|雇用|雇傭|けん責|譴責",
        )
        .unwrap()
    })
}

fn space_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\s　]+").unwrap())
}

fn page_marker_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:[-－―ー]\s*\d+\s*[-－―ー]|\d{1,3})$").unwrap())
}

fn subsection_level2_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:第[0-9０-９一二三四五六七八九十]+(?:[\s　]+[^\s　].{0,42})?)$").unwrap()
    })
}

fn youshi_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^【(?:要旨|判示事項)[^】]*】").unwrap())
}

fn case_name_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"([^\s　]{2,50}(?:事件|申立事件|抗告事件|請求事件))$").unwrap())
}

const CL_NUM_CLASS: &str = r"[0-9０-９一二三四五六七八九十百千万〇○零]";

fn article_expr_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let n = CL_NUM_CLASS;
        let br = format!(r"(?:[ \t　]?[のノ][ \t　]?{}+)*", n);
        Regex::new(&format!(
            r"(?P<suppl>附則)?(?:(?P<dai>第)[ \t　]?)?(?P<art_num>{n}+)[ \t　]?条(?P<branches>{br})(?:[ \t　]*(?:第[ \t　]?)?(?P<para_num>{n}+)[ \t　]?項)?(?:[ \t　]*(?:第[ \t　]?)?(?P<item_num>{n}+)[ \t　]?号)?",
            n = n,
            br = br
        ))
        .unwrap()
    })
}

fn dojo_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let n = CL_NUM_CLASS;
        Regex::new(&format!(
            r"同条(?:[ \t　]*(?:第[ \t　]?)?(?P<para_num>{n}+)[ \t　]?項)?(?:[ \t　]*(?:第[ \t　]?)?(?P<item_num>{n}+)[ \t　]?号)?",
            n = n
        ))
        .unwrap()
    })
}

fn alias_decl_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"以下(?:、|，|\s)*(?:単に)?「(?P<alias>[^」]{1,24})」と(?:いう|略称する|称する)")
            .unwrap()
    })
}

fn chain_sep_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^[ \t　]*(?:[、，・]|及び|並びに|又は|若しくは|ないし|から|～|〜|まで|，及び|、及び|，並びに|、並びに|，又は|、又は)[ \t　]*$",
        )
        .unwrap()
    })
}

fn chain_para_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let n = CL_NUM_CLASS;
        Regex::new(&format!(
            r"^(?:[ \t　]*(?:[、，・]|及び|並びに|又は|若しくは)[ \t　]*)(?P<span_text>(?:第[ \t　]?)?(?P<para_num>{n}+)[ \t　]?項(?:[ \t　]*(?:第[ \t　]?)?(?P<item_num>{n}+)[ \t　]?号)?)",
            n = n
        ))
        .unwrap()
    })
}

fn branch_split_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[ \t　]*[のノ][ \t　]*").unwrap())
}

// ---------------------------------------------------------------------------
// Text Hygiene, Court Normalization, Filename & Category Parsing
// ---------------------------------------------------------------------------

/// Strip rare NUL bytes (`\x00`) and normalize form feeds (`\x0c`) and CRLF/CR from PDF text layers.
pub fn sanitize_case_text(raw_text: &str) -> String {
    let mut out = String::with_capacity(raw_text.len());
    let mut chars = raw_text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\0' => {}
            '\x0c' => out.push('\n'),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            _ => out.push(ch),
        }
    }
    out
}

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

/// Map raw Japanese court directory name across all 77 courts to `(court_group, court_group_label)`.
pub fn classify_court_group(court: &str) -> (&'static str, &'static str) {
    let c = court.trim();
    let grp = if c.starts_with("最高裁判所") || c.contains("最高裁判所") || c.contains("大審院") {
        "supreme"
    } else if c == "知的財産高等裁判所"
        || c.contains("知的財産高等裁判所")
        || c.contains("知財高裁")
    {
        "ip_high"
    } else if c.ends_with("高等裁判所") || c.contains("高等裁判所") || c.contains("高裁") {
        "high"
    } else if c.ends_with("地方裁判所") || c.contains("地方裁判所") || c.contains("地裁") {
        "district"
    } else if c.ends_with("簡易裁判所") || c.contains("簡易裁判所") || c.contains("簡裁") {
        "summary"
    } else {
        "other"
    };
    (grp, court_group_label(grp))
}

/// Split git `Case-number:` trailer into `(case_no, case_name)`.
pub fn split_case_number_trailer(raw_trailer: &str) -> (String, String) {
    let s = raw_trailer.trim();
    if s.is_empty() {
        return (String::new(), String::new());
    }
    if let Some((head, tail)) = s.split_once(' ') {
        if case_no_looks_re().is_match(head) || case_symbol_re().is_match(head) {
            return (head.trim().to_string(), tail.trim().to_string());
        }
    }
    if case_no_looks_re().is_match(s) {
        return (s.to_string(), String::new());
    }
    if !era_year_prefix_re().is_match(s) {
        return (String::new(), s.to_string());
    }
    (s.to_string(), String::new())
}

/// Deterministic 6-step case category classifier covering all 75 Japanese court docket symbols.
pub fn infer_case_type(case_no: &str, case_name: &str, court_group: &str) -> &'static str {
    let sym = case_symbol_re()
        .captures(case_no)
        .and_then(|c| c.get(1).map(|m| m.as_str().trim()))
        .unwrap_or("");

    // 1. Special / Judicial Discipline / Courtroom Order / Medical Observation
    if SPECIAL_OTHER_SYMBOLS.contains(&sym) {
        return "その他";
    }

    // 2. Criminal (all hiragana symbols or `刑*`)
    if !sym.is_empty() && (hiragana_re().is_match(sym) || sym.starts_with('刑')) {
        return "刑事";
    }

    // 3. Intellectual Property
    if court_group == "ip_high" || ip_case_name_re().is_match(case_name) {
        return "知財";
    }

    // 4. Labor & Employment
    if sym.starts_with('労') || labor_case_name_re().is_match(case_name) {
        return "労働";
    }

    // 5. Administrative (`行*` prefix + `選`)
    if sym.starts_with('行') || sym == "選" {
        return "行政";
    }

    // 6. Civil
    if !sym.is_empty()
        && (katakana_re().is_match(sym)
            || matches!(sym, "受" | "許" | "手ワ" | "モ甲" | "上告" | "付更正決定")
            || sym.starts_with(['民', '保', '執', '破']))
    {
        return "民事";
    }

    // Name fallbacks
    if [
        "被告事件",
        "殺人",
        "窃盗",
        "詐欺",
        "傷害",
        "強盗",
        "覚醒剤",
        "覚せい剤",
    ]
    .iter()
    .any(|k| case_name.contains(k))
    {
        return "刑事";
    }
    if [
        "取消請求",
        "処分取消",
        "課税処分",
        "更正処分",
        "国家賠償",
        "選挙無効",
    ]
    .iter()
    .any(|k| case_name.contains(k))
    {
        return "行政";
    }
    if !case_name.is_empty() {
        return "民事";
    }
    "その他"
}

/// Construct official `courts.go.jp` PDF URL from unpadded numeric judgment ID.
pub fn build_source_url(case_id: &str) -> Option<String> {
    let cid = case_id.trim();
    if !cid.is_empty() && cid.bytes().all(|b| b.is_ascii_digit()) {
        Some(format!(
            "https://www.courts.go.jp/assets/hanrei/hanrei-pdf-{}.pdf",
            cid
        ))
    } else {
        None
    }
}

/// Parsed metadata extracted from a caselaw repository relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCasePath {
    pub case_id: String,
    pub path: String,
    pub court: String,
    pub court_group: String,
    pub court_group_label: String,
    pub year: Option<i32>,
    pub month: Option<i32>,
    pub decision_date: Option<String>,
    pub case_no: String,
    pub case_name: String,
    pub case_type: String,
    pub source_url: Option<String>,
}

/// Parse `裁判例/<court>/<YYYY>/<MM>/<YYYY-MM-DD>_<case_no>[_<case_name>]_<ID>.txt`.
pub fn parse_case_rel_path(rel_path: &str) -> ParsedCasePath {
    let norm = rel_path.replace('\\', "/");
    let norm = norm.trim_matches('/').to_string();
    let parts: Vec<&str> = norm.split('/').collect();

    let mut court = "不明".to_string();
    let mut year: Option<i32> = None;
    let mut month: Option<i32> = None;

    if parts.len() >= 5 && parts[0] == "裁判例" {
        court = parts[1].to_string();
        year = parts[2].parse().ok();
        month = parts[3].parse().ok();
    } else if parts.len() >= 4 {
        court = parts[0].to_string();
        year = parts[1].parse().ok();
        month = parts[2].parse().ok();
    } else if parts.len() >= 2 {
        court = parts[0].to_string();
    }

    let filename = *parts.last().unwrap_or(&"");
    let mut decision_date: Option<String> = None;
    let mut case_no = String::new();
    let mut case_name = String::new();
    let mut case_id = filename
        .strip_suffix(".txt")
        .unwrap_or(filename)
        .to_string();

    if let Some(m) = filename_re().captures(filename) {
        decision_date = m.get(1).map(|x| x.as_str().to_string());
        let middle = m.get(2).map(|x| x.as_str()).unwrap_or("");
        case_id = m.get(3).map(|x| x.as_str().to_string()).unwrap_or(case_id);
        if let Some((first_seg, rest)) = middle.split_once('_') {
            if case_no_looks_re().is_match(first_seg) || era_year_prefix_re().is_match(first_seg) {
                case_no = first_seg.to_string();
                case_name = rest.trim().to_string();
            } else {
                case_name = middle.trim().to_string();
            }
        } else if case_no_looks_re().is_match(middle) || era_year_prefix_re().is_match(middle) {
            case_no = middle.to_string();
        } else {
            case_name = middle.to_string();
        }
    } else {
        let stem = filename.strip_suffix(".txt").unwrap_or(filename);
        let toks: Vec<&str> = stem.split('_').collect();
        if toks.len() >= 3 && iso_date_re().is_match(toks[0]) {
            decision_date = Some(toks[0].to_string());
            case_no = toks[1].to_string();
            case_id = toks[toks.len() - 1].to_string();
            if toks.len() >= 4 {
                case_name = toks[2..toks.len() - 1].join("_").trim().to_string();
            }
        }
    }

    if let Some(ref dd) = decision_date {
        if year.is_none() && dd.len() >= 7 {
            year = dd[0..4].parse().ok();
            month = dd[5..7].parse().ok();
        }
    }

    let (cg, cgl) = classify_court_group(&court);
    let case_type = infer_case_type(&case_no, &case_name, cg);
    let source_url = build_source_url(&case_id);

    ParsedCasePath {
        case_id,
        path: norm,
        court,
        court_group: cg.to_string(),
        court_group_label: cgl.to_string(),
        year,
        month,
        decision_date,
        case_no,
        case_name,
        case_type: case_type.to_string(),
        source_url,
    }
}

// ---------------------------------------------------------------------------
// Vertically-Split 1-Char PDF Headings, Summary & Section Outline
// ---------------------------------------------------------------------------

fn collapse_spaces(s: &str) -> String {
    space_re().replace_all(s, "").into_owned()
}

fn is_single_non_digit_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    if ch.is_numeric() {
        return None;
    }
    Some(ch)
}

#[allow(clippy::type_complexity)]
fn find_vertical_headings(
    raw_lines: &[&str],
) -> (
    HashMap<usize, (&'static str, usize)>,
    HashMap<usize, (&'static str, usize)>,
) {
    let mut vertical_sections: HashMap<usize, (&'static str, usize)> = HashMap::new();
    let mut vertical_decisions: HashMap<usize, (&'static str, usize)> = HashMap::new();
    let n = raw_lines.len();
    let mut i = 0usize;

    while i < n {
        if is_single_non_digit_char(raw_lines[i].trim()).is_some() {
            let mut j = i;
            let mut chars: Vec<char> = Vec::new();
            while j < n && chars.len() < 8 {
                if let Some(ch) = is_single_non_digit_char(raw_lines[j].trim()) {
                    chars.push(ch);
                    j += 1;
                } else {
                    break;
                }
            }
            if chars.len() >= 2 {
                let mut matched = false;
                for length in (2..=chars.len()).rev() {
                    let cand: String = chars[..length].iter().collect();
                    if let Some(&title) = MAJOR_SECTION_TITLES.iter().find(|&&t| t == cand) {
                        vertical_sections.insert(i, (title, length));
                        for k in (i + 1)..(i + length) {
                            vertical_sections.insert(k, (title, 0));
                        }
                        i += length;
                        matched = true;
                        break;
                    }
                    if let Some(&title) = DECISION_TYPE_TOKENS.iter().find(|&&t| t == cand) {
                        vertical_decisions.insert(i, (title, length));
                        for k in (i + 1)..(i + length) {
                            vertical_decisions.insert(k, (title, 0));
                        }
                        i += length;
                        matched = true;
                        break;
                    }
                }
                if matched {
                    continue;
                }
            }
        }
        i += 1;
    }

    (vertical_sections, vertical_decisions)
}

/// Fast scan of judgment head for `(decision_type, case_name, summary)`.
pub fn extract_decision_type_and_summary(
    raw_text: &str,
    existing_case_name: &str,
    case_no: &str,
    max_summary_len: usize,
) -> (String, String, String) {
    let mut decision_type = String::new();
    let mut case_name = existing_case_name.to_string();
    let mut summary_parts: Vec<String> = Vec::new();
    let mut summary_len = 0usize;

    let all_lines: Vec<&str> = raw_text.lines().collect();
    let head_end = all_lines.len().min(260);
    let head_lines = &all_lines[..head_end];
    let (vert_sec, vert_dec) = find_vertical_headings(head_lines);

    let mut in_body = false;
    let mut seen_shubun = false;

    for (idx, line) in head_lines.iter().enumerate() {
        let stripped = line.trim();
        if stripped.is_empty() || page_marker_re().is_match(stripped) {
            continue;
        }

        if let Some(&(title, span_len)) = vert_dec.get(&idx) {
            if span_len > 0 && decision_type.is_empty() {
                decision_type = title.to_string();
            }
            continue;
        }

        if let Some(&(title, _span_len)) = vert_sec.get(&idx) {
            if title == "主文" {
                seen_shubun = true;
                in_body = true;
            } else if matches!(
                title,
                "理由" | "事実及び理由" | "事実並びに理由" | "裁判要旨" | "判示事項"
            ) {
                in_body = true;
            }
            continue;
        }

        let collapsed = collapse_spaces(stripped);

        if decision_type.is_empty() {
            if DECISION_TYPE_TOKENS.contains(&collapsed.as_str()) {
                decision_type = collapsed;
                continue;
            }
            if idx < 65 {
                if collapsed.contains("判決言渡") || collapsed.ends_with("判決") {
                    decision_type = "判決".to_string();
                } else if collapsed.ends_with("決定")
                    && !collapsed.contains("に対する")
                    && !collapsed.contains("取消")
                {
                    decision_type = "決定".to_string();
                }
            }
        }

        if case_name.is_empty() && idx < 40 {
            if let Some(m_name) = case_name_line_re().captures(stripped) {
                let cand = m_name.get(1).map(|m| m.as_str()).unwrap_or("");
                if !cand.contains("裁判所") {
                    case_name = cand.to_string();
                }
            }
        }

        if MAJOR_SECTION_TITLES.contains(&collapsed.as_str()) {
            if collapsed == "主文" {
                seen_shubun = true;
                in_body = true;
            } else if matches!(
                collapsed.as_str(),
                "理由" | "事実及び理由" | "事実並びに理由" | "裁判要旨" | "判示事項"
            ) {
                in_body = true;
            }
            continue;
        }

        if !in_body {
            if META_LINE_PREFIXES.iter().any(|p| collapsed.starts_with(p)) {
                continue;
            }
            let c_len = collapsed.chars().count();
            if idx < 30
                && (collapsed.contains("判決")
                    || collapsed.contains("決定")
                    || collapsed.contains("令和")
                    || collapsed.contains("平成")
                    || collapsed.contains("昭和"))
                && c_len < 42
            {
                continue;
            }
            if !seen_shubun && idx < 35 && c_len <= 12 {
                continue;
            }
        }

        if collapsed.chars().count() <= 1 {
            continue;
        }
        if META_LINE_PREFIXES.iter().any(|p| collapsed.starts_with(p)) {
            continue;
        }

        let clean_line = space_re().replace_all(stripped, " ").trim().to_string();
        let cl_chars = clean_line.chars().count();
        if cl_chars <= 2 {
            continue;
        }
        summary_parts.push(clean_line);
        summary_len += cl_chars;
        if summary_len >= max_summary_len {
            break;
        }
    }

    if decision_type.is_empty() {
        let sym = case_symbol_re()
            .captures(case_no)
            .and_then(|c| c.get(1).map(|m| m.as_str().trim()))
            .unwrap_or("");
        let head_1500: String = raw_text.chars().take(1500).collect();
        let tail_1200: String = {
            let total_chars = raw_text.chars().count();
            raw_text
                .chars()
                .skip(total_chars.saturating_sub(1200))
                .collect()
        };
        if DECISION_ORDER_SYMBOLS.contains(&sym)
            || head_1500.contains("小法廷決定")
            || case_name.contains("決定")
        {
            decision_type = "決定".to_string();
        } else if head_1500.contains("判決") || tail_1200.contains("判決") {
            decision_type = "判決".to_string();
        } else if tail_1200.contains("決定") {
            decision_type = "決定".to_string();
        } else if head_1500.contains("命令") {
            decision_type = "命令".to_string();
        } else {
            decision_type = "判決".to_string();
        }
    }

    let joined = summary_parts.concat();
    let mut summary = space_re().replace_all(&joined, " ").trim().to_string();
    if summary.chars().count() > max_summary_len {
        let trunc: String = summary
            .chars()
            .take(max_summary_len.saturating_sub(1))
            .collect();
        summary = format!("{}…", trunc.trim_end());
    }

    (decision_type, case_name, summary)
}

// ---------------------------------------------------------------------------
// Statutory Citation Extraction Engine
// ---------------------------------------------------------------------------

#[inline]
fn is_kanji(ch: char) -> bool {
    let code = ch as u32;
    (0x4E00..=0x9FFF).contains(&code) || (0x3400..=0x4DBF).contains(&code) || matches!(ch, '々' | 'ヶ')
}

#[inline]
fn is_ascii_or_fw_alnum(ch: char) -> bool {
    let code = ch as u32;
    (0x30..=0x39).contains(&code)
        || (0x41..=0x5A).contains(&code)
        || (0x61..=0x7A).contains(&code)
        || (0xFF10..=0xFF19).contains(&code)
        || (0xFF21..=0xFF3A).contains(&code)
        || (0xFF41..=0xFF5A).contains(&code)
}

/// Enforce non-kanji prefix boundary to prevent suffix false positives
/// (`健康保険法` -> `保険法`, `行政機関個人情報保護法` -> `個人情報保護法`, `方法1条` -> `法`).
fn has_valid_law_prefix_boundary(text: &str, byte_start: usize, matched_title: &str) -> bool {
    if byte_start == 0 {
        return true;
    }
    let prefix = &text[..byte_start];
    let Some(prev_ch) = prefix.chars().next_back() else {
        return true;
    };

    if matched_title == "個人情報の保護に関する法律" && prefix.ends_with("保有する") {
        return false;
    }

    if matched_title.chars().count() == 1 {
        let code = prev_ch as u32;
        if is_kanji(prev_ch) || (0x30A0..=0x30FF).contains(&code) || is_ascii_or_fw_alnum(prev_ch)
        {
            return false;
        }
        return true;
    }

    if is_kanji(prev_ch) {
        for mod_prefix in ALLOWED_MODIFIER_PREFIXES {
            if prefix.ends_with(mod_prefix) {
                return true;
            }
        }
        return false;
    }

    true
}

/// Given `text[..close_byte_end]` ends with `'）'` or `')'`, walk backwards up to 160 chars
/// to find the UTF-8 byte index of the matching open paren `'（'` or `'('`.
fn find_matching_open_paren(text: &str, close_byte_start: usize) -> Option<usize> {
    let close_ch = text[close_byte_start..].chars().next()?;
    let open_ch = if close_ch == '）' { '（' } else { '(' };
    let close_end = close_byte_start + close_ch.len_utf8();

    let mut depth = 0usize;
    let mut visited = 0usize;
    for (b_pos, ch) in text[..close_end].char_indices().rev() {
        if ch == close_ch {
            depth += 1;
        } else if ch == open_ch {
            depth -= 1;
            if depth == 0 {
                return Some(b_pos);
            }
        }
        visited += 1;
        if visited > 160 {
            break;
        }
    }
    None
}

fn parse_article_key_parts(art_num_str: &str, branches_str: &str) -> Option<String> {
    let main_n = kanji_to_int(art_num_str)?;
    if main_n <= 0 || main_n > 5000 {
        return None;
    }
    let mut parts = vec![main_n.to_string()];
    if !branches_str.is_empty() {
        for seg in branch_split_re().split(branches_str) {
            if seg.is_empty() {
                continue;
            }
            let sub_n = kanji_to_int(seg)?;
            if sub_n <= 0 || sub_n > 500 {
                return None;
            }
            parts.push(sub_n.to_string());
        }
    }
    Some(parts.join("-"))
}

fn trim_trailing_ws_byte(text: &str, mut byte_pos: usize) -> usize {
    while byte_pos > 0 {
        let Some(ch) = text[..byte_pos].chars().next_back() else {
            break;
        };
        if matches!(ch, ' ' | '\t' | '　') {
            byte_pos -= ch.len_utf8();
        } else {
            break;
        }
    }
    byte_pos
}

#[derive(Debug, Clone)]
struct ResolvedLawPrefix {
    start_byte: usize,
    law_path: String,
    law_title: String,
}

/// Thread-safe statutory citation resolver & verifier against `data/japan-law`.
#[derive(Debug)]
pub struct CaselawCitationResolver {
    base_idx: Arc<LawCatalogIndex>,
    trie: ReverseTrie,
    by_title: HashMap<String, String>,
}

impl CaselawCitationResolver {
    pub fn new(catalog: Arc<LawCatalogIndex>) -> Self {
        let mut trie = ReverseTrie::new();
        let mut by_title = catalog.by_title.clone();
        let stopwords = generic_law_stopwords();

        // Register inner titles for era-prefixed laws
        for (lp, info) in catalog.entries() {
            let raw_title = info.title.trim();
            if let Some(em) = era_prefixed_title_re().captures(raw_title) {
                let inner = em.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                if inner.chars().count() >= 2 && !by_title.contains_key(inner) {
                    by_title.insert(inner.to_string(), lp.clone());
                }
            }
        }

        // Insert all catalog titles into reverse trie
        for (title, lp) in &by_title {
            if title.chars().count() >= 2 && (title == "憲法" || !stopwords.contains(title.as_str()))
            {
                trie.insert(title, lp);
            }
        }

        // Register title-targeted standard legal abbreviations
        for &(abbr, official_title) in COMMON_LAW_ABBREVS {
            if let Some(target_lp) = by_title.get(official_title).cloned() {
                if !by_title.contains_key(abbr) {
                    by_title.insert(abbr.to_string(), target_lp.clone());
                    trie.insert(abbr, &target_lp);
                }
            }
        }

        // Register path-targeted aliases
        for &(abbr, target_lp) in COMMON_LAW_PATH_ABBREVS {
            if catalog.contains_law(target_lp) && !by_title.contains_key(abbr) {
                by_title.insert(abbr.to_string(), target_lp.to_string());
                trie.insert(abbr, target_lp);
            }
        }

        Self {
            base_idx: catalog,
            trie,
            by_title,
        }
    }

    pub fn from_entries(entries: &[CatalogEntry]) -> Self {
        Self::new(Arc::new(LawCatalogIndex::new(entries)))
    }

    pub fn get_law_title(&self, law_path: &str) -> String {
        self.base_idx
            .get_title(law_path)
            .filter(|t| !t.is_empty())
            .unwrap_or(law_path)
            .to_string()
    }

    pub fn lookup_law_num(&self, raw_law_num: &str) -> Option<&str> {
        self.base_idx.lookup_law_num(raw_law_num)
    }

    pub fn resolve_article_file(
        &self,
        law_path: &str,
        article_key: &str,
        is_suppl: bool,
    ) -> Option<String> {
        let dir_idx = self.base_idx.get_dir_index(law_path)?;
        dir_idx
            .resolve_key(article_key, is_suppl, None)
            .map(|s| s.to_string())
    }

    fn match_trie_with_boundary<'a>(
        &'a self,
        text: &'a str,
        byte_end: usize,
    ) -> Option<(usize, &'a str, &'a str)> {
        for (start_b, matched, lp) in self.trie.matches_ending_at(text, byte_end) {
            if has_valid_law_prefix_boundary(text, start_b, matched) {
                return Some((start_b, matched, lp));
            }
        }
        None
    }

    fn match_law_title_at<'a>(
        &'a self,
        text: &'a str,
        byte_end: usize,
        local_aliases: &'a [(String, String)],
    ) -> Option<(usize, &'a str, &'a str)> {
        let mut best = self.match_trie_with_boundary(text, byte_end);

        for (alias, lp) in local_aliases {
            let alen_bytes = alias.len();
            if alen_bytes > byte_end {
                continue;
            }
            let start_b = byte_end - alen_bytes;
            if !text.is_char_boundary(start_b) || &text[start_b..byte_end] != alias.as_str() {
                continue;
            }
            let alen_chars = alias.chars().count();
            if alen_chars == 1 && best.is_some() {
                continue;
            }
            if !has_valid_law_prefix_boundary(text, start_b, alias) {
                continue;
            }
            let take = match best {
                None => true,
                Some((_, best_str, _)) => alen_chars >= best_str.chars().count(),
            };
            if take {
                best = Some((start_b, &text[start_b..byte_end], lp.as_str()));
                break;
            }
        }

        best
    }

    /// Extract in-judgment law aliases like `労働基準法（以下「法」という。）`.
    pub fn extract_local_aliases(&self, text: &str) -> Vec<(String, String)> {
        let mut aliases: HashMap<String, String> = HashMap::new();

        for caps in alias_decl_re().captures_iter(text) {
            let full = caps.get(0).unwrap();
            let alias = caps.name("alias").map(|m| m.as_str().trim()).unwrap_or("");
            if alias.is_empty() || alias.chars().count() > 24 {
                continue;
            }

            // Scan backwards up to 120 chars for enclosing `（` or `(`
            let mut open_pos: Option<usize> = None;
            let mut depth = 0usize;
            let mut visited = 0usize;
            for (b_pos, ch) in text[..full.start()].char_indices().rev() {
                if ch == '）' || ch == ')' {
                    depth += 1;
                } else if ch == '（' || ch == '(' {
                    if depth == 0 {
                        open_pos = Some(b_pos);
                        break;
                    }
                    depth -= 1;
                }
                visited += 1;
                if visited >= 120 {
                    break;
                }
            }

            let Some(op) = open_pos else {
                continue;
            };
            let open_ch_len = text[op..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            let paren_body = &text[op + open_ch_len..full.end()];
            let before_pos = trim_trailing_ws_byte(text, op);

            let mut law_path: Option<String> = self
                .match_trie_with_boundary(text, before_pos)
                .map(|(_, _, lp)| lp.to_string());

            let is_amend_paren = AMENDMENT_PAREN_MARKERS
                .iter()
                .any(|mk| paren_body.contains(mk));
            if !is_amend_paren {
                if let Some(ln) = law_num_re().find(paren_body) {
                    if let Some(num_lp) = self.lookup_law_num(ln.as_str()) {
                        law_path = Some(num_lp.to_string());
                    }
                }
            }

            if law_path.is_none() && before_pos > 0 {
                if let Some(prev_ch) = text[..before_pos].chars().next_back() {
                    if prev_ch == '）' || prev_ch == ')' {
                        let close_b = before_pos - prev_ch.len_utf8();
                        if let Some(prev_open) = find_matching_open_paren(text, close_b) {
                            let prev_open_len = text[prev_open..]
                                .chars()
                                .next()
                                .map(|c| c.len_utf8())
                                .unwrap_or(1);
                            let prev_body = &text[prev_open + prev_open_len..close_b];
                            let prev_before = trim_trailing_ws_byte(text, prev_open);
                            if let Some((_, _, lp)) =
                                self.match_trie_with_boundary(text, prev_before)
                            {
                                law_path = Some(lp.to_string());
                            }
                            if !AMENDMENT_PAREN_MARKERS
                                .iter()
                                .any(|mk| prev_body.contains(mk))
                            {
                                if let Some(ln2) = law_num_re().find(prev_body) {
                                    if let Some(num_lp2) = self.lookup_law_num(ln2.as_str()) {
                                        law_path = Some(num_lp2.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if let Some(lp) = law_path {
                aliases.entry(alias.to_string()).or_insert(lp);
            }
        }

        let mut list: Vec<(String, String)> = aliases.into_iter().collect();
        list.sort_by(|a, b| {
            b.0.chars()
                .count()
                .cmp(&a.0.chars().count())
                .then_with(|| a.0.cmp(&b.0))
        });
        list
    }

    fn resolve_law_prefix_before(
        &self,
        text: &str,
        byte_pos: usize,
        local_aliases: &[(String, String)],
        last_law_path: Option<&str>,
    ) -> Option<ResolvedLawPrefix> {
        let p = trim_trailing_ws_byte(text, byte_pos);
        if p == 0 {
            return None;
        }

        // 1. `同法`
        let doho_len = "同法".len();
        if text[..p].ends_with("同法") {
            let lcp = last_law_path?;
            return Some(ResolvedLawPrefix {
                start_byte: p - doho_len,
                law_path: lcp.to_string(),
                law_title: self.get_law_title(lcp),
            });
        }

        // 2. Optional parenthetical directly before article
        if let Some(prev_ch) = text[..p].chars().next_back() {
            if prev_ch == '）' || prev_ch == ')' {
                let close_b = p - prev_ch.len_utf8();
                if let Some(open_idx) = find_matching_open_paren(text, close_b) {
                    let open_len = text[open_idx..]
                        .chars()
                        .next()
                        .map(|c| c.len_utf8())
                        .unwrap_or(1);
                    let paren_body = &text[open_idx + open_len..close_b];
                    let before_paren = trim_trailing_ws_byte(text, open_idx);

                    let hit = self.match_law_title_at(text, before_paren, local_aliases);
                    let is_amend_paren = AMENDMENT_PAREN_MARKERS
                        .iter()
                        .any(|mk| paren_body.contains(mk));
                    let doho_before =
                        text[..before_paren].ends_with("同法") && last_law_path.is_some();

                    let mut law_path: Option<String> = hit
                        .map(|(_, _, lp)| lp.to_string())
                        .or_else(|| {
                            if doho_before {
                                last_law_path.map(|s| s.to_string())
                            } else {
                                None
                            }
                        });
                    let mut span_start: Option<usize> = hit.map(|(sb, _, _)| sb).or_else(|| {
                        if doho_before {
                            Some(before_paren - doho_len)
                        } else {
                            None
                        }
                    });

                    if !is_amend_paren {
                        if let Some(ln) = law_num_re().find(paren_body) {
                            if let Some(num_lp) = self.lookup_law_num(ln.as_str()) {
                                law_path = Some(num_lp.to_string());
                                if span_start.is_none() {
                                    span_start = Some(open_idx);
                                }
                            }
                        }
                    }

                    if let (Some(lp), Some(sb)) = (law_path, span_start) {
                        return Some(ResolvedLawPrefix {
                            start_byte: sb,
                            law_title: self.get_law_title(&lp),
                            law_path: lp,
                        });
                    }
                }
                return None;
            }
        }

        // 3. Direct law title / abbreviation / local alias ending at `p`
        if let Some((sb, _, lp)) = self.match_law_title_at(text, p, local_aliases) {
            return Some(ResolvedLawPrefix {
                start_byte: sb,
                law_title: self.get_law_title(lp),
                law_path: lp.to_string(),
            });
        }

        None
    }

    /// Join PDF hard-wrapped lines without gluing section headings onto following law names.
    fn join_wrapped_lines_safely(raw_text: &str) -> String {
        let stripped_lines: Vec<&str> = raw_text
            .lines()
            .map(|ln| {
                let s = ln.trim();
                if s.is_empty() || page_marker_re().is_match(s) {
                    ""
                } else {
                    s
                }
            })
            .collect();

        let mut out = String::with_capacity(raw_text.len());
        let n = stripped_lines.len();
        for (i, &s) in stripped_lines.iter().enumerate() {
            if s.is_empty() {
                out.push('\n');
                continue;
            }
            out.push_str(s);
            if i + 1 >= n {
                continue;
            }
            let nxt = stripped_lines[i + 1];
            if nxt.is_empty() {
                continue;
            }
            let s_chars = s.chars().count();
            let last_ch = s.chars().last().unwrap();
            if s_chars <= 1 || last_ch == '。' {
                out.push('\n');
                continue;
            }
            if s_chars >= 24 {
                continue;
            }
            let first_nxt = nxt.chars().next().unwrap();
            if (LAW_END_CHARS_STR.contains(last_ch) || NUM_CHARS_STR.contains(last_ch))
                && (CIT_CONT_CHARS_STR.contains(first_nxt) || NUM_CHARS_STR.contains(first_nxt))
            {
                continue;
            }
            out.push('\n');
        }
        out
    }

    /// Ultra-fast citation extraction for bulk PostgreSQL indexing.
    ///
    /// Bridges PDF soft line wraps after stripping page markers.
    /// Returns `{(law_path, target_file_or_empty): occurrence_count}`.
    pub fn extract_citations_for_index(&self, raw_text: &str) -> HashMap<(String, String), i32> {
        if !raw_text.contains('条') {
            return HashMap::new();
        }
        let joined = Self::join_wrapped_lines_safely(raw_text);
        let local_aliases = self.extract_local_aliases(&joined);
        let mut counts: HashMap<(String, String), i32> = HashMap::new();

        let mut last_law_path: Option<String> = None;
        let mut last_citation_end: Option<usize> = None;

        for caps in article_expr_re().captures_iter(&joined) {
            let full = caps.get(0).unwrap();
            let art_start = full.start();
            let art_end = full.end();

            let branches = caps.name("branches").map(|m| m.as_str()).unwrap_or("");
            if branches.is_empty()
                && caps.name("para_num").is_none()
                && caps.name("item_num").is_none()
            {
                if let Some(next_ch) = joined[art_end..].chars().next() {
                    if BAD_AFTER_JO.contains(next_ch) {
                        continue;
                    }
                }
            }

            let art_num_str = caps.name("art_num").map(|m| m.as_str()).unwrap_or("");
            let Some(art_key) = parse_article_key_parts(art_num_str, branches) else {
                continue;
            };
            let is_suppl = caps.name("suppl").is_some();

            let prefix = self.resolve_law_prefix_before(
                &joined,
                art_start,
                &local_aliases,
                last_law_path.as_deref(),
            );
            let mut law_path: Option<String> = None;
            if let Some(p) = prefix {
                law_path = Some(p.law_path);
            } else if let (Some(ref lcp), Some(lce)) = (&last_law_path, last_citation_end) {
                if art_start >= lce {
                    let gap = &joined[lce..art_start];
                    if gap.chars().count() <= 16 && chain_sep_re().is_match(gap) {
                        law_path = Some(lcp.clone());
                    }
                }
            }

            let Some(lp) = law_path else {
                continue;
            };

            let target_file = self
                .resolve_article_file(&lp, &art_key, is_suppl)
                .unwrap_or_default();
            *counts.entry((lp.clone(), target_file)).or_insert(0) += 1;

            last_law_path = Some(lp);
            last_citation_end = Some(art_end);
        }

        counts
    }

    /// Full line-preserving judgment parser for `GET /api/case` (and Compliance Checker).
    ///
    /// Guarantees exact **Unicode scalar char** `(start, end)` offsets with zero overlaps.
    pub fn parse_case_detail(
        &self,
        raw_text: &str,
    ) -> (Vec<CaseSection>, Vec<CaseLine>, Vec<CitedStatute>) {
        let sanitized = sanitize_case_text(raw_text);
        let raw_lines: Vec<&str> = sanitized.lines().collect();

        let joined_for_alias = Self::join_wrapped_lines_safely(&sanitized);
        let local_aliases = self.extract_local_aliases(&joined_for_alias);
        let (vert_sec, vert_dec) = find_vertical_headings(&raw_lines);

        type CitedDedupKey = (Option<String>, Option<String>, Option<String>, Option<i32>);
        let mut sections: Vec<CaseSection> = Vec::new();
        let mut case_lines: Vec<CaseLine> = Vec::with_capacity(raw_lines.len());
        let mut agg: HashMap<CitedDedupKey, CitedStatute> = HashMap::new();

        let mut last_law_path: Option<String> = None;
        let mut last_article_key: Option<String> = None;
        let mut last_is_suppl = false;
        let mut last_target_file: Option<String> = None;
        let mut prev_nonblank_stripped = String::new();
        let mut in_body = false;

        for (idx, &line) in raw_lines.iter().enumerate() {
            let line_no = (idx + 1) as i32;
            let stripped = line.trim();

            if stripped.is_empty() {
                case_lines.push(CaseLine {
                    line_no,
                    text: line.to_string(),
                    kind: CaseLineKind::Blank,
                    spans: Vec::new(),
                });
                continue;
            }

            let collapsed = collapse_spaces(stripped);
            let mut kind = CaseLineKind::Paragraph;

            if let Some(&(v_title, span_len)) = vert_sec.get(&idx) {
                kind = CaseLineKind::Section;
                in_body = true;
                if span_len > 0 {
                    sections.push(CaseSection {
                        title: v_title.to_string(),
                        line_no,
                        level: 1,
                    });
                }
            } else if vert_dec.contains_key(&idx) {
                kind = CaseLineKind::Heading;
            } else if page_marker_re().is_match(stripped) {
                kind = CaseLineKind::Meta;
            } else if MAJOR_SECTION_TITLES.contains(&collapsed.as_str()) {
                kind = CaseLineKind::Section;
                in_body = true;
                sections.push(CaseSection {
                    title: collapsed.clone(),
                    line_no,
                    level: 1,
                });
            } else if DECISION_TYPE_TOKENS.contains(&collapsed.as_str()) && idx < 35 {
                kind = CaseLineKind::Heading;
            } else if !in_body
                && idx < 45
                && (META_LINE_PREFIXES.iter().any(|p| collapsed.starts_with(p))
                    || collapsed.contains("判決言渡")
                    || collapsed.contains("口頭弁論終結"))
            {
                kind = CaseLineKind::Meta;
            } else if in_body
                && subsection_level2_re().is_match(stripped)
                && stripped.chars().count() <= 46
            {
                kind = CaseLineKind::Heading;
                let clean_title = space_re().replace_all(stripped, " ").trim().to_string();
                sections.push(CaseSection {
                    title: clean_title,
                    line_no,
                    level: 2,
                });
            } else if in_body && youshi_re().is_match(stripped) {
                kind = CaseLineKind::Heading;
            } else if !in_body
                && idx < 10
                && (collapsed.contains("事件")
                    || collapsed.contains("令和")
                    || collapsed.contains("平成")
                    || collapsed.contains("昭和"))
                && collapsed.chars().count() <= 64
            {
                kind = CaseLineKind::Meta;
            }

            let mut spans: Vec<RefSpan> = Vec::new();
            if !matches!(kind, CaseLineKind::Meta | CaseLineKind::Section)
                && (line.contains('条')
                    || line.contains('同')
                    || (last_law_path.is_some() && line.contains('項')))
            {
                let span_records = self.extract_line_spans(
                    line,
                    &prev_nonblank_stripped,
                    &local_aliases,
                    &mut last_law_path,
                    &mut last_article_key,
                    &mut last_is_suppl,
                    &mut last_target_file,
                );

                for (sp, sp_art_key, sp_is_suppl) in span_records {
                    let art_num_label = sp_art_key
                        .as_deref()
                        .map(|ak| article_key_to_kanji(ak, sp_is_suppl));
                    let dedup_key = (
                        sp.target_law.clone(),
                        sp.target_file.clone(),
                        if sp.target_file.is_some() {
                            None
                        } else {
                            art_num_label.clone()
                        },
                        sp.target_para,
                    );

                    if let Some(entry) = agg.get_mut(&dedup_key) {
                        entry.occurrences += 1;
                        if let Some(ref lt) = sp.target_law_title {
                            if !sp.text.contains('（')
                                && !sp.text.contains('(')
                                && sp.text.starts_with(lt.as_str())
                                && !entry.text.starts_with(lt.as_str())
                            {
                                entry.text = sp.text.clone();
                            }
                        }
                    } else {
                        let mut display_text = sp.text.clone();
                        if let Some(ref lt) = sp.target_law_title {
                            let needs_clean = display_text.starts_with("同法")
                                || display_text.starts_with("同条")
                                || display_text.contains('（')
                                || display_text.contains('(')
                                || (!display_text
                                    .chars()
                                    .any(|c| matches!(c, '法' | '令' | '則' | '規' | '憲'))
                                    && art_num_label.is_some());
                            if needs_clean {
                                let mut suffix = art_num_label.clone().unwrap_or_default();
                                if let Some(tp) = sp.target_para {
                                    suffix.push_str(&format!("第{}項", tp));
                                }
                                if !suffix.is_empty() {
                                    display_text = format!("{}{}", lt, suffix);
                                }
                            }
                        }
                        agg.insert(
                            dedup_key,
                            CitedStatute {
                                text: display_text,
                                target_law: sp.target_law.clone(),
                                target_law_title: sp.target_law_title.clone(),
                                target_file: sp.target_file.clone(),
                                target_article_num: art_num_label,
                                target_para: sp.target_para,
                                resolved: sp.resolved,
                                occurrences: 1,
                                first_line_no: line_no,
                                amended_since: false,
                                amendment_count_since: 0,
                                latest_in_force_date: None,
                                predates_history: false,
                            },
                        );
                    }
                    spans.push(sp);
                }
            }

            case_lines.push(CaseLine {
                line_no,
                text: line.to_string(),
                kind,
                spans,
            });
            if kind != CaseLineKind::Meta {
                prev_nonblank_stripped = stripped.to_string();
            }
        }

        let mut cited_statutes: Vec<CitedStatute> = agg.into_values().collect();
        cited_statutes.sort_by_key(|d| {
            (
                if d.resolved { 0u8 } else { 1u8 },
                Reverse(d.occurrences),
                d.first_line_no,
            )
        });

        if sections.len() > 60 {
            let mut lvl1: Vec<CaseSection> =
                sections.iter().filter(|s| s.level == 1).cloned().collect();
            let lvl2: Vec<CaseSection> = sections
                .iter()
                .filter(|s| s.level > 1)
                .take(45)
                .cloned()
                .collect();
            lvl1.extend(lvl2);
            lvl1.sort_by_key(|s| s.line_no);
            sections = lvl1;
        }

        (sections, case_lines, cited_statutes)
    }

    #[allow(clippy::too_many_arguments)]
    fn extract_line_spans(
        &self,
        line: &str,
        prev_line_stripped: &str,
        local_aliases: &[(String, String)],
        last_law_path: &mut Option<String>,
        last_article_key: &mut Option<String>,
        last_is_suppl: &mut bool,
        last_target_file: &mut Option<String>,
    ) -> Vec<(RefSpan, Option<String>, bool)> {
        let cmap = CharMap::new(line);
        let char_len = cmap.char_len();

        enum EvKind {
            Art,
            Dojo,
        }
        let mut events: Vec<(usize, usize, EvKind, regex::Captures<'_>)> = Vec::new();
        for caps in article_expr_re().captures_iter(line) {
            let full = caps.get(0).unwrap();
            events.push((full.start(), full.end(), EvKind::Art, caps));
        }
        for caps in dojo_re().captures_iter(line) {
            let full = caps.get(0).unwrap();
            events.push((full.start(), full.end(), EvKind::Dojo, caps));
        }
        events.sort_by_key(|(s, e, _, _)| (*s, Reverse(*e - *s)));

        // Candidates carry char offsets `(start_char, end_char, RefSpan, art_key, is_suppl)`
        let mut candidates: Vec<(usize, usize, RefSpan, Option<String>, bool)> = Vec::new();
        let mut occupied_end_b = 0usize;
        let mut last_cit_end_on_line_b: Option<usize> = None;

        let line_lead_ws_bytes = line.len() - line.trim_start_matches([' ', '\t', '　']).len();

        for (ev_start, ev_end, ev_kind, m) in events {
            if ev_start < occupied_end_b {
                continue;
            }

            match ev_kind {
                EvKind::Art => {
                    let branches = m.name("branches").map(|x| x.as_str()).unwrap_or("");
                    if branches.is_empty()
                        && m.name("para_num").is_none()
                        && m.name("item_num").is_none()
                    {
                        if let Some(next_ch) = line[ev_end..].chars().next() {
                            if BAD_AFTER_JO.contains(next_ch) {
                                continue;
                            }
                        }
                    }

                    let art_num_str = m.name("art_num").map(|x| x.as_str()).unwrap_or("");
                    let Some(art_key) = parse_article_key_parts(art_num_str, branches) else {
                        continue;
                    };
                    let is_suppl = m.name("suppl").is_some();
                    let para_num = m
                        .name("para_num")
                        .and_then(|x| kanji_to_int(x.as_str()))
                        .map(|v| v as i32);
                    let item_num = m.name("item_num").map(|x| x.as_str().to_string());

                    let prefix = self.resolve_law_prefix_before(
                        line,
                        ev_start,
                        local_aliases,
                        last_law_path.as_deref(),
                    );
                    let mut span_start_b = ev_start;
                    let mut law_path: Option<String> = None;
                    let mut law_title: Option<String> = None;

                    if let Some(p) = prefix.filter(|p| p.start_byte >= occupied_end_b) {
                        span_start_b = p.start_byte;
                        law_path = Some(p.law_path);
                        law_title = Some(p.law_title);
                    } else if let (Some(lcp), Some(lce)) =
                        (last_law_path.as_ref(), last_cit_end_on_line_b)
                    {
                        if ev_start >= lce {
                            let gap = &line[lce..ev_start];
                            if gap.chars().count() <= 16 && chain_sep_re().is_match(gap) {
                                law_path = Some(lcp.clone());
                                law_title = Some(self.get_law_title(lcp));
                            }
                        }
                    } else if ev_start == line_lead_ws_bytes && !prev_line_stripped.is_empty() {
                        if let Some(prev_prefix) = self.resolve_law_prefix_before(
                            prev_line_stripped,
                            prev_line_stripped.len(),
                            local_aliases,
                            last_law_path.as_deref(),
                        ) {
                            law_path = Some(prev_prefix.law_path);
                            law_title = Some(prev_prefix.law_title);
                        } else if let Some(ref lcp) = last_law_path {
                            if prev_line_stripped
                                .chars()
                                .last()
                                .map(|c| matches!(c, '、' | '，' | '・'))
                                .unwrap_or(false)
                            {
                                law_path = Some(lcp.clone());
                                law_title = Some(self.get_law_title(lcp));
                            }
                        }
                    }

                    let Some(lp) = law_path else {
                        continue;
                    };

                    let target_file = self.resolve_article_file(&lp, &art_key, is_suppl);
                    let resolved = target_file.is_some();
                    let s_char = cmap.byte_to_char(span_start_b);
                    let e_char = cmap.byte_to_char(ev_end);
                    let title_str = law_title.unwrap_or_else(|| self.get_law_title(&lp));

                    let span = RefSpan {
                        span_type: RefSpanType::Reference,
                        start: s_char,
                        end: e_char,
                        text: line[span_start_b..ev_end].to_string(),
                        target_law: Some(lp.clone()),
                        target_law_title: Some(title_str.clone()),
                        target_file: target_file.clone(),
                        target_para: para_num,
                        target_item: item_num,
                        resolved,
                        ref_kind: RefKind::CrossLaw,
                    };
                    candidates.push((s_char, e_char, span, Some(art_key.clone()), is_suppl));
                    occupied_end_b = ev_end;
                    last_cit_end_on_line_b = Some(ev_end);
                    *last_law_path = Some(lp.clone());
                    *last_article_key = Some(art_key.clone());
                    *last_is_suppl = is_suppl;
                    *last_target_file = target_file.clone();

                    // Chained paragraphs (`39条1項、2項`)
                    if para_num.is_some() {
                        let mut cur_pos = ev_end;
                        while cur_pos < line.len() {
                            let Some(pm) = chain_para_re().captures(&line[cur_pos..]) else {
                                break;
                            };
                            let Some(st_m) = pm.name("span_text") else {
                                break;
                            };
                            let p_start_b = cur_pos + st_m.start();
                            let p_end_b = cur_pos + st_m.end();
                            let p_val = pm
                                .name("para_num")
                                .and_then(|x| kanji_to_int(x.as_str()))
                                .map(|v| v as i32);
                            let i_val = pm.name("item_num").map(|x| x.as_str().to_string());
                            if p_val.is_none() || p_start_b < occupied_end_b {
                                break;
                            }
                            let ps_char = cmap.byte_to_char(p_start_b);
                            let pe_char = cmap.byte_to_char(p_end_b);
                            let p_span = RefSpan {
                                span_type: RefSpanType::Reference,
                                start: ps_char,
                                end: pe_char,
                                text: line[p_start_b..p_end_b].to_string(),
                                target_law: Some(lp.clone()),
                                target_law_title: Some(title_str.clone()),
                                target_file: target_file.clone(),
                                target_para: p_val,
                                target_item: i_val,
                                resolved,
                                ref_kind: RefKind::CrossLaw,
                            };
                            candidates.push((
                                ps_char,
                                pe_char,
                                p_span,
                                Some(art_key.clone()),
                                is_suppl,
                            ));
                            occupied_end_b = p_end_b;
                            last_cit_end_on_line_b = Some(p_end_b);
                            cur_pos = p_end_b;
                        }
                    }
                }
                EvKind::Dojo => {
                    let (Some(lcp), Some(lak)) =
                        (last_law_path.as_ref(), last_article_key.as_ref())
                    else {
                        continue;
                    };
                    let para_num = m
                        .name("para_num")
                        .and_then(|x| kanji_to_int(x.as_str()))
                        .map(|v| v as i32);
                    let item_num = m.name("item_num").map(|x| x.as_str().to_string());
                    let resolved = last_target_file.is_some();
                    let s_char = cmap.byte_to_char(ev_start);
                    let e_char = cmap.byte_to_char(ev_end);
                    let span = RefSpan {
                        span_type: RefSpanType::Reference,
                        start: s_char,
                        end: e_char,
                        text: line[ev_start..ev_end].to_string(),
                        target_law: Some(lcp.clone()),
                        target_law_title: Some(self.get_law_title(lcp)),
                        target_file: last_target_file.clone(),
                        target_para: para_num,
                        target_item: item_num,
                        resolved,
                        ref_kind: RefKind::CrossLaw,
                    };
                    candidates.push((s_char, e_char, span, Some(lak.clone()), *last_is_suppl));
                    occupied_end_b = ev_end;
                    last_cit_end_on_line_b = Some(ev_end);
                }
            }
        }

        candidates.sort_by_key(|(s, e, _, _, _)| (*s, Reverse(*e)));
        let mut spans_out: Vec<(RefSpan, Option<String>, bool)> = Vec::with_capacity(candidates.len());
        let mut prev_end = 0usize;
        for (s_start, s_end, sp, ak, sup) in candidates {
            if s_start < prev_end || s_end > char_len || s_start >= s_end {
                continue;
            }
            spans_out.push((sp, ak, sup));
            prev_end = s_end;
        }

        // Prevent unused field warning on `by_title` while keeping it available for lookups
        let _ = &self.by_title;

        spans_out
    }

    pub fn lookup_title_or_abbrev(&self, title: &str) -> Option<&str> {
        self.by_title.get(title.trim()).map(|s| s.as_str())
    }
}

/// Optional helper returning the canonical list of court group keys in display order.
pub fn court_group_order() -> &'static [&'static str] {
    &["supreme", "ip_high", "high", "district", "summary", "other"]
}

/// Convenience helper: map a set of court names to `(group, label)` deduplicated.
pub fn unique_court_groups<'a>(courts: impl IntoIterator<Item = &'a str>) -> HashSet<&'static str> {
    courts.into_iter().map(|c| classify_court_group(c).0).collect()
}
