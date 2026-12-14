//! Feature 6: Compliance Impact Check Service (法改正インパクトチェック).
//!
//! 1:1 Rust port of `backend/app/services/compliance_service.py`:
//! Analyzes arbitrary Japanese legal/corporate documents (就業規則, プライバシーポリシー,
//! 利用規約, 契約書等) by extracting explicit statutory citations and curated compliance
//! domain keywords, then cross-checking every matched law/article against the `mishiko`
//! (un-enforced amendments) branch and recent statutory revisions.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use chrono::{Duration, Local, NaiveDate};

use lawide_git::LawCatalog;
use lawide_models::{
    AppError, AppResult, ComplianceCheckRequest, ComplianceCheckResponse, ComplianceFinding,
    ComplianceMatchLocation, ComplianceMatchType, CompliancePreset, CompliancePresetsResponse,
    ComplianceSeverity, ComplianceSummary, LawSummary,
};
use lawide_parser::{
    extract_quick_article_header, CaselawCitationResolver, CatalogEntry as ParserCatalogEntry,
    LawCatalogIndex,
};

pub const MAX_COMPLIANCE_TEXT_CHARS: usize = 300_000;
pub const MAX_MATCH_LOCATIONS_PER_FINDING: usize = 6;
pub const MAX_MISHIKO_CHANGED_FILES_SHOWN: usize = 20;

fn severity_rank(s: ComplianceSeverity) -> u8 {
    match s {
        ComplianceSeverity::High => 0,
        ComplianceSeverity::Medium => 1,
        ComplianceSeverity::Info => 2,
        ComplianceSeverity::Ok => 3,
    }
}

struct KeywordRule {
    keywords: &'static [&'static str],
    law_path: &'static str,
    fallback_title: &'static str,
    file: Option<&'static str>,
}

/// Curated Japanese legal/business compliance domain rules (all paths verified against `data/japan-law`).
const COMPLIANCE_KEYWORD_RULES: &[KeywordRule] = &[
    // Labor & Employment
    KeywordRule { keywords: &["年次有給休暇", "有給休暇"], law_path: "act/1947/049", fallback_title: "労働基準法", file: Some("art-039.md") },
    KeywordRule { keywords: &["就業規則"], law_path: "act/1947/049", fallback_title: "労働基準法", file: Some("art-089.md") },
    KeywordRule { keywords: &["時間外労働", "三六協定", "36協定", "３６協定"], law_path: "act/1947/049", fallback_title: "労働基準法", file: Some("art-036.md") },
    KeywordRule { keywords: &["賃金請求権", "賃金の時効", "未払賃金"], law_path: "act/1947/049", fallback_title: "労働基準法", file: Some("art-115.md") },
    KeywordRule { keywords: &["安全衛生教育", "雇入れ時教育"], law_path: "act/1972/057", fallback_title: "労働安全衛生法", file: Some("art-059.md") },
    KeywordRule { keywords: &["育児休業", "介護休業"], law_path: "act/1991/076", fallback_title: "育児休業、介護休業等育児又は家族介護を行う労働者の福祉に関する法律", file: Some("art-005.md") },
    KeywordRule { keywords: &["無期転換", "雇止め"], law_path: "act/2007/128", fallback_title: "労働契約法", file: Some("art-001.md") },
    // Privacy & Personal Information
    KeywordRule { keywords: &["仮名加工情報"], law_path: "act/2003/057", fallback_title: "個人情報の保護に関する法律", file: Some("art-042.md") },
    KeywordRule { keywords: &["要配慮個人情報"], law_path: "act/2003/057", fallback_title: "個人情報の保護に関する法律", file: Some("art-002.md") },
    KeywordRule { keywords: &["外国にある第三者", "越境移転"], law_path: "act/2003/057", fallback_title: "個人情報の保護に関する法律", file: Some("art-028.md") },
    KeywordRule { keywords: &["第三者提供", "個人データ"], law_path: "act/2003/057", fallback_title: "個人情報の保護に関する法律", file: Some("art-027.md") },
    KeywordRule { keywords: &["漏えい等", "情報漏えい", "漏洩報告"], law_path: "act/2003/057", fallback_title: "個人情報の保護に関する法律", file: Some("art-026.md") },
    KeywordRule { keywords: &["保有個人データ", "利用目的の通知"], law_path: "act/2003/057", fallback_title: "個人情報の保護に関する法律", file: Some("art-033.md") },
    // Civil, Contract & Consumer
    KeywordRule { keywords: &["不法行為", "損害賠償"], law_path: "act/1896/089", fallback_title: "民法", file: Some("art-709.md") },
    KeywordRule { keywords: &["債務不履行"], law_path: "act/1896/089", fallback_title: "民法", file: Some("art-415.md") },
    KeywordRule { keywords: &["定型約款"], law_path: "act/1896/089", fallback_title: "民法", file: Some("art-548-2.md") },
    KeywordRule { keywords: &["後見開始の審判", "成年後見"], law_path: "act/1896/089", fallback_title: "民法", file: Some("art-007.md") },
    KeywordRule { keywords: &["委任の終了"], law_path: "act/1896/089", fallback_title: "民法", file: Some("art-653.md") },
    KeywordRule { keywords: &["消費者契約", "免責条項", "一切の責任を負わない", "免責"], law_path: "act/2000/061", fallback_title: "消費者契約法", file: Some("art-008.md") },
    // Intellectual Property & Competition
    KeywordRule { keywords: &["同一性保持権", "著作者人格権"], law_path: "act/1970/048", fallback_title: "著作権法", file: Some("art-020.md") },
    KeywordRule { keywords: &["著作権", "二次的著作物", "翻案"], law_path: "act/1970/048", fallback_title: "著作権法", file: Some("art-047-6.md") },
    KeywordRule { keywords: &["営業秘密", "不正競争"], law_path: "act/1993/047", fallback_title: "不正競争防止法", file: Some("art-002.md") },
    // Governance, Whistleblowing & Subcontracting
    KeywordRule { keywords: &["公益通報", "内部通報"], law_path: "act/2004/122", fallback_title: "公益通報者保護法", file: Some("art-011.md") },
    KeywordRule { keywords: &["下請代金", "下請取引", "中小受託事業者"], law_path: "act/1956/120", fallback_title: "製造委託等に係る中小受託事業者に対する代金の支払の遅延等の防止に関する法律", file: Some("art-003.md") },
    KeywordRule { keywords: &["フリーランス", "特定受託事業者"], law_path: "act/2023/025", fallback_title: "特定受託事業者に係る取引の適正化等に関する法律", file: Some("art-003.md") },
    KeywordRule { keywords: &["通信販売", "クーリング・オフ"], law_path: "act/1976/057", fallback_title: "特定商取引に関する法律", file: Some("art-011.md") },
];

