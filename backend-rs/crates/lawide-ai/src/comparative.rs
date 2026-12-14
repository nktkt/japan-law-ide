//! Feature 10: Bilingual JP/EN Legal Glossary, Official Translations & Comparative Global Law Service.
//!
//! 1:1 Rust port of `backend/app/services/comparative_service.py`:
//! - Loads 307 MOJ Standard Legal Terms, 55 official English Japanese Law titles,
//!   and 31 curated flagship bilingual article translations from `legal_glossary_en.json`.
//! - Performs O(N) leftmost-longest glossary extraction via `aho-corasick`.
//! - Connects to `https://global-law.lexifina.com/v1/` backed by PostgreSQL `global_law_cache`
//!   (with stale-if-error & graceful offline fallback, YAML frontmatter stripping, and strict SSRF validation).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use parking_lot::RwLock;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;

use crate::http_client::{
    build_http_client, read_error_body_snippet, read_response_text_limited,
    MAX_GLOBAL_LAW_BODY_BYTES,
};
use lawide_models::{
    is_loopback_url, validate_global_law_path, validate_jurisdiction_id, validate_optional_date,
    AppError, AppResult, BilingualArticleResponse, BilingualGlossaryTerm, BilingualParagraphPair,
    ComparativeJurisdiction, ComparativeJurisdictionsResponse, ComparativePreset,
    ComparativePresetsResponse, ComparativeProvisionResponse, ComparativeSearchHit,
    ComparativeSearchResponse, ParagraphKind, ParsedArticleResult,
};
use lawide_parser::{parse_article_with_options, LawCatalogIndex};

pub const GLOBAL_LAW_API_BASE: &str = "https://global-law.lexifina.com/v1";
pub const TTL_JURISDICTIONS_SEC: i64 = 7 * 86_400;
pub const TTL_SEARCH_SEC: i64 = 7 * 86_400;
pub const TTL_PROVISION_SEC: i64 = 30 * 86_400;

const GLOBAL_LAW_USER_AGENT: &str = "JapanLawIDE/1.0 (+https://github.com/lexifina/global-law)";
const GLOBAL_LAW_TIMEOUT_SECS: u64 = 12;

fn frontmatter_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?s)^---\r?\n.*?\r?\n---\r?\n*").unwrap())
}

fn art_num_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(附則)?第([一二三四五六七八九十百千〇零０-９0-9]+)条((?:の[一二三四五六七八九十百千〇零０-９0-9]+)*)$")
            .unwrap()
    })
}

// ---------------------------------------------------------------------------
// Curated Major Comparative Law Jurisdictions (22 jurisdictions)
// ---------------------------------------------------------------------------

struct JurisdictionMeta {
    id: &'static str,
    label_ja: &'static str,
    label_en: &'static str,
    flag: &'static str,
    region: &'static str,
}

const CURATED_JURISDICTIONS: &[JurisdictionMeta] = &[
    JurisdictionMeta { id: "united-states", label_ja: "アメリカ合衆国", label_en: "United States", flag: "🇺🇸", region: "北米" },
    JurisdictionMeta { id: "european-union", label_ja: "欧州連合 (EU)", label_en: "European Union", flag: "🇪🇺", region: "欧州" },
    JurisdictionMeta { id: "germany", label_ja: "ドイツ", label_en: "Germany", flag: "🇩🇪", region: "欧州" },
    JurisdictionMeta { id: "united-kingdom", label_ja: "イギリス", label_en: "United Kingdom", flag: "🇬🇧", region: "欧州" },
    JurisdictionMeta { id: "france", label_ja: "フランス", label_en: "France", flag: "🇫🇷", region: "欧州" },
    JurisdictionMeta { id: "south-korea", label_ja: "韓国", label_en: "South Korea", flag: "🇰🇷", region: "アジア" },
    JurisdictionMeta { id: "taiwan", label_ja: "台湾", label_en: "Taiwan", flag: "🇹🇼", region: "アジア" },
    JurisdictionMeta { id: "china", label_ja: "中国", label_en: "China", flag: "🇨🇳", region: "アジア" },
    JurisdictionMeta { id: "canada", label_ja: "カナダ", label_en: "Canada", flag: "🇨🇦", region: "北米" },
    JurisdictionMeta { id: "australia", label_ja: "オーストラリア", label_en: "Australia", flag: "🇦🇺", region: "オセアニア" },
    JurisdictionMeta { id: "switzerland", label_ja: "スイス", label_en: "Switzerland", flag: "🇨🇭", region: "欧州" },
    JurisdictionMeta { id: "netherlands", label_ja: "オランダ", label_en: "Netherlands", flag: "🇳🇱", region: "欧州" },
    JurisdictionMeta { id: "italy", label_ja: "イタリア", label_en: "Italy", flag: "🇮🇹", region: "欧州" },
    JurisdictionMeta { id: "spain", label_ja: "スペイン", label_en: "Spain", flag: "🇪🇸", region: "欧州" },
    JurisdictionMeta { id: "sweden", label_ja: "スウェーデン", label_en: "Sweden", flag: "🇸🇪", region: "欧州" },
    JurisdictionMeta { id: "austria", label_ja: "オーストリア", label_en: "Austria", flag: "🇦🇹", region: "欧州" },
    JurisdictionMeta { id: "belgium", label_ja: "ベルギー", label_en: "Belgium", flag: "🇧🇪", region: "欧州" },
    JurisdictionMeta { id: "ireland", label_ja: "アイルランド", label_en: "Ireland", flag: "🇮🇪", region: "欧州" },
    JurisdictionMeta { id: "new-zealand", label_ja: "ニュージーランド", label_en: "New Zealand", flag: "🇳🇿", region: "オセアニア" },
    JurisdictionMeta { id: "india", label_ja: "インド", label_en: "India", flag: "🇮🇳", region: "アジア" },
    JurisdictionMeta { id: "brazil", label_ja: "ブラジル", label_en: "Brazil", flag: "🇧🇷", region: "中南米" },
    JurisdictionMeta { id: "japan", label_ja: "日本", label_en: "Japan", flag: "🇯🇵", region: "アジア" },
];