/// Bare law-name citations (when a document mentions a statute name without an explicit article number).
const BARE_LAW_NAME_RULES: &[KeywordRule] = &[
    KeywordRule { keywords: &["個人情報の保護に関する法律", "個人情報保護法", "個情法"], law_path: "act/2003/057", fallback_title: "個人情報の保護に関する法律", file: None },
    KeywordRule { keywords: &["労働基準法", "労基法"], law_path: "act/1947/049", fallback_title: "労働基準法", file: None },
    KeywordRule { keywords: &["労働契約法", "労契法"], law_path: "act/2007/128", fallback_title: "労働契約法", file: None },
    KeywordRule { keywords: &["労働安全衛生法", "安衛法"], law_path: "act/1972/057", fallback_title: "労働安全衛生法", file: None },
    KeywordRule { keywords: &["育児休業、介護休業等育児又は家族介護を行う労働者の福祉に関する法律", "育児・介護休業法", "育児介護休業法"], law_path: "act/1991/076", fallback_title: "育児休業、介護休業等育児又は家族介護を行う労働者の福祉に関する法律", file: None },
    KeywordRule { keywords: &["公益通報者保護法"], law_path: "act/2004/122", fallback_title: "公益通報者保護法", file: None },
    KeywordRule { keywords: &["下請代金支払遅延等防止法", "下請法", "中小受託取引適正化法"], law_path: "act/1956/120", fallback_title: "製造委託等に係る中小受託事業者に対する代金の支払の遅延等の防止に関する法律", file: None },
    KeywordRule { keywords: &["特定受託事業者に係る取引の適正化等に関する法律", "フリーランス法", "フリーランス新法"], law_path: "act/2023/025", fallback_title: "特定受託事業者に係る取引の適正化等に関する法律", file: None },
    KeywordRule { keywords: &["消費者契約法"], law_path: "act/2000/061", fallback_title: "消費者契約法", file: None },
    KeywordRule { keywords: &["著作権法"], law_path: "act/1970/048", fallback_title: "著作権法", file: None },
    KeywordRule { keywords: &["特定商取引に関する法律", "特定商取引法", "特商法"], law_path: "act/1976/057", fallback_title: "特定商取引に関する法律", file: None },
    KeywordRule { keywords: &["不正競争防止法", "不競法"], law_path: "act/1993/047", fallback_title: "不正競争防止法", file: None },
    KeywordRule { keywords: &["会社法"], law_path: "act/2005/086", fallback_title: "会社法", file: None },
    KeywordRule { keywords: &["民法"], law_path: "act/1896/089", fallback_title: "民法", file: None },
    KeywordRule { keywords: &["独占禁止法", "独禁法"], law_path: "act/1947/054", fallback_title: "私的独占の禁止及び公正取引の確保に関する法律", file: None },
    KeywordRule { keywords: &["景品表示法", "景表法"], law_path: "act/1962/134", fallback_title: "不当景品類及び不当表示防止法", file: None },
];

pub fn compliance_presets() -> Vec<CompliancePreset> {
    vec![
        CompliancePreset {
            id: "privacy-policy".into(),
            title: "プライバシーポリシー（SaaS企業標準）".into(),
            category: "個人情報・データ保護".into(),
            description: "個人情報保護法の要配慮個人情報・漏えい報告・第三者提供・越境移転・仮名加工情報および内部通報窓口を規定した標準プライバシーポリシー".into(),
            text: concat!(
                "株式会社サンプルテック プライバシーポリシー\n\n",
                "第1条（法令遵守）\n",
                "当社は、個人情報の保護に関する法律（以下「個人情報保護法」という。）その他の関係法令を遵守し、個人情報を適正に取り扱います。\n\n",
                "第2条（要配慮個人情報の取得）\n",
                "当社は、個人情報保護法第2条に定める要配慮個人情報を取得する場合には、法令に基づく場合を除き、あらかじめご本人の同意を得ます。\n\n",
                "第3条（利用目的による制限）\n",
                "当社は、個人情報保護法第18条に基づき、あらかじめご本人の同意を得ることなく、利用目的の達成に必要な範囲を超えて個人情報を取り扱いません。\n\n",
                "第4条（安全管理措置及び漏えい等の報告）\n",
                "個人データの漏えい、滅失又は毀損が発生した場合には、個人情報保護法第26条の規定に従い、個人情報保護委員会への報告及びご本人への通知を行います。\n\n",
                "第5条（個人データの第三者提供及び外国にある第三者への提供）\n",
                "当社は、個人情報保護法第27条に定める場合を除き、あらかじめご本人の同意を得ずに個人データを第三者提供しません。\n",
                "また、クラウド基盤の利用等に伴い外国にある第三者へ個人データを提供するときは、個人情報保護法第28条に基づき必要な情報提供及び同意取得を行います。\n\n",
                "第6条（仮名加工情報の取扱い）\n",
                "当社が統計分析・AIモデル検証のために作成する仮名加工情報については、個人情報保護法第42条に従い、法令に基づく場合を除き第三者提供を行いません。\n\n",
                "第7条（保有個人データの開示請求及び内部通報窓口）\n",
                "ご本人から保有個人データの開示請求を受けたときは、個人情報保護法第33条に基づき遅滞なく対応します。\n",
                "また、個人情報取扱いに係る法令違反の懸念については、公益通報者保護法に基づく内部通報窓口にて受け付けます。\n",
            ).into(),
        },
        CompliancePreset {
            id: "work-rules".into(),
            title: "就業規則（IT企業・標準モデル）".into(),
            category: "労務・人事".into(),
            description: "労働基準法の時間外労働・年次有給休暇・賃金請求権の時効、労働安全衛生法の安全衛生教育、育児・介護休業、公益通報窓口を含む就業規則抜粋".into(),
            text: concat!(
                "株式会社サンプルテック 就業規則（抜粋）\n\n",
                "第1条（目的及び届出）\n",
                "本規則は、労働基準法第89条に基づき、従業員の労働条件及び服務規律を定めるものであり、労働契約法の趣旨に従い誠実に運用する。\n\n",
                "第2条（時間外労働及び休日労働）\n",
                "会社は、業務上の必要がある場合、労働基準法第36条に基づく労使協定（三六協定）の範囲内で、従業員に対し時間外労働又は休日労働を命じることがある。\n\n",
                "第3条（年次有給休暇）\n",
                "会社は、6か月間継続勤務し全労働日の8割以上出勤した従業員に対し、労働基準法第39条の定めるところにより年次有給休暇を付与し、年5日の時季指定取得を確実に実施する。\n\n",
                "第4条（賃金請求権の消滅時効）\n",
                "賃金、割増賃金その他労働関係から生ずる金銭債権の消滅時効については、労働基準法第115条の定めるところによる。\n\n",
                "第5条（安全衛生教育）\n",
                "会社は、従業員を雇い入れたとき及び作業内容を変更したときは、労働安全衛生法第59条に基づき必要な安全衛生教育を実施する。\n\n",
                "第6条（育児休業及び介護休業）\n",
                "従業員は、育児・介護休業法の定めるところにより、育児休業及び介護休業を申し出ることができる。\n\n",
                "第7条（公益通報・内部通報体制）\n",
                "会社は、公益通報者保護法第11条に基づき内部通報窓口を常設し、通報者に対する不利益な取扱いを禁止する。\n",
            ).into(),
        },
        CompliancePreset {
            id: "terms-of-service".into(),
            title: "クラウドサービス利用規約・業務委託規約".into(),
            category: "利用規約・取引契約".into(),
            description: "民法の定型約款・委任の終了・損害賠償、著作権法の同一性保持権・翻案利用、消費者契約法の免責・後見解除条項、特定商取引法・下請法・フリーランス法を含む規約例".into(),
            text: concat!(
                "サンプルクラウド 利用規約・取引基本条項（抜粋）\n\n",
                "第1条（定型約款の適用）\n",
                "本規約は、民法第548条の2に定める定型約款として、当社と利用者との間のクラウドサービス利用契約に適用されます。\n\n",
                "第2条（コンテンツの著作権及び翻案利用）\n",
                "利用者が本サービス上にアップロードしたデータに関する著作権は利用者に帰属しますが、利用者はサービス改善のための翻訳・翻案（著作権法第47条の6）に必要な範囲で利用を許諾し、当社に対し著作権法第20条の同一性保持権を行使しないものとします。\n\n",
                "第3条（損害賠償及び免責）\n",
                "当社の債務不履行（民法第415条）又は不法行為（民法第709条）により利用者に損害が生じた場合の賠償責任の上限は直近12か月分の利用料金とします。ただし、消費者契約法第8条により免責条項が無効となる場合を除きます。\n\n",
                "第4条（契約の解除及び委任の終了）\n",
                "利用者が後見開始の審判を受けた場合の解除条項については、消費者契約法第8条の3および民法第653条の定めに照らして適法な範囲でのみ適用します。\n\n",
                "第5条（特定商取引法及びパートナー取引）\n",
                "個人向け通信販売における表示及び適用除外は特定商取引法第26条に従います。\n",
                "また、外部パートナーへの制作委託については、下請法（中小受託取引適正化法）およびフリーランス法に基づき取引条件を明示し適正な期日に報酬を支払います。\n",
            ).into(),
        },
    ]
}