fn lookup_jurisdiction_label_ja(jurisdiction: &str) -> String {
    let lower = jurisdiction.to_ascii_lowercase();
    if let Some(meta) = CURATED_JURISDICTIONS.iter().find(|j| j.id == lower) {
        return meta.label_ja.to_string();
    }
    title_case_slug(&lower)
}

fn title_case_slug(slug: &str) -> String {
    slug.split('-')
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// Flagship Comparative Law Presets (7 live-verified presets)
// ---------------------------------------------------------------------------

pub fn comparative_presets() -> Vec<ComparativePreset> {
    vec![
        ComparativePreset {
            id: "jp-copyright-us-fairuse".into(),
            title: "AI学習・権利制限 ⇄ 米国フェアユース".into(),
            topic: "著作権・AI".into(),
            description: "日本の柔軟な権利制限（著作権法30条の4）と米国著作権法の一般条項フェアユース（17 U.S.C. § 107）を比較。".into(),
            jp_law_path: "act/1970/048".into(),
            jp_file: "art-030-4.md".into(),
            jp_label: "著作権法 第30条の4（非享受目的利用）".into(),
            foreign_jurisdiction: "united-states".into(),
            foreign_flag: "🇺🇸".into(),
            foreign_label: "17 U.S.C. § 107 (Fair Use)".into(),
            foreign_provision_path: "united-states/federal/usc/title-17/107.md".into(),
            comparison_notes: vec![
                "日本法は「思想・感情の享受を目的としない利用」（情報解析・AI学習等）を明文の法定要件で許容し、ただし書で著作権者の利益を不当に害する場合を除外。".into(),
                "米国法は一般条項「フェアユース（§ 107）」を採用し、①利用の目的・性質（変容性）、②著作物の性質、③利用の量・実質性、④市場への影響の4要素を事案ごとに総合衡量。".into(),
                "AI学習の適法性に関し、日本は条文上の予見可能性が高い一方、米国は連邦裁判所の判例形成に委ねられる点が構造的相違。".into(),
            ],
        },
        ComparativePreset {
            id: "jp-appi-eu-gdpr".into(),
            title: "個人情報第三者提供 ⇄ EU GDPR 適法性根拠".into(),
            topic: "プライバシー・データ保護".into(),
            description: "日本の個人情報保護法27条（第三者提供の制限）とEU GDPR第6条（処理の適法性）の規制構造を比較。".into(),
            jp_law_path: "act/2003/057".into(),
            jp_file: "art-027.md".into(),
            jp_label: "個人情報保護法 第27条（第三者提供の制限）".into(),
            foreign_jurisdiction: "european-union".into(),
            foreign_flag: "🇪🇺".into(),
            foreign_label: "EU GDPR Article 6 (Lawfulness of processing)".into(),
            foreign_provision_path: "european-union/union/acts/gdpr/art-006.md".into(),
            comparison_notes: vec![
                "EU GDPR第6条は収集・保管・移転を含む個人データの「処理全般」に対し、同意・契約履行・法的義務・正当な利益等6つの適法性根拠のいずれかを要求。".into(),
                "日本の個人情報保護法は利用目的の特定を基本としつつ、第27条で「第三者提供」に焦点を当て、原則事前同意＋法令例外・オプトアウト・委託・共同利用（5項）を規定。".into(),
                "GDPRの「正当な利益（Art. 6(1)(f)）」に相当する一般的根拠は日本法に存在せず、日本では委託・共同利用構成や学術研究例外が実務上重要な役割を担う。".into(),
            ],
        },
        ComparativePreset {
            id: "jp-civil709-de-bgb823".into(),
            title: "民法709条（不法行為） ⇄ ドイツ BGB § 823".into(),
            topic: "民法・不法行為".into(),
            description: "包括的不法行為主義（日本民法709条）と限定列挙型（ドイツ民法典 BGB § 823）の古典的比較法対比。".into(),
            jp_law_path: "act/1896/089".into(),
            jp_file: "art-709.md".into(),
            jp_label: "民法 第709条（不法行為による損害賠償）".into(),
            foreign_jurisdiction: "germany".into(),
            foreign_flag: "🇩🇪".into(),
            foreign_label: "ドイツ民法典 BGB § 823 (Schadensersatzpflicht)".into(),
            foreign_provision_path: "germany/bund/acts/bund/gesetze/bgb/0823.md".into(),
            comparison_notes: vec![
                "日本民法709条は「権利又は法律上保護される利益」の侵害を広く包摂する一般条項（包括主義）を採用。".into(),
                "ドイツBGB § 823(1)は生命・身体・健康・自由・所有権またはその他の絶対権（sonstiges Recht）を限定列挙し、純粋経済損失の無限定な拡大を抑制（§ 823(2)の保護法規違反で補完）。".into(),
                "日本民法起草時にドイツ草案とフランス民法双方の影響を受けつつ、判例（大学湯事件以降）と平成16年改正で「法律上保護される利益」を明文化した歴史的対比。".into(),
            ],
        },
        ComparativePreset {
            id: "jp-copyright32-uk-fairdealing".into(),
            title: "著作権法32条（引用） ⇄ 英国フェアディーリング".into(),
            topic: "著作権・引用".into(),
            description: "日本の著作権法32条（引用）と英国 Copyright, Designs and Patents Act 1988 s. 30（Fair dealing）を比較。".into(),
            jp_law_path: "act/1970/048".into(),
            jp_file: "art-032.md".into(),
            jp_label: "著作権法 第32条（引用）".into(),
            foreign_jurisdiction: "united-kingdom".into(),
            foreign_flag: "🇬🇧".into(),
            foreign_label: "UK CDPA 1988 s. 30 (Criticism, review, quotation)".into(),
            foreign_provision_path: "united-kingdom/uk/legislation/ukpga/1988/48/section/30.md".into(),
            comparison_notes: vec![
                "日本著作権法32条1項は「公正な慣行に合致」かつ「引用の目的上正当な範囲内」という簡潔な規範を置き、明瞭区別性・主従関係等は判例法理で具体化。".into(),
                "英国CDPA 1988 s. 30は「フェアディーリング」として批評・論評（s.30(1)）、引用（s.30(1ZA)）、時事報道（s.30(2)）を類型ごとに明定し、十分な出所表示を条文上要求。".into(),
                "米国型包括フェアユースと日本型個別制限規定の中間に位置するコモンロー圏の英国法制を直接対比可能。".into(),
            ],
        },
        ComparativePreset {
            id: "jp-lsa39-uk-annualleave".into(),
            title: "労基法39条（年次有給休暇） ⇄ 英国 年次休暇法制".into(),
            topic: "労働法".into(),
            description: "日本の労働基準法39条（年次有給休暇・年5日取得義務）と英国 Work and Families Act 2006 s. 13（Annual leave）を比較。".into(),
            jp_law_path: "act/1947/049".into(),
            jp_file: "art-039.md".into(),
            jp_label: "労働基準法 第39条（年次有給休暇）".into(),
            foreign_jurisdiction: "united-kingdom".into(),
            foreign_flag: "🇬🇧".into(),
            foreign_label: "UK Work and Families Act 2006, s. 13 (Annual leave)".into(),
            foreign_provision_path: "united-kingdom/uk/legislation/ukpga/2006/18/section/13.md".into(),
            comparison_notes: vec![
                "日本労基法39条は6箇月継続勤務＋8割出勤で10日を付与し勤続に応じ最大20日まで段階加算、さらに2019年改正（39条7項）で年5日の使用者による時季指定義務を導入。".into(),
                "英国はWork and Families Act 2006 s. 13等の授権法とWorking Time Regulationsの二層構造で、勤続年数によらず法定年次有給休暇（フルタイム原則5.6週＝28日相当）を規制。".into(),
                "法律本体に詳細な日数表・時間単位年休・時季変更権まで直接書き込む日本法と、大臣規則（regulations）への包括授権を活用する英国法の立法技術の差も鮮明。".into(),
            ],
        },
        ComparativePreset {
            id: "jp-appi2-kr-pipa2".into(),
            title: "個人情報定義（個情法2条） ⇄ 韓国 個人情報保護法2条".into(),
            topic: "東アジア比較法".into(),
            description: "日本の個人情報保護法2条（定義）と韓国 個人情報保護法（개인정보 보호법）第2条の個人情報・仮名情報定義を比較。".into(),
            jp_law_path: "act/2003/057".into(),
            jp_file: "art-002.md".into(),
            jp_label: "個人情報保護法 第2条（定義）".into(),
            foreign_jurisdiction: "south-korea".into(),
            foreign_flag: "🇰🇷".into(),
            foreign_label: "韓国 個人情報保護法 第2条（정의）".into(),
            foreign_provision_path: "south-korea/national/acts/gaeinjeongbo-bohobeop/art-0002.md".into(),
            comparison_notes: vec![
                "日韓ともに「生存する個人に関する情報」かつ「他情報との容易照合・結合性」を個人情報の中核に据える共通構造。".into(),
                "韓国PIPA第2条1号ナは「容易結合性」の判断要素として「他情報の入手可能性、識別に要する時間・費用・技術等を合理的に考慮」と条文に明記。".into(),
                "日本の「仮名加工情報（2条5項）」と韓国の「仮名処理・仮名情報（가명처리）」は、いずれも2020年改正世代で導入されたデータ利活用促進スキームとして好対照。".into(),
            ],
        },
        ComparativePreset {
            id: "jp-appi42-eu-gdpr17".into(),
            title: "仮名加工情報制限（個情法42条） ⇄ EU GDPR 消去権".into(),
            topic: "データガバナンス".into(),
            description: "日本の仮名加工情報（個情法42条・準用読替え）とEU GDPR第17条（消去権・忘れられる権利）を比較。".into(),
            jp_law_path: "act/2003/057".into(),
            jp_file: "art-042.md".into(),
            jp_label: "個人情報保護法 第42条（仮名加工情報の提供制限）".into(),
            foreign_jurisdiction: "european-union".into(),
            foreign_flag: "🇪🇺".into(),
            foreign_label: "EU GDPR Article 17 (Right to erasure)".into(),
            foreign_provision_path: "european-union/union/acts/gdpr/art-017.md".into(),
            comparison_notes: vec![
                "日本法は仮名加工情報の第三者提供を原則禁止（42条1項）し27条5・6項を準用・読替えする一方、本人からの開示・利用停止請求を適用除外として社内データ分析を促進。".into(),
                "EU GDPR第17条はデータ主体に強力な「消去権（忘れられる権利）」を認め、目的達成後や同意撤回時の遅滞ない消去義務と公衆への通知義務を課す権利主導型アプローチ。".into(),
            ],
        },
    ]
}

// ---------------------------------------------------------------------------
// Japanese -> English Article Number Converter
// ---------------------------------------------------------------------------

fn kanji_digit_val(ch: char) -> Option<i64> {
    match ch {
        '〇' | '零' => Some(0),
        '一' => Some(1),
        '二' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        _ => None,
    }
}

fn kanji_unit_val(ch: char) -> Option<i64> {
    match ch {
        '十' => Some(10),
        '百' => Some(100),
        '千' => Some(1000),
        _ => None,
    }
}

fn fullwidth_to_ascii_digits(s: &str) -> String {
    s.chars()
        .map(|ch| match ch {
            '０'..='９' => char::from_u32('0' as u32 + (ch as u32 - '０' as u32)).unwrap_or(ch),
            other => other,
        })
        .collect()
}

pub fn kanji_or_digit_to_int(token: &str) -> Option<i64> {
    if token.is_empty() {
        return None;
    }
    let normalized = fullwidth_to_ascii_digits(token);
    if normalized.chars().all(|c| c.is_ascii_digit()) {
        return normalized.parse::<i64>().ok();
    }
    // Positional kanji digits (e.g. 七〇九 -> 709)
    if normalized.chars().all(|c| kanji_digit_val(c).is_some()) {
        let digits: String = normalized
            .chars()
            .filter_map(|c| kanji_digit_val(c).map(|d| d.to_string()))
            .collect();
        return digits.parse::<i64>().ok();
    }
    let mut total: i64 = 0;
    let mut current: i64 = 0;
    for ch in normalized.chars() {
        if let Some(d) = kanji_digit_val(ch) {
            current = d;
        } else if let Some(u) = kanji_unit_val(ch) {
            total += (if current != 0 { current } else { 1 }) * u;
            current = 0;
        } else {
            return None;
        }
    }
    Some(total + current)
}

/// Convert Japanese statutory article numbering (e.g. `第三十条の四`, `附則第一条`)
/// into standard English format (`Article 30-4`, `Supplementary Provisions, Article 1`).
pub fn translate_article_num_en(article_num: &str) -> Option<String> {
    let trimmed = article_num.trim();
    if trimmed.is_empty() {
        return None;
    }
    let caps = art_num_re().captures(trimmed)?;
    let prefix = caps.get(1);
    let main_tok = caps.get(2)?.as_str();
    let subs = caps.get(3).map(|m| m.as_str()).unwrap_or("");

    let main_num = kanji_or_digit_to_int(main_tok)?;
    let mut parts = vec![main_num.to_string()];
    if !subs.is_empty() {
        for sub in subs.split('の').skip(1) {
            let sn = kanji_or_digit_to_int(sub)?;
            parts.push(sn.to_string());
        }
    }
    let art = format!("Article {}", parts.join("-"));
    if prefix.is_some() {
        Some(format!("Supplementary Provisions, {art}"))
    } else {
        Some(art)
    }
}

// ---------------------------------------------------------------------------
// Text Cleaning Helpers
// ---------------------------------------------------------------------------

pub fn strip_frontmatter(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    frontmatter_re().replace(text, "").trim().to_string()
}

pub fn clean_foreign_title(raw_title: &str, act: &str, unit: &str, heading: &str) -> String {
    let mut title = raw_title.trim().to_string();
    if title.contains("General Data Protection Regulation") && !unit.is_empty() {
        let base = format!("EU GDPR (Regulation 2016/679), {unit}");
        return if !heading.is_empty() {
            format!("{base} — {heading}")
        } else {
            base
        };
    }
    if title.chars().count() > 150 && !act.is_empty() && !unit.is_empty() {
        let act_chars: Vec<char> = act.chars().collect();
        let truncated: String = act_chars.iter().take(110).collect();
        let trimmed = truncated.trim_end_matches(&[' ', ',', ';', ':'][..]);
        let short_act = if act_chars.len() > 110 {
            format!("{trimmed}…")
        } else {
            trimmed.to_string()
        };
        title = format!("{short_act}, {unit}");
    }
    if !heading.is_empty() && !title.to_lowercase().contains(&heading.to_lowercase()) {
        return format!("{title} — {heading}");
    }
    if !title.is_empty() {
        return title;
    }
    let combined = format!("{act} {unit}").trim().to_string();
    if !combined.is_empty() {
        combined
    } else {
        "Foreign Statutory Provision".to_string()
    }
}

pub fn make_cache_key(endpoint: &str, params: &BTreeMap<String, String>) -> String {
    let non_empty: Vec<(&str, &str)> = params
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    if non_empty.is_empty() {
        return endpoint.to_string();
    }
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in non_empty {
        ser.append_pair(k, v);
    }
    format!("{endpoint}?{}", ser.finish())
}

fn unix_now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

// ---------------------------------------------------------------------------
// JSON Glossary Schema
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
struct GlossaryJsonFile {
    #[serde(default)]
    glossary: Vec<GlossaryEntryRaw>,
    #[serde(default)]
    law_titles_en: HashMap<String, String>,
    #[serde(default)]
    translations: HashMap<String, CuratedTranslationRaw>,
}

#[derive(Debug, Clone, Deserialize)]
struct GlossaryEntryRaw {
    ja: String,
    en: String,
    #[serde(default)]
    reading: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    note: String,
}

#[derive(Debug, Clone, Deserialize)]
struct CuratedTranslationRaw {
    #[serde(default)]
    article_num_en: Option<String>,
    #[serde(default)]
    caption_en: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    by_para: HashMap<String, String>,
    #[serde(default)]
    lines: Vec<String>,
}

#[derive(Debug, Clone)]
struct MemCacheEntry {
    payload: Value,
    fetched_at: f64,
    ttl_seconds: i64,
}

// ---------------------------------------------------------------------------
// ComparativeService
// ---------------------------------------------------------------------------

pub struct ComparativeService {
    glossary_path: PathBuf,
    api_base: String,
    http_client: reqwest::Client,
    http_client_no_proxy: reqwest::Client,
    glossary_items: Vec<GlossaryEntryRaw>,
    glossary_ac: Option<AhoCorasick>,
    law_titles_en: HashMap<String, String>,
    translations: HashMap<String, CuratedTranslationRaw>,
    ready: bool,
    /// In-memory cache used when `pool` is `None` (e.g. unit tests / offline mode).
    mem_cache: RwLock<HashMap<String, MemCacheEntry>>,
}

impl ComparativeService {
    pub fn new(glossary_path: impl AsRef<Path>) -> Self {
        Self::with_api_base(glossary_path, GLOBAL_LAW_API_BASE)
    }

    pub fn with_api_base(glossary_path: impl AsRef<Path>, api_base: impl Into<String>) -> Self {
        let timeout = Duration::from_secs(GLOBAL_LAW_TIMEOUT_SECS);
        let http_client = build_http_client(timeout, GLOBAL_LAW_USER_AGENT, false, true);
        let http_client_no_proxy = build_http_client(timeout, GLOBAL_LAW_USER_AGENT, true, true);

        let mut svc = Self {
            glossary_path: glossary_path.as_ref().to_path_buf(),
            api_base: api_base.into().trim_end_matches('/').to_string(),
            http_client,
            http_client_no_proxy,
            glossary_items: Vec::new(),
            glossary_ac: None,
            law_titles_en: HashMap::new(),
            translations: HashMap::new(),
            ready: false,
            mem_cache: RwLock::new(HashMap::new()),
        };
        svc.load_glossary_data();
        svc
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    pub fn glossary_terms_count(&self) -> usize {
        self.glossary_items.len()
    }

    pub fn law_titles_count(&self) -> usize {
        self.law_titles_en.len()
    }

    pub fn curated_translations_count(&self) -> usize {
        self.translations.len()
    }

    pub fn get_law_title_en(&self, law_path: &str) -> Option<String> {
        self.law_titles_en.get(law_path).cloned()
    }

    fn load_glossary_data(&mut self) {
        let Ok(raw) = std::fs::read_to_string(&self.glossary_path) else {
            tracing::warn!(
                path = %self.glossary_path.display(),
                "legal_glossary_en.json not found; comparative glossary disabled"
            );
            self.ready = false;
            return;
        };
        let parsed: GlossaryJsonFile = match serde_json::from_str(&raw) {
            Ok(p) => p,
            Err(err) => {
                tracing::error!(
                    path = %self.glossary_path.display(),
                    error = %err,
                    "failed to parse legal_glossary_en.json"
                );
                self.ready = false;
                return;
            }
        };

        // Deduplicate by `ja` (keeping last entry like Python dict comprehension) and preserve Vec index -> pattern ID
        let mut by_ja: HashMap<String, GlossaryEntryRaw> = HashMap::new();
        for item in parsed.glossary {
            if !item.ja.is_empty() {
                by_ja.insert(item.ja.clone(), item);
            }
        }
        let mut items: Vec<GlossaryEntryRaw> = by_ja.into_values().collect();
        // Sort longest first for deterministic pattern ordering
        items.sort_by(|a, b| {
            b.ja.chars()
                .count()
                .cmp(&a.ja.chars().count())
                .then_with(|| a.ja.cmp(&b.ja))
        });

        let patterns: Vec<&str> = items.iter().map(|i| i.ja.as_str()).collect();
        let ac = if patterns.is_empty() {
            None
        } else {
            AhoCorasickBuilder::new()
                .match_kind(MatchKind::LeftmostLongest)
                .build(&patterns)
                .ok()
        };

        self.glossary_items = items;
        self.glossary_ac = ac;
        self.law_titles_en = parsed.law_titles_en;
        self.translations = parsed.translations;
        self.ready = true;
    }

    /// Seed an entry into the in-memory cache (useful for unit tests & stale-if-error tests).
    pub fn seed_memory_cache(
        &self,
        endpoint: &str,
        params: &BTreeMap<String, String>,
        payload: Value,
        ttl_seconds: i64,
    ) {
        let key = make_cache_key(endpoint, params);
        self.mem_cache.write().insert(
            key,
            MemCacheEntry {
                payload,
                fetched_at: unix_now_secs(),
                ttl_seconds,
            },
        );
    }

    // -----------------------------------------------------------------------
    // Feature 10A: Bilingual JP/EN Article & MOJ Legal Glossary
    // -----------------------------------------------------------------------

    /// Longest-match MOJ Standard Legal Glossary extraction, sorted by occurrences desc.
    pub fn extract_glossary_terms(&self, text: &str) -> Vec<BilingualGlossaryTerm> {
        if text.is_empty() {
            return Vec::new();
        }
        let Some(ref ac) = self.glossary_ac else {
            return Vec::new();
        };

        let mut counts: HashMap<usize, i32> = HashMap::new();
        for mat in ac.find_iter(text) {
            *counts.entry(mat.pattern().as_usize()).or_insert(0) += 1;
        }

        let mut results: Vec<BilingualGlossaryTerm> = counts
            .into_iter()
            .filter_map(|(idx, occ)| {
                self.glossary_items.get(idx).map(|meta| BilingualGlossaryTerm {
                    ja: meta.ja.clone(),
                    en: meta.en.clone(),
                    reading: meta.reading.clone(),
                    category: meta.category.clone(),
                    note: meta.note.clone(),
                    occurrences: occ,
                })
            })
            .collect();

        results.sort_by(|a, b| {
            b.occurrences
                .cmp(&a.occurrences)
                .then_with(|| b.ja.chars().count().cmp(&a.ja.chars().count()))
                .then_with(|| a.ja.cmp(&b.ja))
        });
        results
    }

    /// Build paragraph-aligned JP/EN bilingual view + matched MOJ legal glossary terms.
    pub fn get_bilingual_article(
        &self,
        law_path: &str,
        file_name: &str,
        law_title: &str,
        parsed: &ParsedArticleResult,
    ) -> BilingualArticleResponse {
        let law_title_en = self.law_titles_en.get(law_path).cloned();
        let file_stem = Path::new(file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(file_name)
            .to_string();
        let article_num = if parsed.article_num.is_empty() {
            file_stem
        } else {
            parsed.article_num.clone()
        };
        let caption = if parsed.caption.is_empty() {
            None
        } else {
            Some(parsed.caption.clone())
        };

        let content_paragraphs: Vec<_> = parsed
            .paragraphs
            .iter()
            .filter(|p| !matches!(p.kind, ParagraphKind::Heading | ParagraphKind::Blank))
            .collect();

        let key = format!("{law_path}/{file_name}");
        let curated = self.translations.get(&key);

        let has_official = curated.is_some();
        let article_num_en = if let Some(c) = curated {
            c.article_num_en.clone()
        } else {
            translate_article_num_en(&article_num)
        };
        let caption_en = curated.and_then(|c| c.caption_en.clone());
        let translation_source = curated.and_then(|c| c.source.clone());

        let mut pairs = Vec::with_capacity(content_paragraphs.len());
        if let Some(cur) = curated {
            let exact_line_match = cur.lines.len() == content_paragraphs.len();
            let mut used_paras: HashSet<i32> = HashSet::new();
            for (idx, p) in content_paragraphs.iter().enumerate() {
                let mut en_text: Option<String> = None;
                if exact_line_match {
                    en_text = Some(cur.lines[idx].clone());
                } else if let Some(pn) = p.para_num {
                    if !used_paras.contains(&pn) {
                        if let Some(found) = cur.by_para.get(&pn.to_string()) {
                            en_text = Some(found.clone());
                            used_paras.insert(pn);
                        }
                    }
                }
                pairs.push(BilingualParagraphPair {
                    para_num: p.para_num,
                    line_no: p.line_no,
                    ja_text: p.text.clone(),
                    en_text,
                });
            }
        } else {
            for p in &content_paragraphs {
                pairs.push(BilingualParagraphPair {
                    para_num: p.para_num,
                    line_no: p.line_no,
                    ja_text: p.text.clone(),
                    en_text: None,
                });
            }
        }

        let mut analysis_parts: Vec<&str> = Vec::with_capacity(content_paragraphs.len() + 1);
        if let Some(ref cap) = caption {
            analysis_parts.push(cap.as_str());
        }
        for p in &content_paragraphs {
            analysis_parts.push(p.text.as_str());
        }
        let analysis_text = analysis_parts.join("\n");
        let glossary_terms = self.extract_glossary_terms(&analysis_text);

        let jlt_search_url = format!(
            "https://www.japaneselawtranslation.go.jp/ja/laws/?re=02&ky={}",
            urlencoding::encode(law_title)
        );

        BilingualArticleResponse {
            law_path: law_path.to_string(),
            law_title: law_title.to_string(),
            law_title_en,
            file: file_name.to_string(),
            article_num,
            article_num_en,
            caption,
            caption_en,
            has_official_translation: has_official,
            translation_source,
            jlt_search_url,
            pairs,
            glossary_terms,
        }
    }

    /// Convenience wrapper that parses `raw_markdown` via `lawide_parser` and builds `BilingualArticleResponse`.
    pub fn get_bilingual_article_from_markdown(
        &self,
        law_path: &str,
        file_name: &str,
        raw_markdown: &str,
        law_title: &str,
    ) -> BilingualArticleResponse {
        static EMPTY_CATALOG: OnceLock<LawCatalogIndex> = OnceLock::new();
        static EMPTY_ALIASES: OnceLock<HashMap<String, String>> = OnceLock::new();
        let catalog = EMPTY_CATALOG.get_or_init(|| LawCatalogIndex::new(&[]));
        let aliases = EMPTY_ALIASES.get_or_init(HashMap::new);
        let parsed = parse_article_with_options(
            raw_markdown,
            law_path,
            file_name,
            catalog,
            &[],
            aliases,
            false,
        );
        self.get_bilingual_article(law_path, file_name, law_title, &parsed)
    }

    // -----------------------------------------------------------------------
    // Feature 10B: Comparative Global Law (lexifina/global-law)
    // -----------------------------------------------------------------------

    pub fn get_presets(&self) -> ComparativePresetsResponse {
        ComparativePresetsResponse {
            presets: comparative_presets(),
        }
    }

    async fn cache_get(&self, pool: Option<&PgPool>, cache_key: &str) -> (Option<Value>, bool) {
        if let Some(pg) = pool {
            match lawide_db::global_cache::get_cached_json(pg, cache_key).await {
                Ok(Some((payload, is_fresh))) => return (Some(payload), is_fresh),
                Ok(None) => return (None, false),
                Err(err) => {
                    tracing::warn!(cache_key, error = %err, "global_law_cache read failed; falling back to memory cache");
                }
            }
        }

        let guard = self.mem_cache.read();
        if let Some(entry) = guard.get(cache_key) {
            let is_fresh = (unix_now_secs() - entry.fetched_at) < (entry.ttl_seconds as f64);
            return (Some(entry.payload.clone()), is_fresh);
        }
        (None, false)
    }

    async fn cache_put(
        &self,
        pool: Option<&PgPool>,
        cache_key: &str,
        endpoint: &str,
        payload: &Value,
        ttl_seconds: i64,
    ) {
        if let Some(pg) = pool {
            match lawide_db::global_cache::set_cached_json(
                pg,
                cache_key,
                endpoint,
                payload,
                ttl_seconds,
            )
            .await
            {
                Ok(()) => return,
                Err(err) => {
                    tracing::warn!(cache_key, error = %err, "global_law_cache write failed");
                }
            }
        }

        self.mem_cache.write().insert(
            cache_key.to_string(),
            MemCacheEntry {
                payload: payload.clone(),
                fetched_at: unix_now_secs(),
                ttl_seconds,
            },
        );
    }

    async fn fetch_global_law_api(
        &self,
        pool: Option<&PgPool>,
        endpoint: &str,
        params: &BTreeMap<String, String>,
        ttl_seconds: i64,
    ) -> (Option<Value>, bool, Option<String>) {
        let cache_key = make_cache_key(endpoint, params);
        let (cached_payload, is_fresh) = self.cache_get(pool, &cache_key).await;
        if cached_payload.is_some() && is_fresh {
            return (cached_payload, true, None);
        }

        let mut url = format!("{}/{endpoint}", self.api_base);
        let non_empty: Vec<(&str, &str)> = params
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        if !non_empty.is_empty() {
            let mut ser = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in non_empty {
                ser.append_pair(k, v);
            }
            url.push('?');
            url.push_str(&ser.finish());
        }

        let client = if is_loopback_url(&url) {
            &self.http_client_no_proxy
        } else {
            &self.http_client
        };

        let err_msg: Option<String>;
        match client
            .get(&url)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
        {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    match read_response_text_limited(resp, MAX_GLOBAL_LAW_BODY_BYTES).await {
                        Ok(body) => match serde_json::from_str::<Value>(&body) {
                            Ok(payload) => {
                                let has_err = payload
                                    .as_object()
                                    .map(|m| m.contains_key("error"))
                                    .unwrap_or(true);
                                if !has_err {
                                    self.cache_put(
                                        pool,
                                        &cache_key,
                                        endpoint,
                                        &payload,
                                        ttl_seconds,
                                    )
                                    .await;
                                    return (Some(payload), false, None);
                                }
                                let msg = payload
                                    .get("error")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("Unexpected Global Law API response");
                                err_msg = Some(msg.to_string());
                            }
                            Err(err) => {
                                err_msg = Some(format!("Invalid JSON from Global Law API: {err}"));
                            }
                        },
                        Err(err) => {
                            err_msg = Some(err);
                        }
                    }
                } else {
                    let body = read_error_body_snippet(resp).await;
                    let parsed_err = serde_json::from_str::<Value>(&body)
                        .ok()
                        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from));
                    let detail = parsed_err.unwrap_or_else(|| {
                        let clipped: String = body.chars().take(160).collect();
                        if clipped.is_empty() {
                            status.canonical_reason().unwrap_or("Error").to_string()
                        } else {
                            clipped
                        }
                    });
                    err_msg = Some(format!("HTTP {}: {detail}", status.as_u16()));
                }
            }
            Err(err) => {
                err_msg = Some(format!("Global Law API unreachable: {err}"));
            }
        }

        // Graceful stale-if-error fallback
        if cached_payload.is_some() {
            return (cached_payload, true, None);
        }
        (None, false, err_msg)
    }

    pub async fn get_jurisdictions(&self, pool: Option<&PgPool>) -> ComparativeJurisdictionsResponse {
        let params = BTreeMap::new();
        let (payload, cached, _err) = self
            .fetch_global_law_api(pool, "list_jurisdictions", &params, TTL_JURISDICTIONS_SEC)
            .await;

        let mut live_counts: HashMap<String, i64> = HashMap::new();
        if let Some(countries) = payload
            .as_ref()
            .and_then(|p| p.get("data"))
            .and_then(|d| d.get("countries"))
            .and_then(|c| c.as_array())
        {
            for entry in countries {
                if let Some(cid) = entry
                    .get("country")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_ascii_lowercase())
                {
                    if !cid.is_empty() {
                        let count = entry
                            .get("with_text")
                            .and_then(|v| v.as_i64())
                            .filter(|&n| n > 0)
                            .or_else(|| entry.get("corpora").and_then(|v| v.as_i64()))
                            .unwrap_or(0);
                        live_counts.insert(cid, count);
                    }
                }
            }
        }

        let jurisdictions = CURATED_JURISDICTIONS
            .iter()
            .map(|meta| ComparativeJurisdiction {
                id: meta.id.to_string(),
                label_ja: meta.label_ja.to_string(),
                label_en: meta.label_en.to_string(),
                flag: meta.flag.to_string(),
                region: meta.region.to_string(),
                corpus_count: *live_counts.get(meta.id).unwrap_or(&1),
            })
            .collect();

        ComparativeJurisdictionsResponse {
            jurisdictions,
            cached,
        }
    }

    pub async fn search_global_law(
        &self,
        pool: Option<&PgPool>,
        query: &str,
        jurisdiction: &str,
        limit: i32,
    ) -> AppResult<ComparativeSearchResponse> {
        let q = query.trim();
        if q.is_empty() {
            return Err(AppError::BadRequest(
                "Search query `q` must not be empty".to_string(),
            ));
        }
        if q.chars().count() > 200 {
            return Err(AppError::BadRequest(
                "Search query `q` is too long".to_string(),
            ));
        }
        let jur = validate_jurisdiction_id(jurisdiction)?;
        let lim = limit.clamp(1, 50) as usize;

        let mut params = BTreeMap::new();
        params.insert("query".to_string(), q.to_string());
        params.insert("jurisdiction".to_string(), jur.clone());
        params.insert("limit".to_string(), lim.to_string());

        let (payload_opt, cached, offline_error) = self
            .fetch_global_law_api(pool, "search_law", &params, TTL_SEARCH_SEC)
            .await;

        let Some(payload) = payload_opt else {
            return Ok(ComparativeSearchResponse {
                query: q.to_string(),
                jurisdiction: jur,
                summary: String::new(),
                total_shown: 0,
                cached: false,
                offline_error: Some(
                    offline_error.unwrap_or_else(|| "Failed to query Global Law API".to_string()),
                ),
                items: Vec::new(),
            });
        };

        let data = payload.get("data").unwrap_or(&Value::Null);
        let summary = data
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mut items: Vec<ComparativeSearchHit> = Vec::new();
        let mut seen_paths: HashSet<String> = HashSet::new();

        // 1. Promote `popular_name_for` exact statutory hits (e.g. "fair use" -> 17 U.S.C. § 107)
        if let Some(pop_list) = data.get("popular_name_for").and_then(|v| v.as_array()) {
            let hints = data.get("hints").and_then(|v| v.as_array());
            for pop_val in pop_list {
                if let Some(pop_path) = pop_val.as_str() {
                    if !pop_path.is_empty() && seen_paths.insert(pop_path.to_string()) {
                        let p_jur = pop_path.split('/').next().unwrap_or("").to_string();
                        let hint_txt = hints
                            .and_then(|arr| {
                                arr.iter()
                                    .filter_map(|h| h.as_str())
                                    .find(|h| h.contains(pop_path))
                            })
                            .unwrap_or("");
                        let tail = pop_path
                            .rsplit('/')
                            .next()
                            .unwrap_or(pop_path)
                            .replace(".md", "")
                            .to_uppercase();
                        items.push(ComparativeSearchHit {
                            path: pop_path.to_string(),
                            jurisdiction: p_jur,
                            title: format!("{tail} ({pop_path})"),
                            snippet: hint_txt.chars().take(220).collect(),
                        });
                    }
                }
            }
        }

        // 2. Primary rich `matches` list
        if let Some(matches) = data.get("matches").and_then(|v| v.as_array()) {
            for m in matches {
                if items.len() >= lim {
                    break;
                }
                let Some(m_path) = m.get("path").and_then(|v| v.as_str()) else {
                    continue;
                };
                if m_path.is_empty() || !seen_paths.insert(m_path.to_string()) {
                    continue;
                }
                let m_jur = m_path.split('/').next().unwrap_or("").to_string();
                let title = clean_foreign_title(
                    m.get("title").and_then(|v| v.as_str()).unwrap_or(""),
                    m.get("act").and_then(|v| v.as_str()).unwrap_or(""),
                    m.get("unit").and_then(|v| v.as_str()).unwrap_or(""),
                    m.get("heading").and_then(|v| v.as_str()).unwrap_or(""),
                );
                let mut snippet_parts: Vec<String> = Vec::new();
                if let Some(excerpts) = m.get("excerpt").and_then(|v| v.as_array()) {
                    for ex in excerpts {
                        if let Some(txt) = ex.get("text").and_then(|v| v.as_str()) {
                            if !txt.is_empty() {
                                let is_match =
                                    ex.get("match").and_then(|v| v.as_bool()).unwrap_or(false);
                                if is_match {
                                    snippet_parts.insert(0, txt.to_string());
                                } else {
                                    snippet_parts.push(txt.to_string());
                                }
                            }
                        }
                    }
                }
                let mut snippet = snippet_parts.join(" ").trim().to_string();
                if snippet.chars().count() > 240 {
                    let clipped: String = snippet.chars().take(237).collect();
                    snippet = format!("{}…", clipped.trim_end());
                }
                items.push(ComparativeSearchHit {
                    path: m_path.to_string(),
                    jurisdiction: m_jur,
                    title,
                    snippet,
                });
            }
        }

        // 3. Fallback to `results` line hits if `matches` was empty
        if items.is_empty() {
            if let Some(results) = data.get("results").and_then(|v| v.as_array()) {
                for r in results {
                    if items.len() >= lim {
                        break;
                    }
                    let Some(r_path) = r.get("path").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    if r_path.is_empty() || !seen_paths.insert(r_path.to_string()) {
                        continue;
                    }
                    let r_jur = r_path.split('/').next().unwrap_or("").to_string();
                    let snippet: String = r
                        .get("text")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .chars()
                        .take(240)
                        .collect();
                    items.push(ComparativeSearchHit {
                        path: r_path.to_string(),
                        jurisdiction: r_jur,
                        title: r_path.to_string(),
                        snippet,
                    });
                }
            }
        }

        // 4. Final fallback to `provisions` path list
        if items.is_empty() {
            if let Some(provs) = data.get("provisions").and_then(|v| v.as_array()) {
                for p_val in provs {
                    if items.len() >= lim {
                        break;
                    }
                    if let Some(p_str) = p_val.as_str() {
                        if !p_str.is_empty() && seen_paths.insert(p_str.to_string()) {
                            let p_jur = p_str.split('/').next().unwrap_or("").to_string();
                            items.push(ComparativeSearchHit {
                                path: p_str.to_string(),
                                jurisdiction: p_jur,
                                title: p_str.to_string(),
                                snippet: String::new(),
                            });
                        }
                    }
                }
            }
        }

        let total_shown = items.len() as i64;
        Ok(ComparativeSearchResponse {
            query: q.to_string(),
            jurisdiction: jur,
            summary,
            total_shown,
            cached,
            offline_error: None,
            items,
        })
    }

    pub async fn get_provision(
        &self,
        pool: Option<&PgPool>,
        path: &str,
        date: Option<&str>,
    ) -> AppResult<ComparativeProvisionResponse> {
        let norm_path = validate_global_law_path(path)?;
        let norm_date = validate_optional_date(date)?;
        let jurisdiction = norm_path
            .split('/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let jur_label_ja = lookup_jurisdiction_label_ja(&jurisdiction);

        let mut params = BTreeMap::new();
        params.insert("path".to_string(), norm_path.clone());
        if let Some(ref d) = norm_date {
            params.insert("date".to_string(), d.clone());
        }

        let (payload_opt, cached, offline_error) = self
            .fetch_global_law_api(pool, "read_law", &params, TTL_PROVISION_SEC)
            .await;

        let Some(payload) = payload_opt else {
            return Ok(ComparativeProvisionResponse {
                path: norm_path.clone(),
                jurisdiction,
                jurisdiction_label_ja: jur_label_ja,
                title: norm_path,
                date: norm_date,
                raw_text: String::new(),
                lines: Vec::new(),
                source_url: None,
                cached: false,
                offline_error: Some(
                    offline_error
                        .unwrap_or_else(|| "Failed to fetch foreign statutory provision".to_string()),
                ),
            });
        };

        let data = payload.get("data").unwrap_or(&Value::Null);
        let mut raw_text = strip_frontmatter(data.get("text").and_then(|v| v.as_str()).unwrap_or(""));
        if raw_text.is_empty() {
            if let Some(top_txt) = payload.get("text").and_then(|v| v.as_str()) {
                raw_text = strip_frontmatter(top_txt);
            }
        }
        let lines: Vec<String> = if raw_text.is_empty() {
            Vec::new()
        } else {
            raw_text.lines().map(String::from).collect()
        };

        let title = clean_foreign_title(
            data.get("title").and_then(|v| v.as_str()).unwrap_or(""),
            data.get("act").and_then(|v| v.as_str()).unwrap_or(""),
            data.get("unit").and_then(|v| v.as_str()).unwrap_or(""),
            data.get("heading").and_then(|v| v.as_str()).unwrap_or(""),
        );

        let cite = data.get("cite");
        let source_url = cite
            .and_then(|c| c.get("official_url").and_then(|v| v.as_str()))
            .or_else(|| cite.and_then(|c| c.get("law_url").and_then(|v| v.as_str())))
            .or_else(|| {
                data.get("sources")
                    .and_then(|s| s.as_array())
                    .and_then(|arr| arr.first())
                    .and_then(|v| v.as_str())
            })
            .and_then(lawide_models::safe_http_url)
            .or_else(|| {
                Some(format!(
                    "{}/read_law?path={}",
                    self.api_base,
                    urlencoding::encode(&norm_path)
                ))
            });

        let resolved_date = data
            .get("date")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or(norm_date);

        Ok(ComparativeProvisionResponse {
            path: norm_path,
            jurisdiction,
            jurisdiction_label_ja: jur_label_ja,
            title,
            date: resolved_date,
            raw_text,
            lines,
            source_url,
            cached,
            offline_error: None,
        })
    }
}