// ---------------------------------------------------------------------------
// Decoupled Provider Traits & Types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct ComplianceMishikoFileInfo {
    pub in_force_date: Option<String>,
    pub amending_law: Option<String>,
    pub date_note: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ComplianceMishikoLawInfo {
    pub earliest_in_force: Option<String>,
    pub amending_law: Option<String>,
    pub date_note: Option<String>,
    pub files: HashMap<String, ComplianceMishikoFileInfo>,
}

#[derive(Debug, Clone)]
pub struct ComplianceExtractedCitation {
    pub line_no: i32,
    pub matched_text: String,
    pub target_law: String,
    pub target_file: Option<String>,
}

/// Abstract context needed by `ComplianceService::check_document_with_context`.
/// Concrete server implementations wrap `LawCatalog`, `GitService`, and `lawide-parser`.
pub trait ComplianceContext {
    fn all_laws(&self) -> Vec<LawSummary>;
    fn get_law(&self, law_path: &str) -> Option<LawSummary>;
    fn article_file_exists(&self, law_path: &str, file_name: &str) -> bool;
    fn read_article_header(&self, law_path: &str, file_name: &str) -> (String, Option<String>);
    fn get_mishiko_for_law(&self, law_path: &str) -> Option<ComplianceMishikoLawInfo>;
    fn extract_line_citations(&self, norm_text: &str) -> Vec<ComplianceExtractedCitation>;
}

// ---------------------------------------------------------------------------
// Internal Aggregation & Helpers
// ---------------------------------------------------------------------------

struct AggregatedTarget {
    has_citation: bool,
    matches: Vec<ComplianceMatchLocation>,
    seen_match_keys: HashSet<(i32, String, u8)>,
}

impl AggregatedTarget {
    fn new() -> Self {
        Self {
            has_citation: false,
            matches: Vec::new(),
            seen_match_keys: HashSet::new(),
        }
    }

    fn add_match(&mut self, loc: ComplianceMatchLocation) {
        if loc.match_type == ComplianceMatchType::Citation {
            self.has_citation = true;
        }
        let type_tag = match loc.match_type {
            ComplianceMatchType::Citation => 0u8,
            ComplianceMatchType::Keyword => 1u8,
        };
        let key = (loc.line_no, loc.matched_text.clone(), type_tag);
        if !self.seen_match_keys.insert(key) {
            return;
        }
        if self.matches.len() < MAX_MATCH_LOCATIONS_PER_FINDING {
            self.matches.push(loc);
        }
    }
}

pub fn make_line_snippet(line: &str, max_len: usize) -> String {
    let s = line.trim();
    if s.chars().count() <= max_len {
        return s.to_string();
    }
    let clipped: String = s.chars().take(max_len.saturating_sub(1)).collect();
    format!("{}…", clipped.trim_end())
}

pub fn is_recent_amended(latest_in_force: Option<&str>, cutoff_date: NaiveDate) -> bool {
    let Some(raw) = latest_in_force else {
        return false;
    };
    let Ok(d) = NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d") else {
        return false;
    };
    d >= cutoff_date
}

fn resolve_rule_target<C: ComplianceContext>(
    ctx: &C,
    rule: &KeywordRule,
    laws_by_path: &HashMap<String, LawSummary>,
    title_to_path: &HashMap<String, String>,
) -> Option<(String, Option<String>)> {
    let law_path = if laws_by_path.contains_key(rule.law_path) {
        rule.law_path.to_string()
    } else if let Some(lp) = title_to_path.get(rule.fallback_title) {
        lp.clone()
    } else {
        return None;
    };

    let target_file = match rule.file {
        Some(f) if ctx.article_file_exists(&law_path, f) => Some(f.to_string()),
        _ => None,
    };
    Some((law_path, target_file))
}

// ---------------------------------------------------------------------------
// ComplianceService
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
pub struct ComplianceService;

impl ComplianceService {
    pub fn new() -> Self {
        Self
    }

    pub fn get_presets(&self) -> CompliancePresetsResponse {
        CompliancePresetsResponse {
            presets: compliance_presets(),
        }
    }

    /// Analyze a document against active laws, `mishiko` pending amendments, and recent revisions.
    pub fn check_document_with_context<C: ComplianceContext>(
        &self,
        req: &ComplianceCheckRequest,
        ctx: &C,
    ) -> AppResult<ComplianceCheckResponse> {
        let raw_text = req.text.as_str();
        if raw_text.trim().is_empty() {
            return Err(AppError::BadRequest(
                "チェック対象の文書テキストを入力してください。".to_string(),
            ));
        }
        if raw_text.chars().count() > MAX_COMPLIANCE_TEXT_CHARS {
            return Err(AppError::BadRequest(
                "文書サイズが大きすぎます（最大300,000文字）。".to_string(),
            ));
        }

        let norm_text = raw_text.replace("\r\n", "\n").replace('\r', "\n");
        let lines: Vec<&str> = norm_text.lines().collect();
        let doc_title = {
            let trimmed = req.title.trim();
            if trimmed.is_empty() {
                "入力文書".to_string()
            } else {
                trimmed.to_string()
            }
        };
        let max_laws = req.max_laws.clamp(1, 100);

        let all_laws = ctx.all_laws();
        let mut laws_by_path: HashMap<String, LawSummary> = HashMap::with_capacity(all_laws.len());
        let mut title_to_path: HashMap<String, String> = HashMap::with_capacity(all_laws.len());
        for law in all_laws {
            title_to_path
                .entry(law.title.clone())
                .or_insert_with(|| law.law_path.clone());
            laws_by_path.insert(law.law_path.clone(), law);
        }

        let mut targets: HashMap<(String, Option<String>), AggregatedTarget> = HashMap::new();
        let mut cited_laws_on_line: HashMap<i32, HashSet<String>> = HashMap::new();

        // 1. Explicit statutory citations extracted line-by-line
        let extracted = ctx.extract_line_citations(&norm_text);
        for cit in extracted {
            if !laws_by_path.contains_key(&cit.target_law) {
                continue;
            }
            let line_str = lines
                .get((cit.line_no - 1).max(0) as usize)
                .copied()
                .unwrap_or("");
            let key = (cit.target_law.clone(), cit.target_file.clone());
            let tgt = targets.entry(key).or_insert_with(AggregatedTarget::new);
            tgt.add_match(ComplianceMatchLocation {
                line_no: cit.line_no,
                snippet: make_line_snippet(line_str, 130),
                matched_text: cit.matched_text,
                match_type: ComplianceMatchType::Citation,
            });
            cited_laws_on_line
                .entry(cit.line_no)
                .or_default()
                .insert(cit.target_law);
        }

        // 2 & 3. Bare law-name mentions and curated compliance keywords per line
        for (idx, line) in lines.iter().enumerate() {
            let line_no = (idx + 1) as i32;
            if line.trim().is_empty() {
                continue;
            }

            // 2. Bare law-name mentions without explicit article number on this line
            for rule in BARE_LAW_NAME_RULES {
                let Some(matched_kw) = rule.keywords.iter().find(|&&kw| line.contains(kw)) else {
                    continue;
                };
                let Some((lp, _)) = resolve_rule_target(ctx, rule, &laws_by_path, &title_to_path) else {
                    continue;
                };
                if cited_laws_on_line
                    .get(&line_no)
                    .map(|set| set.contains(&lp))
                    .unwrap_or(false)
                {
                    continue;
                }
                let key = (lp.clone(), None);
                let tgt = targets.entry(key).or_insert_with(AggregatedTarget::new);
                tgt.add_match(ComplianceMatchLocation {
                    line_no,
                    snippet: make_line_snippet(line, 130),
                    matched_text: (*matched_kw).to_string(),
                    match_type: ComplianceMatchType::Citation,
                });
            }

            // 3. Curated Japanese business/legal compliance keywords
            for rule in COMPLIANCE_KEYWORD_RULES {
                let Some(matched_kw) = rule.keywords.iter().find(|&&kw| line.contains(kw)) else {
                    continue;
                };
                let Some((lp, fn_opt)) = resolve_rule_target(ctx, rule, &laws_by_path, &title_to_path)
                else {
                    continue;
                };
                let key = (lp.clone(), fn_opt.clone());
                let tgt = targets.entry(key).or_insert_with(AggregatedTarget::new);
                tgt.add_match(ComplianceMatchLocation {
                    line_no,
                    snippet: make_line_snippet(line, 130),
                    matched_text: (*matched_kw).to_string(),
                    match_type: ComplianceMatchType::Keyword,
                });
            }
        }

        // Prune redundant law-level `(lp, None)` targets when specific article-level targets exist
        let laws_with_articles: HashSet<String> = targets
            .keys()
            .filter_map(|(lp, fn_opt)| fn_opt.as_ref().map(|_| lp.clone()))
            .collect();
        for lp in laws_with_articles {
            targets.remove(&(lp, None));
        }

        // Cross-check against mishiko and recent revisions (within 730 days)
        let cutoff_date = Local::now().date_naive() - Duration::days(730);
        type FindingSortKey = (u8, u8, String, std::cmp::Reverse<usize>, String, String);
        let mut sortable: Vec<(FindingSortKey, ComplianceFinding)> =
            Vec::with_capacity(targets.len());

        for ((lp, fn_opt), agg) in targets {
            let Some(law) = laws_by_path.get(&lp).cloned().or_else(|| ctx.get_law(&lp)) else {
                continue;
            };

            let (art_num, caption) = if let Some(ref fname) = fn_opt {
                let (an, cap) = ctx.read_article_header(&lp, fname);
                (Some(an), cap.filter(|c| !c.is_empty()))
            } else {
                (None, None)
            };

            let m_entry = ctx.get_mishiko_for_law(&lp);
            let has_mishiko_law = m_entry
                .as_ref()
                .map(|m| !m.files.is_empty())
                .unwrap_or(false);
            let m_file = m_entry
                .as_ref()
                .and_then(|m| fn_opt.as_ref().and_then(|f| m.files.get(f)));
            let has_mishiko_article = m_file.is_some();

            let mut mishiko_date: Option<String> = None;
            let mut mishiko_amend: Option<String> = None;
            let mut mishiko_note: Option<String> = None;
            let mut mishiko_changed_files: Vec<String> = Vec::new();

            if let Some(ref m) = m_entry {
                mishiko_date = m_file
                    .and_then(|mf| mf.in_force_date.clone())
                    .or_else(|| m.earliest_in_force.clone());
                mishiko_amend = m_file
                    .and_then(|mf| mf.amending_law.clone())
                    .or_else(|| m.amending_law.clone());
                mishiko_note = m_file
                    .and_then(|mf| mf.date_note.clone())
                    .or_else(|| m.date_note.clone());

                let mut all_m_files: Vec<String> = m.files.keys().cloned().collect();
                all_m_files.sort_by(|a, b| {
                    let prio = |rf: &str| -> u8 {
                        let name = Path::new(rf)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(rf);
                        if name.starts_with("art-") && !rf.starts_with("suppl/") {
                            0
                        } else {
                            1
                        }
                    };
                    prio(a).cmp(&prio(b)).then_with(|| a.cmp(b))
                });
                all_m_files.truncate(MAX_MISHIKO_CHANGED_FILES_SHOWN);
                mishiko_changed_files = all_m_files;
            }

            let recent_amended = is_recent_amended(law.latest_in_force.as_deref(), cutoff_date);
            let date_label = match mishiko_date.as_deref() {
                Some(d) if !d.is_empty() => format!("{d}施行予定"),
                _ => "施行日未定".to_string(),
            };
            let amend_suffix = match mishiko_amend.as_deref() {
                Some(a) if !a.is_empty() => format!("・{a}"),
                _ => String::new(),
            };

            let (severity, severity_label, reason) = if has_mishiko_article {
                let art_disp = format!(
                    "{} {}",
                    law.title,
                    art_num
                        .as_deref()
                        .or(fn_opt.as_deref())
                        .unwrap_or("")
                );
                (
                    ComplianceSeverity::High,
                    "要改定確認（条文直撃）".to_string(),
                    format!(
                        "該当する{art_disp}そのものに未施行改正（{date_label}{amend_suffix}）があります。施行日までに該当条項および社内運用の改定要否を確認してください。"
                    ),
                )
            } else if has_mishiko_law {
                let changed_cnt = m_entry.as_ref().map(|m| m.files.len()).unwrap_or(0);
                (
                    ComplianceSeverity::Medium,
                    "関連法に施行予定".to_string(),
                    format!(
                        "{}に未施行改正（{changed_cnt}条文等・{date_label}{amend_suffix}）が予定されています。関連条文の変更や定義・手続への間接的影響を確認してください。",
                        law.title
                    ),
                )
            } else if recent_amended {
                let latest = law.latest_in_force.as_deref().unwrap_or("");
                (
                    ComplianceSeverity::Info,
                    "直近改正あり".to_string(),
                    format!(
                        "{}は直近2年以内（{latest}）に改正施行されています。文書内容が現行法の要件を反映しているか確認してください。",
                        law.title
                    ),
                )
            } else {
                let latest_str = law.latest_in_force.as_deref().unwrap_or("記録なし");
                (
                    ComplianceSeverity::Ok,
                    "現行確認済".to_string(),
                    format!(
                        "現時点で未施行改正（mishiko）および直近2年以内の改正該当はありません（最終施行日: {latest_str}）。"
                    ),
                )
            };

            let finding_id = format!("{lp}:{}", fn_opt.as_deref().unwrap_or("*"));
            let sort_key = (
                severity_rank(severity),
                if agg.has_citation { 0u8 } else { 1u8 },
                mishiko_date
                    .clone()
                    .unwrap_or_else(|| "9999-99-99".to_string()),
                std::cmp::Reverse(agg.matches.len()),
                law.title.clone(),
                fn_opt.clone().unwrap_or_default(),
            );

            let finding = ComplianceFinding {
                id: finding_id,
                severity,
                severity_label,
                reason,
                law_path: lp,
                law_title: law.title,
                law_num: law.law_num,
                kind_label: law.kind_label,
                file: fn_opt,
                article_num: art_num,
                caption,
                has_mishiko_article,
                has_mishiko_law,
                mishiko_in_force_date: mishiko_date,
                mishiko_amending_law: mishiko_amend,
                mishiko_date_note: mishiko_note,
                mishiko_changed_files,
                latest_in_force: law.latest_in_force,
                recent_amended,
                doc_matches: agg.matches,
            };
            sortable.push((sort_key, finding));
        }

        sortable.sort_by(|a, b| a.0.cmp(&b.0));
        let top_findings: Vec<ComplianceFinding> = sortable
            .into_iter()
            .take(max_laws)
            .map(|(_, f)| f)
            .collect();

        let summary = ComplianceSummary {
            high_risk: top_findings
                .iter()
                .filter(|f| f.severity == ComplianceSeverity::High)
                .count() as i64,
            medium_risk: top_findings
                .iter()
                .filter(|f| f.severity == ComplianceSeverity::Medium)
                .count() as i64,
            recent_amended: top_findings
                .iter()
                .filter(|f| f.severity == ComplianceSeverity::Info)
                .count() as i64,
            ok_count: top_findings
                .iter()
                .filter(|f| f.severity == ComplianceSeverity::Ok)
                .count() as i64,
            total_findings: top_findings.len() as i64,
        };

        Ok(ComplianceCheckResponse {
            doc_title,
            char_count: norm_text.chars().count() as i64,
            line_count: lines.len() as i64,
            summary,
            findings: top_findings,
        })
    }

    /// Analyze a document directly against a live `LawCatalog` and pre-built `CaselawCitationResolver`.
    pub fn check_document(
        &self,
        req: &ComplianceCheckRequest,
        catalog: &LawCatalog,
        resolver: &CaselawCitationResolver,
    ) -> AppResult<ComplianceCheckResponse> {
        catalog.ensure_loaded();
        let ctx = LiveComplianceContext {
            catalog,
            resolver,
            mishiko_idx: catalog.get_mishiko_index(),
        };
        self.check_document_with_context(req, &ctx)
    }
}

/// Build a `lawide_parser::LawCatalogIndex` from a loaded `lawide_git::LawCatalog`.
pub fn build_parser_catalog_index(catalog: &LawCatalog) -> Arc<LawCatalogIndex> {
    catalog.ensure_loaded();
    let entries: Vec<ParserCatalogEntry> = catalog
        .catalog_entries_map()
        .into_values()
        .map(|e| ParserCatalogEntry {
            law_path: e.law_path,
            title: e.title,
            law_num: e.law_num,
            kind: e.kind,
            law_dir: Some(e.law_dir),
            files: None,
        })
        .collect();
    Arc::new(LawCatalogIndex::new(&entries))
}

struct LiveComplianceContext<'a> {
    catalog: &'a LawCatalog,
    resolver: &'a CaselawCitationResolver,
    mishiko_idx: Arc<lawide_git::MishikoIndex>,
}

impl ComplianceContext for LiveComplianceContext<'_> {
    fn all_laws(&self) -> Vec<LawSummary> {
        self.catalog.all_laws()
    }

    fn get_law(&self, law_path: &str) -> Option<LawSummary> {
        self.catalog.get_law(law_path)
    }

    fn article_file_exists(&self, law_path: &str, file_name: &str) -> bool {
        self.catalog
            .repo_dir()
            .join(law_path)
            .join(file_name)
            .is_file()
    }

    fn read_article_header(&self, law_path: &str, file_name: &str) -> (String, Option<String>) {
        let p = self.catalog.repo_dir().join(law_path).join(file_name);
        let fallback_stem = Path::new(file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(file_name)
            .to_string();
        let Ok(mut f) = File::open(&p) else {
            return (fallback_stem, None);
        };
        let mut buf = vec![0u8; 800];
        let n = f.read(&mut buf).unwrap_or(0);
        buf.truncate(n);
        let head = String::from_utf8_lossy(&buf);
        let (art_num, caption) = extract_quick_article_header(&head, file_name);
        let cap_opt = if caption.is_empty() { None } else { Some(caption) };
        (art_num, cap_opt)
    }

    fn get_mishiko_for_law(&self, law_path: &str) -> Option<ComplianceMishikoLawInfo> {
        let m = self.mishiko_idx.by_law.get(law_path)?;
        let files = m
            .files
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    ComplianceMishikoFileInfo {
                        in_force_date: v.in_force_date.clone(),
                        amending_law: v.amending_law.clone(),
                        date_note: v.date_note.clone(),
                    },
                )
            })
            .collect();
        Some(ComplianceMishikoLawInfo {
            earliest_in_force: m.earliest_in_force.clone(),
            amending_law: m.amending_law.clone(),
            date_note: m.date_note.clone(),
            files,
        })
    }

    fn extract_line_citations(&self, norm_text: &str) -> Vec<ComplianceExtractedCitation> {
        // Prepend a synthetic "理　由" header line so `parse_case_detail` enters body mode on line 1
        // and never skips early user lines as court metadata; subtract 1 from returned `line_no`.
        let mut prefixed = String::with_capacity(norm_text.len() + 12);
        prefixed.push_str("理　由\n");
        prefixed.push_str(norm_text);

        let (_sections, case_lines, _cited) = self.resolver.parse_case_detail(&prefixed);
        let mut out = Vec::new();
        for cl in case_lines {
            if cl.line_no <= 1 {
                continue;
            }
            let real_line_no = cl.line_no - 1;
            for sp in cl.spans {
                let Some(target_law) = sp.target_law else {
                    continue;
                };
                let target_file = if sp.resolved { sp.target_file } else { None };
                out.push(ComplianceExtractedCitation {
                    line_no: real_line_no,
                    matched_text: sp.text,
                    target_law,
                    target_file,
                });
            }
        }
        out
    }
}
