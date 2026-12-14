//! Serde DTO models for the Japan Law IDE Viewer REST API and parser interface.
//!
//! Matches `backend/app/models.py` and `frontend/src/types/api.ts` 100% 1:1.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------------------------------------------------------------------------
// Default helper functions for serde
// ---------------------------------------------------------------------------

fn default_ok() -> String {
    "ok".to_string()
}

fn default_true() -> bool {
    true
}

fn default_main() -> String {
    "main".to_string()
}

fn default_statutory() -> String {
    "statutory".to_string()
}

fn default_scope_law() -> String {
    "law".to_string()
}

fn default_one_i32() -> i32 {
    1
}

fn default_sky() -> String {
    "sky".to_string()
}

fn default_project_id() -> String {
    "default".to_string()
}

fn default_compliance_title() -> String {
    "入力文書".to_string()
}

fn default_max_laws() -> usize {
    20
}

fn default_temperature() -> f64 {
    0.2
}

fn default_thinking_mode() -> String {
    "balanced".to_string()
}

fn default_step_done() -> String {
    "done".to_string()
}

fn default_target_article() -> String {
    "article".to_string()
}

fn default_json_object() -> Value {
    serde_json::json!({})
}

fn default_layout_preset() -> String {
    "standard".to_string()
}

fn default_font_family() -> String {
    "sans".to_string()
}

fn default_font_size() -> u8 {
    15
}

fn default_line_height() -> String {
    "normal".to_string()
}

fn default_max_width() -> String {
    "comfortable".to_string()
}

fn default_okurigana_mode() -> String {
    "original".to_string()
}

// ---------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    #[serde(default = "default_ok")]
    pub status: String,
    pub repo_ready: bool,
    pub index_ready: bool,
    #[serde(default)]
    pub total_laws: i64,
    #[serde(default)]
    pub mishiko_laws_count: i64,
    #[serde(default)]
    pub mishiko_articles_count: i64,
    #[serde(default)]
    pub repo_head: Option<String>,
    #[serde(default)]
    pub mishiko_head: Option<String>,
    #[serde(default)]
    pub caselaw_ready: bool,
    #[serde(default)]
    pub caselaw_index_ready: bool,
    #[serde(default)]
    pub total_cases: i64,
    #[serde(default)]
    pub caselaw_head: Option<String>,
    #[serde(default)]
    pub crossref_index_ready: bool,
    #[serde(default)]
    pub total_cross_refs: i64,
    #[serde(default)]
    pub diagnostics_index_ready: bool,
    #[serde(default)]
    pub total_diagnostics: i64,
    #[serde(default = "default_true")]
    pub workspace_ready: bool,
    #[serde(default = "default_true")]
    pub assistant_ready: bool,
    #[serde(default = "default_true")]
    pub comparative_ready: bool,
    #[serde(default)]
    pub glossary_terms_count: i64,
}

impl Default for HealthResponse {
    fn default() -> Self {
        Self {
            status: default_ok(),
            repo_ready: false,
            index_ready: false,
            total_laws: 0,
            mishiko_laws_count: 0,
            mishiko_articles_count: 0,
            repo_head: None,
            mishiko_head: None,
            caselaw_ready: false,
            caselaw_index_ready: false,
            total_cases: 0,
            caselaw_head: None,
            crossref_index_ready: false,
            total_cross_refs: 0,
            diagnostics_index_ready: false,
            total_diagnostics: 0,
            workspace_ready: true,
            assistant_ready: true,
            comparative_ready: true,
            glossary_terms_count: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Laws & TOC
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct KindCount {
    pub kind: String,
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LawSummary {
    pub law_path: String,
    pub kind: String,
    pub kind_label: String,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub number: Option<String>,
    #[serde(default)]
    pub law_num: String,
    pub title: String,
    #[serde(default)]
    pub law_id: String,
    #[serde(default)]
    pub has_mishiko: bool,
    #[serde(default)]
    pub mishiko_article_count: i32,
    #[serde(default)]
    pub revision_count: i32,
    #[serde(default)]
    pub latest_in_force: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LawsResponse {
    pub total: i64,
    #[serde(default)]
    pub kinds: Vec<KindCount>,
    #[serde(default)]
    pub items: Vec<LawSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TocArticleItem {
    pub file: String,
    #[serde(default = "default_main")]
    pub section_type: String,
    #[serde(default)]
    pub article_num: String,
    #[serde(default)]
    pub article_key: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub chapter: String,
    #[serde(default)]
    pub has_mishiko: bool,
}

impl Default for TocArticleItem {
    fn default() -> Self {
        Self {
            file: String::new(),
            section_type: default_main(),
            article_num: String::new(),
            article_key: String::new(),
            caption: String::new(),
            chapter: String::new(),
            has_mishiko: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TocChapterItem {
    pub title: String,
    #[serde(default)]
    pub articles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LawTocResponse {
    pub law: LawSummary,
    #[serde(default)]
    pub articles: Vec<TocArticleItem>,
    #[serde(default)]
    pub chapters: Vec<TocChapterItem>,
    #[serde(default)]
    pub definitions_count: i64,
    #[serde(default)]
    pub mishiko_files: Vec<String>,
    #[serde(default)]
    pub mishiko_next_date: Option<String>,
}

// ---------------------------------------------------------------------------
// Article Parsing & Spans
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ParenRange {
    pub start: usize,
    pub end: usize,
    pub depth: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RefSpanType {
    #[default]
    #[serde(rename = "reference")]
    Reference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DefSpanType {
    #[default]
    #[serde(rename = "definition")]
    Definition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    Relative,
    #[default]
    SameLaw,
    CrossLaw,
}

impl RefKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Relative => "relative",
            Self::SameLaw => "same_law",
            Self::CrossLaw => "cross_law",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RefSpan {
    #[serde(rename = "type", default)]
    pub span_type: RefSpanType,
    pub start: usize,
    pub end: usize,
    pub text: String,
    #[serde(default)]
    pub target_law: Option<String>,
    #[serde(default)]
    pub target_law_title: Option<String>,
    #[serde(default)]
    pub target_file: Option<String>,
    #[serde(default)]
    pub target_para: Option<i32>,
    #[serde(default)]
    pub target_item: Option<String>,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub ref_kind: RefKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefSpan {
    #[serde(rename = "type", default)]
    pub span_type: DefSpanType,
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub term: String,
    #[serde(default = "default_statutory")]
    pub def_kind: String,
    pub def_law: String,
    pub def_file: String,
    #[serde(default)]
    pub def_article_num: String,
    #[serde(default)]
    pub def_para: Option<i32>,
    #[serde(default)]
    pub def_text: String,
}

impl Default for DefSpan {
    fn default() -> Self {
        Self {
            span_type: DefSpanType::Definition,
            start: 0,
            end: 0,
            text: String::new(),
            term: String::new(),
            def_kind: default_statutory(),
            def_law: String::new(),
            def_file: String::new(),
            def_article_num: String::new(),
            def_para: None,
            def_text: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ArticleSpan {
    Reference(RefSpan),
    Definition(DefSpan),
}

impl ArticleSpan {
    pub fn start(&self) -> usize {
        match self {
            Self::Reference(r) => r.start,
            Self::Definition(d) => d.start,
        }
    }

    pub fn end(&self) -> usize {
        match self {
            Self::Reference(r) => r.end,
            Self::Definition(d) => d.end,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ParagraphKind {
    Heading,
    #[default]
    Paragraph,
    Item,
    Subitem,
    Blank,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ParsedParagraph {
    pub line_no: i32,
    #[serde(default)]
    pub para_num: Option<i32>,
    pub text: String,
    #[serde(default)]
    pub kind: ParagraphKind,
    #[serde(default)]
    pub indent_level: i32,
    #[serde(default)]
    pub spans: Vec<ArticleSpan>,
    #[serde(default)]
    pub parens: Vec<ParenRange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinitionInfo {
    pub term: String,
    #[serde(default = "default_statutory")]
    pub def_kind: String,
    pub def_law: String,
    pub def_file: String,
    #[serde(default)]
    pub def_article_num: String,
    #[serde(default)]
    pub def_para: Option<i32>,
    #[serde(default)]
    pub def_text: String,
    #[serde(default = "default_scope_law")]
    pub scope: String,
}

impl Default for DefinitionInfo {
    fn default() -> Self {
        Self {
            term: String::new(),
            def_kind: default_statutory(),
            def_law: String::new(),
            def_file: String::new(),
            def_article_num: String::new(),
            def_para: None,
            def_text: String::new(),
            scope: default_scope_law(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceSummary {
    pub text: String,
    #[serde(default)]
    pub target_law: Option<String>,
    #[serde(default)]
    pub target_law_title: Option<String>,
    #[serde(default)]
    pub target_file: Option<String>,
    #[serde(default)]
    pub target_para: Option<i32>,
    #[serde(default)]
    pub target_item: Option<String>,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub ref_kind: RefKind,
    #[serde(default = "default_one_i32")]
    pub line_no: i32,
}

impl Default for ReferenceSummary {
    fn default() -> Self {
        Self {
            text: String::new(),
            target_law: None,
            target_law_title: None,
            target_file: None,
            target_para: None,
            target_item: None,
            resolved: false,
            ref_kind: RefKind::SameLaw,
            line_no: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ParsedArticleResult {
    #[serde(default)]
    pub article_num: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub paragraphs: Vec<ParsedParagraph>,
    #[serde(default)]
    pub definitions_in_article: Vec<DefinitionInfo>,
    #[serde(default)]
    pub outgoing_refs: Vec<ReferenceSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MishikoSummary {
    #[serde(default)]
    pub in_force_date: Option<String>,
    #[serde(default)]
    pub date_note: Option<String>,
    #[serde(default)]
    pub amending_law: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArticleResponse {
    pub law: LawSummary,
    pub file: String,
    pub article_num: String,
    pub caption: String,
    #[serde(default = "default_main")]
    pub branch: String,
    #[serde(default)]
    pub as_of_date: Option<String>,
    #[serde(default)]
    pub commit_sha: Option<String>,
    #[serde(default)]
    pub in_force_date: Option<String>,
    pub raw_markdown: String,
    #[serde(default)]
    pub has_mishiko: bool,
    #[serde(default)]
    pub mishiko_summary: Option<MishikoSummary>,
    #[serde(default)]
    pub paragraphs: Vec<ParsedParagraph>,
    #[serde(default)]
    pub definitions_in_article: Vec<DefinitionInfo>,
    #[serde(default)]
    pub outgoing_refs: Vec<ReferenceSummary>,
}

// ---------------------------------------------------------------------------
// Hover
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HoverParagraph {
    pub line_no: i32,
    #[serde(default)]
    pub para_num: Option<i32>,
    pub text: String,
    #[serde(default)]
    pub highlighted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HoverResponse {
    pub law_path: String,
    pub law_title: String,
    pub law_num: String,
    pub file: String,
    pub article_num: String,
    pub caption: String,
    #[serde(default)]
    pub target_para: Option<i32>,
    #[serde(default)]
    pub paragraphs: Vec<HoverParagraph>,
    #[serde(default)]
    pub has_mishiko: bool,
    #[serde(default)]
    pub as_of_date: Option<String>,
    #[serde(default)]
    pub resolved_in_force_date: Option<String>,
    #[serde(default)]
    pub predates_history: bool,
    #[serde(default)]
    pub amended_since: bool,
    #[serde(default)]
    pub amendment_count_since: i32,
    #[serde(default)]
    pub latest_in_force_date: Option<String>,
}

// ---------------------------------------------------------------------------
// Blame, History, Diff
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BlameLine {
    pub line_no: i32,
    pub commit_sha: String,
    pub author: String,
    #[serde(default)]
    pub in_force: Option<String>,
    #[serde(default)]
    pub promulgated: Option<String>,
    #[serde(default)]
    pub is_initial_egov: bool,
    #[serde(default)]
    pub amending_laws: Vec<String>,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleBlameResponse {
    pub law_path: String,
    pub file: String,
    #[serde(default)]
    pub lines: Vec<BlameLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RevisionEntry {
    pub commit_sha: String,
    #[serde(default)]
    pub in_force: Option<String>,
    #[serde(default)]
    pub promulgated: Option<String>,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub amending_laws: Vec<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub lines_added: i32,
    #[serde(default)]
    pub lines_deleted: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleHistoryResponse {
    pub law_path: String,
    pub file: String,
    #[serde(default)]
    pub revisions: Vec<RevisionEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DiffOp {
    #[default]
    Equal,
    Insert,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DiffSegment {
    pub op: DiffOp,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DiffRowType {
    #[default]
    Equal,
    Insert,
    Delete,
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DiffRow {
    #[serde(rename = "type")]
    pub row_type: DiffRowType,
    #[serde(default)]
    pub old_line_no: Option<i32>,
    #[serde(default)]
    pub new_line_no: Option<i32>,
    #[serde(default)]
    pub old_segments: Vec<DiffSegment>,
    #[serde(default)]
    pub new_segments: Vec<DiffSegment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DiffStats {
    #[serde(default)]
    pub added: i32,
    #[serde(default)]
    pub deleted: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleDiffResponse {
    pub law_path: String,
    pub file: String,
    pub from_label: String,
    pub to_label: String,
    #[serde(default)]
    pub from_sha: Option<String>,
    #[serde(default)]
    pub to_sha: Option<String>,
    pub from_text: String,
    pub to_text: String,
    #[serde(default)]
    pub rows: Vec<DiffRow>,
    #[serde(default)]
    pub stats: DiffStats,
}

// ---------------------------------------------------------------------------
// Mishiko
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleMishikoResponse {
    pub law_path: String,
    pub file: String,
    #[serde(default)]
    pub has_changes: bool,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub in_force_date: Option<String>,
    #[serde(default)]
    pub promulgated_date: Option<String>,
    #[serde(default)]
    pub date_note: Option<String>,
    #[serde(default)]
    pub amending_law: Option<String>,
    #[serde(default)]
    pub commit_sha: Option<String>,
    #[serde(default)]
    pub diff: Option<ArticleDiffResponse>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MishikoChangedFile {
    pub file: String,
    pub status: String,
    #[serde(default)]
    pub article_num: String,
    #[serde(default)]
    pub caption: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MishikoLawItem {
    pub law_path: String,
    pub law_title: String,
    #[serde(default)]
    pub law_num: String,
    #[serde(default)]
    pub kind_label: String,
    #[serde(default)]
    pub in_force_date: Option<String>,
    #[serde(default)]
    pub date_note: Option<String>,
    #[serde(default)]
    pub amending_law: Option<String>,
    #[serde(default)]
    pub changed_files: Vec<MishikoChangedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MishikoUpcomingResponse {
    #[serde(default)]
    pub total_laws: i64,
    #[serde(default)]
    pub total_articles: i64,
    #[serde(default)]
    pub items: Vec<MishikoLawItem>,
}

// ---------------------------------------------------------------------------
// References
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct IncomingReference {
    pub source_law: String,
    pub source_law_title: String,
    pub source_file: String,
    #[serde(default)]
    pub source_article_num: String,
    #[serde(default)]
    pub source_caption: String,
    pub line_no: i32,
    pub snippet: String,
    #[serde(default)]
    pub source_kind_label: Option<String>,
    #[serde(default)]
    pub is_junyo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleReferencesResponse {
    pub law_path: String,
    pub file: String,
    #[serde(default)]
    pub incoming: Vec<IncomingReference>,
    #[serde(default)]
    pub outgoing: Vec<ReferenceSummary>,
    #[serde(default)]
    pub definitions: Vec<DefinitionInfo>,
    #[serde(default)]
    pub cross_law_incoming: Vec<IncomingReference>,
    #[serde(default)]
    pub cross_law_incoming_total: i64,
    #[serde(default)]
    pub cross_law_law_level_total: i64,
    #[serde(default)]
    pub crossref_index_ready: bool,
}

// ---------------------------------------------------------------------------
// Junyo & Substitution Macro Expansion (準用・読替え)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct JunyoSubstitution {
    pub old_text: String,
    pub new_text: String,
    #[serde(default)]
    pub scope_note: Option<String>,
    #[serde(default)]
    pub applied_count: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct JunyoSegment {
    pub op: DiffOp,
    pub text: String,
    #[serde(default)]
    pub rule_index: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct JunyoExpandedParagraph {
    #[serde(default)]
    pub para_num: Option<i32>,
    pub original_text: String,
    pub expanded_text: String,
    #[serde(default)]
    pub segments: Vec<JunyoSegment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct JunyoExpansion {
    pub id: String,
    pub source_line_no: i32,
    #[serde(default)]
    pub source_para_num: Option<i32>,
    pub source_clause: String,
    pub target_law: String,
    pub target_law_title: String,
    pub target_file: String,
    pub target_article_num: String,
    #[serde(default)]
    pub target_caption: Option<String>,
    #[serde(default)]
    pub target_paras: Vec<i32>,
    #[serde(default)]
    pub substitutions: Vec<JunyoSubstitution>,
    pub original_text: String,
    pub expanded_text: String,
    #[serde(default)]
    pub expanded_paragraphs: Vec<JunyoExpandedParagraph>,
    #[serde(default)]
    pub nested_junyo_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleJunyoResponse {
    pub law_path: String,
    pub file: String,
    pub article_num: String,
    #[serde(default)]
    pub as_of_date: Option<String>,
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub expansions: Vec<JunyoExpansion>,
}

// ---------------------------------------------------------------------------
// Cross-Law Reference Call Graph (参照関係グラフ)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GraphNodeType {
    #[default]
    Center,
    OutgoingSame,
    OutgoingCross,
    IncomingSame,
    IncomingCross,
    Case,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: String,
    pub node_type: GraphNodeType,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub court_group: Option<String>,
    #[serde(default = "default_one_i32")]
    pub ref_count: i32,
    #[serde(default)]
    pub decision_date: Option<String>,
    #[serde(default)]
    pub has_mishiko: bool,
}

impl Default for GraphNode {
    fn default() -> Self {
        Self {
            id: String::new(),
            node_type: GraphNodeType::Center,
            law_path: None,
            file: None,
            case_id: None,
            title: String::new(),
            subtitle: None,
            badge: None,
            court_group: None,
            ref_count: 1,
            decision_date: None,
            has_mishiko: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GraphEdgeType {
    #[default]
    Cites,
    CitedBy,
    Junyo,
    CaseCites,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GraphEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub edge_type: GraphEdgeType,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GraphStats {
    #[serde(default)]
    pub outgoing_count: i64,
    #[serde(default)]
    pub incoming_same_count: i64,
    #[serde(default)]
    pub incoming_cross_count: i64,
    #[serde(default)]
    pub case_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleGraphResponse {
    pub law_path: String,
    pub file: String,
    pub center: GraphNode,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
    #[serde(default)]
    pub stats: GraphStats,
    #[serde(default)]
    pub crossref_index_ready: bool,
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SearchArticleHit {
    pub law_path: String,
    pub law_title: String,
    pub kind_label: String,
    pub file: String,
    #[serde(default)]
    pub article_num: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub has_mishiko: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CaseSearchHit {
    pub case_id: String,
    pub path: String,
    pub court: String,
    pub court_group: String,
    pub court_group_label: String,
    #[serde(default)]
    pub decision_date: Option<String>,
    #[serde(default)]
    pub case_no: String,
    #[serde(default)]
    pub case_name: String,
    #[serde(default)]
    pub case_type: String,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub cited_count: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SearchResponse {
    pub query: String,
    #[serde(default)]
    pub laws: Vec<LawSummary>,
    #[serde(default)]
    pub articles: Vec<SearchArticleHit>,
    #[serde(default)]
    pub cases: Vec<CaseSearchHit>,
}

// ---------------------------------------------------------------------------
// Case Law (裁判例)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CourtCount {
    pub court: String,
    pub court_group: String,
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CourtGroupCount {
    pub group: String,
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct YearCount {
    pub year: i32,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CaseTypeCount {
    pub case_type: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CaseSummary {
    pub case_id: String,
    pub path: String,
    pub court: String,
    pub court_group: String,
    pub court_group_label: String,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub month: Option<i32>,
    #[serde(default)]
    pub decision_date: Option<String>,
    #[serde(default)]
    pub case_no: String,
    #[serde(default)]
    pub case_name: String,
    #[serde(default)]
    pub case_type: String,
    #[serde(default)]
    pub decision_type: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub cited_laws: Vec<String>,
    #[serde(default)]
    pub cited_law_titles: Vec<String>,
    #[serde(default)]
    pub cited_count: i32,
    #[serde(default)]
    pub commit_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CaseListResponse {
    pub total: i64,
    #[serde(default)]
    pub courts: Vec<CourtCount>,
    #[serde(default)]
    pub court_groups: Vec<CourtGroupCount>,
    #[serde(default)]
    pub years: Vec<YearCount>,
    #[serde(default)]
    pub case_types: Vec<CaseTypeCount>,
    #[serde(default)]
    pub items: Vec<CaseSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseSection {
    pub title: String,
    pub line_no: i32,
    #[serde(default = "default_one_i32")]
    pub level: i32,
}

impl Default for CaseSection {
    fn default() -> Self {
        Self {
            title: String::new(),
            line_no: 1,
            level: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CaseLineKind {
    Heading,
    Section,
    Meta,
    #[default]
    Paragraph,
    Blank,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CaseLine {
    pub line_no: i32,
    pub text: String,
    #[serde(default)]
    pub kind: CaseLineKind,
    #[serde(default)]
    pub spans: Vec<RefSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitedStatute {
    pub text: String,
    #[serde(default)]
    pub target_law: Option<String>,
    #[serde(default)]
    pub target_law_title: Option<String>,
    #[serde(default)]
    pub target_file: Option<String>,
    #[serde(default)]
    pub target_article_num: Option<String>,
    #[serde(default)]
    pub target_para: Option<i32>,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default = "default_one_i32")]
    pub occurrences: i32,
    #[serde(default = "default_one_i32")]
    pub first_line_no: i32,
    #[serde(default)]
    pub amended_since: bool,
    #[serde(default)]
    pub amendment_count_since: i32,
    #[serde(default)]
    pub latest_in_force_date: Option<String>,
    #[serde(default)]
    pub predates_history: bool,
}

impl Default for CitedStatute {
    fn default() -> Self {
        Self {
            text: String::new(),
            target_law: None,
            target_law_title: None,
            target_file: None,
            target_article_num: None,
            target_para: None,
            resolved: false,
            occurrences: 1,
            first_line_no: 1,
            amended_since: false,
            amendment_count_since: 0,
            latest_in_force_date: None,
            predates_history: false,
        }
    }
}

pub type CaseCitation = CitedStatute;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CaseDetailResponse {
    pub case: CaseSummary,
    pub raw_text: String,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub commit_message: Option<String>,
    #[serde(default)]
    pub sections: Vec<CaseSection>,
    #[serde(default)]
    pub lines: Vec<CaseLine>,
    #[serde(default)]
    pub cited_statutes: Vec<CitedStatute>,
    #[serde(default)]
    pub related_cases: Vec<CaseSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleCasesResponse {
    pub law_path: String,
    pub file: String,
    #[serde(default)]
    pub article_num: String,
    #[serde(default)]
    pub total_exact: i64,
    #[serde(default)]
    pub total_law: i64,
    #[serde(default)]
    pub exact_article_cases: Vec<CaseSummary>,
    #[serde(default)]
    pub law_level_cases: Vec<CaseSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TopCitedLaw {
    pub law_path: String,
    pub law_title: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CaselawStatsResponse {
    pub caselaw_ready: bool,
    pub index_ready: bool,
    #[serde(default)]
    pub total_cases: i64,
    #[serde(default)]
    pub courts: Vec<CourtCount>,
    #[serde(default)]
    pub court_groups: Vec<CourtGroupCount>,
    #[serde(default)]
    pub years: Vec<YearCount>,
    #[serde(default)]
    pub case_types: Vec<CaseTypeCount>,
    #[serde(default)]
    pub top_cited_laws: Vec<TopCitedLaw>,
}

// ---------------------------------------------------------------------------
// Feature 5: Workspace Annotations & Legal Research Notes (リサーチノート)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HighlightColor {
    #[default]
    Amber,
    Sky,
    Emerald,
    Rose,
    Violet,
}

impl HighlightColor {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Amber => "amber",
            Self::Sky => "sky",
            Self::Emerald => "emerald",
            Self::Rose => "rose",
            Self::Violet => "violet",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "amber" => Some(Self::Amber),
            "sky" => Some(Self::Sky),
            "emerald" => Some(Self::Emerald),
            "rose" => Some(Self::Rose),
            "violet" => Some(Self::Violet),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    #[default]
    Article,
    Case,
}

impl TargetKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Article => "article",
            Self::Case => "case",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    #[default]
    Markdown,
    Json,
}

impl ExportFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Json => "json",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_sky")]
    pub color: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub note_count: i64,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived_at: Option<String>,
    #[serde(default)]
    pub chat_count: i64,
}

impl Default for ProjectSummary {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            description: String::new(),
            color: default_sky(),
            created_at: String::new(),
            updated_at: String::new(),
            note_count: 0,
            archived: false,
            pinned: false,
            archived_at: None,
            chat_count: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCreateRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_sky")]
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProjectUpdateRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProjectDuplicateRequest {
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WorkspaceProjectsResponse {
    #[serde(default)]
    pub projects: Vec<ProjectSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationItem {
    pub id: String,
    pub project_id: String,
    pub target_kind: TargetKind,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
    pub target_title: String,
    pub line_no: i32,
    #[serde(default)]
    pub para_num: Option<i32>,
    #[serde(default)]
    pub quote_text: String,
    #[serde(default)]
    pub memo: String,
    #[serde(default)]
    pub color: HighlightColor,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationCreateRequest {
    #[serde(default = "default_project_id")]
    pub project_id: String,
    pub target_kind: TargetKind,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default)]
    pub target_title: String,
    #[serde(default = "default_one_i32")]
    pub line_no: i32,
    #[serde(default)]
    pub para_num: Option<i32>,
    #[serde(default)]
    pub quote_text: String,
    #[serde(default)]
    pub memo: String,
    #[serde(default)]
    pub color: HighlightColor,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AnnotationUpdateRequest {
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub target_title: Option<String>,
    #[serde(default)]
    pub line_no: Option<i32>,
    #[serde(default)]
    pub para_num: Option<i32>,
    #[serde(default)]
    pub quote_text: Option<String>,
    #[serde(default)]
    pub memo: Option<String>,
    #[serde(default)]
    pub color: Option<HighlightColor>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WorkspaceAnnotationsResponse {
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub items: Vec<AnnotationItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceDeleteResponse {
    #[serde(default = "default_true")]
    pub deleted: bool,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceExportResponse {
    pub project_id: String,
    pub project_name: String,
    pub format: ExportFormat,
    pub filename: String,
    pub content: String,
}

// ---------------------------------------------------------------------------
// Feature 6: Mishiko Calendar & Compliance Impact Check
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MishikoCalendarLaw {
    pub law_path: String,
    pub law_title: String,
    #[serde(default)]
    pub law_num: String,
    #[serde(default)]
    pub kind_label: String,
    #[serde(default)]
    pub amending_law: Option<String>,
    #[serde(default)]
    pub date_note: Option<String>,
    #[serde(default)]
    pub article_count: i64,
    #[serde(default)]
    pub sample_file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MishikoCalendarDay {
    pub date: String,
    #[serde(default)]
    pub law_count: i64,
    #[serde(default)]
    pub article_count: i64,
    #[serde(default)]
    pub laws: Vec<MishikoCalendarLaw>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MishikoCalendarMonth {
    pub ym: String,
    pub year: i32,
    pub month: i32,
    #[serde(default)]
    pub law_count: i64,
    #[serde(default)]
    pub article_count: i64,
    #[serde(default)]
    pub days: Vec<MishikoCalendarDay>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MishikoCalendarResponse {
    #[serde(default)]
    pub total_laws: i64,
    #[serde(default)]
    pub total_articles: i64,
    #[serde(default)]
    pub undated_count: i64,
    #[serde(default)]
    pub months: Vec<MishikoCalendarMonth>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceCheckRequest {
    pub text: String,
    #[serde(default = "default_compliance_title")]
    pub title: String,
    #[serde(default = "default_max_laws")]
    pub max_laws: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ComplianceMatchType {
    #[default]
    Citation,
    Keyword,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComplianceMatchLocation {
    pub line_no: i32,
    pub snippet: String,
    pub matched_text: String,
    pub match_type: ComplianceMatchType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ComplianceSeverity {
    High,
    Medium,
    Info,
    #[default]
    Ok,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComplianceFinding {
    pub id: String,
    pub severity: ComplianceSeverity,
    pub severity_label: String,
    pub reason: String,
    pub law_path: String,
    pub law_title: String,
    #[serde(default)]
    pub law_num: String,
    #[serde(default)]
    pub kind_label: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub article_num: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub has_mishiko_article: bool,
    #[serde(default)]
    pub has_mishiko_law: bool,
    #[serde(default)]
    pub mishiko_in_force_date: Option<String>,
    #[serde(default)]
    pub mishiko_amending_law: Option<String>,
    #[serde(default)]
    pub mishiko_date_note: Option<String>,
    #[serde(default)]
    pub mishiko_changed_files: Vec<String>,
    #[serde(default)]
    pub latest_in_force: Option<String>,
    #[serde(default)]
    pub recent_amended: bool,
    #[serde(default)]
    pub doc_matches: Vec<ComplianceMatchLocation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComplianceSummary {
    #[serde(default)]
    pub high_risk: i64,
    #[serde(default)]
    pub medium_risk: i64,
    #[serde(default)]
    pub recent_amended: i64,
    #[serde(default)]
    pub ok_count: i64,
    #[serde(default)]
    pub total_findings: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComplianceCheckResponse {
    pub doc_title: String,
    pub char_count: i64,
    pub line_count: i64,
    pub summary: ComplianceSummary,
    #[serde(default)]
    pub findings: Vec<ComplianceFinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CompliancePreset {
    pub id: String,
    pub title: String,
    pub category: String,
    pub description: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CompliancePresetsResponse {
    #[serde(default)]
    pub presets: Vec<CompliancePreset>,
}

// ---------------------------------------------------------------------------
// Feature 7: Legal Linter & Statutory Diagnostics (法令 Linter / 問題パネル)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ComplexityGrade {
    #[default]
    A,
    B,
    C,
    D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleComplexityMetrics {
    #[serde(default)]
    pub char_count: i64,
    #[serde(default)]
    pub paragraph_count: i64,
    #[serde(default)]
    pub max_paren_depth: i32,
    #[serde(default)]
    pub total_parens: i64,
    #[serde(default)]
    pub ref_count: i64,
    #[serde(default)]
    pub unresolved_ref_count: i64,
    #[serde(default)]
    pub complexity_score: i32,
    #[serde(default)]
    pub complexity_grade: ComplexityGrade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSource {
    Vulnerability,
    #[default]
    Linter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    #[default]
    Info,
}

impl DiagnosticSeverity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "error" => Self::Error,
            "warning" => Self::Warning,
            _ => Self::Info,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DiagnosticItem {
    pub id: String,
    pub source: DiagnosticSource,
    pub severity: DiagnosticSeverity,
    pub category: String,
    pub category_label: String,
    pub message: String,
    #[serde(default)]
    pub line_no: Option<i32>,
    #[serde(default)]
    pub snippet: Option<String>,
    #[serde(default)]
    pub reviewed: bool,
    #[serde(default)]
    pub review_verdict: Option<String>,
    #[serde(default)]
    pub review_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleDiagnosticsResponse {
    pub law_path: String,
    pub file: String,
    #[serde(default)]
    pub article_num: String,
    #[serde(default)]
    pub index_ready: bool,
    #[serde(default)]
    pub metrics: ArticleComplexityMetrics,
    #[serde(default)]
    pub error_count: i64,
    #[serde(default)]
    pub warning_count: i64,
    #[serde(default)]
    pub info_count: i64,
    #[serde(default)]
    pub vulnerability_count: i64,
    #[serde(default)]
    pub items: Vec<DiagnosticItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DiagnosticCategoryCount {
    pub category: String,
    pub label: String,
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub reviewed_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GlobalDiagnosticItem {
    pub id: String,
    pub law_path: String,
    #[serde(default)]
    pub law_title: String,
    #[serde(default)]
    pub kind_label: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub article_num: Option<String>,
    pub severity: DiagnosticSeverity,
    pub category: String,
    pub category_label: String,
    pub message: String,
    #[serde(default)]
    pub line_no: Option<i32>,
    #[serde(default)]
    pub snippet: Option<String>,
    #[serde(default)]
    pub reviewed: bool,
    #[serde(default)]
    pub review_verdict: Option<String>,
    #[serde(default)]
    pub review_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GlobalDiagnosticsResponse {
    #[serde(default)]
    pub index_ready: bool,
    #[serde(default)]
    pub total_flags: i64,
    #[serde(default)]
    pub total_reviewed: i64,
    #[serde(default)]
    pub drafting_error_count: i64,
    #[serde(default)]
    pub filtered_total: i64,
    #[serde(default)]
    pub categories: Vec<DiagnosticCategoryCount>,
    #[serde(default)]
    pub items: Vec<GlobalDiagnosticItem>,
}

// ---------------------------------------------------------------------------
// Feature 8: Statute × Case Law Analytics Dashboard (分析ダッシュボード)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct YearlyCaseCount {
    pub year: i32,
    pub total: i64,
    #[serde(default)]
    pub supreme: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RankedLawMetric {
    pub law_path: String,
    pub law_title: String,
    #[serde(default)]
    pub kind_label: String,
    pub count: i64,
    #[serde(default)]
    pub extra: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RankedArticleMetric {
    pub law_path: String,
    pub law_title: String,
    pub file: String,
    #[serde(default)]
    pub article_num: String,
    #[serde(default)]
    pub caption: Option<String>,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MonthlyMishikoMetric {
    pub ym: String,
    pub year: i32,
    pub month: i32,
    pub law_count: i64,
    pub article_count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AnalyticsOverviewResponse {
    #[serde(default)]
    pub total_laws: i64,
    #[serde(default)]
    pub total_articles: i64,
    #[serde(default)]
    pub total_cases: i64,
    #[serde(default)]
    pub total_cross_refs: i64,
    #[serde(default)]
    pub total_diagnostics: i64,
    #[serde(default)]
    pub mishiko_laws_count: i64,
    #[serde(default)]
    pub mishiko_articles_count: i64,
    #[serde(default)]
    pub cases_by_year: Vec<YearlyCaseCount>,
    #[serde(default)]
    pub cases_by_court_group: Vec<Value>,
    #[serde(default)]
    pub cases_by_type: Vec<Value>,
    #[serde(default)]
    pub top_cited_laws: Vec<RankedLawMetric>,
    #[serde(default)]
    pub top_cited_articles: Vec<RankedArticleMetric>,
    #[serde(default)]
    pub top_crossref_laws: Vec<RankedLawMetric>,
    #[serde(default)]
    pub top_amended_laws: Vec<RankedLawMetric>,
    #[serde(default)]
    pub mishiko_by_month: Vec<MonthlyMishikoMetric>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ArticleTrendResponse {
    pub law_path: String,
    pub file: String,
    #[serde(default)]
    pub article_num: String,
    #[serde(default)]
    pub total_cases: i64,
    #[serde(default)]
    pub peak_year: Option<i32>,
    #[serde(default)]
    pub peak_count: i64,
    #[serde(default)]
    pub by_year: Vec<YearlyCaseCount>,
}

// ---------------------------------------------------------------------------
// Feature 9: Local AI / Legal RAG Assistant (AI 法令・判例アシスタント)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AssistantProvider {
    #[default]
    Local,
    Ollama,
    OpenaiCompat,
    Gemini,
    Anthropic,
}

impl AssistantProvider {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Ollama => "ollama",
            Self::OpenaiCompat => "openai_compat",
            Self::Gemini => "gemini",
            Self::Anthropic => "anthropic",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "local" => Some(Self::Local),
            "ollama" => Some(Self::Ollama),
            "openai_compat" => Some(Self::OpenaiCompat),
            "gemini" => Some(Self::Gemini),
            "anthropic" => Some(Self::Anthropic),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AssistantAction {
    Explain,
    AmendmentImpact,
    CaseSummary,
    TranslateEn,
    #[default]
    Custom,
}

impl AssistantAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Explain => "explain",
            Self::AmendmentImpact => "amendment_impact",
            Self::CaseSummary => "case_summary",
            Self::TranslateEn => "translate_en",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AssistantRole {
    #[default]
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssistantCitation {
    pub kind: TargetKind,
    pub label: String,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssistantHistoryMessage {
    pub role: AssistantRole,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingMode {
    Fast,
    #[default]
    Balanced,
    Deep,
}

impl ThinkingMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Balanced => "balanced",
            Self::Deep => "deep",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fast" => Some(Self::Fast),
            "balanced" => Some(Self::Balanced),
            "deep" => Some(Self::Deep),
            _ => None,
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        Self::from_str_opt(s).unwrap_or(Self::Balanced)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinkingStep {
    pub phase: String,
    pub label: String,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default = "default_step_done")]
    pub status: String,
    #[serde(default)]
    pub duration_ms: Option<i64>,
}

impl Default for ThinkingStep {
    fn default() -> Self {
        Self {
            phase: String::new(),
            label: String::new(),
            detail: None,
            status: default_step_done(),
            duration_ms: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssistantChatRequest {
    #[serde(default)]
    pub target_kind: TargetKind,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default)]
    pub as_of_date: Option<String>,
    #[serde(default)]
    pub action: AssistantAction,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub history: Vec<AssistantHistoryMessage>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub thinking_mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssistantChatResponse {
    pub answer_markdown: String,
    pub provider_used: String,
    pub model_used: String,
    pub action: String,
    pub context_title: String,
    #[serde(default)]
    pub context_badges: Vec<String>,
    #[serde(default)]
    pub citations: Vec<AssistantCitation>,
    #[serde(default)]
    pub fallback_notice: Option<String>,
    #[serde(default)]
    pub latency_ms: i64,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub message_id: Option<String>,
    #[serde(default)]
    pub thinking_text: Option<String>,
    #[serde(default)]
    pub thinking_steps: Vec<ThinkingStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatSessionSummary {
    pub id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    pub title: String,
    #[serde(default = "default_target_article")]
    pub target_kind: String,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub message_count: i64,
    #[serde(default)]
    pub last_message_preview: String,
    pub created_at: String,
    pub updated_at: String,
}

impl Default for ChatSessionSummary {
    fn default() -> Self {
        Self {
            id: String::new(),
            project_id: None,
            title: String::new(),
            target_kind: default_target_article(),
            law_path: None,
            file: None,
            case_id: None,
            archived: false,
            pinned: false,
            message_count: 0,
            last_message_preview: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChatSessionListResponse {
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub items: Vec<ChatSessionSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatSessionCreateRequest {
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default = "default_target_article")]
    pub target_kind: String,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
}

impl Default for ChatSessionCreateRequest {
    fn default() -> Self {
        Self {
            project_id: None,
            title: None,
            target_kind: default_target_article(),
            law_path: None,
            file: None,
            case_id: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChatMessageRecord {
    pub id: String,
    pub session_id: String,
    pub role: String,
    #[serde(default)]
    pub action: Option<String>,
    pub content: String,
    #[serde(default)]
    pub thinking_text: Option<String>,
    #[serde(default)]
    pub thinking_steps: Vec<ThinkingStep>,
    #[serde(default)]
    pub citations: Vec<AssistantCitation>,
    #[serde(default)]
    pub provider_used: Option<String>,
    #[serde(default)]
    pub model_used: Option<String>,
    #[serde(default)]
    pub fallback_notice: Option<String>,
    #[serde(default)]
    pub latency_ms: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChatSessionDetailResponse {
    pub session: ChatSessionSummary,
    #[serde(default)]
    pub messages: Vec<ChatMessageRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChatSessionUpdateRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssistantContextPromptRequest {
    #[serde(default)]
    pub target_kind: TargetKind,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default)]
    pub as_of_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssistantContextPromptResponse {
    pub title: String,
    pub prompt_text: String,
    pub char_count: i64,
    #[serde(default)]
    pub citations: Vec<AssistantCitation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssistantConfigRequest {
    #[serde(default)]
    pub provider: AssistantProvider,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default = "default_temperature")]
    pub temperature: f64,
    #[serde(default)]
    pub thinking_mode: Option<String>,
}

impl Default for AssistantConfigRequest {
    fn default() -> Self {
        Self {
            provider: AssistantProvider::Local,
            model: String::new(),
            base_url: String::new(),
            api_key: None,
            temperature: default_temperature(),
            thinking_mode: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssistantStatusResponse {
    pub active_provider: AssistantProvider,
    pub active_model: String,
    pub base_url: String,
    pub has_api_key: bool,
    #[serde(default)]
    pub configured_providers: Vec<String>,
    #[serde(default)]
    pub api_key_hints: BTreeMap<String, String>,
    pub ollama_available: bool,
    #[serde(default)]
    pub ollama_models: Vec<String>,
    #[serde(default)]
    pub env_providers_detected: Vec<String>,
    #[serde(default)]
    pub supported_providers: Vec<Value>,
    #[serde(default = "default_thinking_mode")]
    pub thinking_mode: String,
    #[serde(default)]
    pub persisted: bool,
}

impl Default for AssistantStatusResponse {
    fn default() -> Self {
        Self {
            active_provider: AssistantProvider::Local,
            active_model: String::new(),
            base_url: String::new(),
            has_api_key: false,
            configured_providers: Vec::new(),
            api_key_hints: BTreeMap::new(),
            ollama_available: false,
            ollama_models: Vec::new(),
            env_providers_detected: Vec::new(),
            supported_providers: Vec::new(),
            thinking_mode: default_thinking_mode(),
            persisted: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssistantTestResponse {
    pub ok: bool,
    pub provider: AssistantProvider,
    pub message: String,
    #[serde(default)]
    pub available_models: Vec<String>,
    #[serde(default)]
    pub latency_ms: i64,
}

// ---------------------------------------------------------------------------
// Feature 10: Bilingual JP/EN Glossary & Comparative Global Law
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BilingualGlossaryTerm {
    pub ja: String,
    pub en: String,
    #[serde(default)]
    pub reading: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub note: String,
    #[serde(default = "default_one_i32")]
    pub occurrences: i32,
}

impl Default for BilingualGlossaryTerm {
    fn default() -> Self {
        Self {
            ja: String::new(),
            en: String::new(),
            reading: String::new(),
            category: String::new(),
            note: String::new(),
            occurrences: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BilingualParagraphPair {
    #[serde(default)]
    pub para_num: Option<i32>,
    pub line_no: i32,
    pub ja_text: String,
    #[serde(default)]
    pub en_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BilingualArticleResponse {
    pub law_path: String,
    pub law_title: String,
    #[serde(default)]
    pub law_title_en: Option<String>,
    pub file: String,
    pub article_num: String,
    #[serde(default)]
    pub article_num_en: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub caption_en: Option<String>,
    pub has_official_translation: bool,
    #[serde(default)]
    pub translation_source: Option<String>,
    pub jlt_search_url: String,
    #[serde(default)]
    pub pairs: Vec<BilingualParagraphPair>,
    #[serde(default)]
    pub glossary_terms: Vec<BilingualGlossaryTerm>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComparativeJurisdiction {
    pub id: String,
    pub label_ja: String,
    pub label_en: String,
    pub flag: String,
    pub region: String,
    #[serde(default)]
    pub corpus_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComparativePreset {
    pub id: String,
    pub title: String,
    pub topic: String,
    pub description: String,
    pub jp_law_path: String,
    pub jp_file: String,
    pub jp_label: String,
    pub foreign_jurisdiction: String,
    pub foreign_flag: String,
    pub foreign_label: String,
    pub foreign_provision_path: String,
    #[serde(default)]
    pub comparison_notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComparativeSearchHit {
    pub path: String,
    pub jurisdiction: String,
    pub title: String,
    #[serde(default)]
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComparativeSearchResponse {
    pub query: String,
    pub jurisdiction: String,
    pub summary: String,
    pub total_shown: i64,
    #[serde(default)]
    pub cached: bool,
    #[serde(default)]
    pub offline_error: Option<String>,
    #[serde(default)]
    pub items: Vec<ComparativeSearchHit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComparativeProvisionResponse {
    pub path: String,
    pub jurisdiction: String,
    pub jurisdiction_label_ja: String,
    pub title: String,
    #[serde(default)]
    pub date: Option<String>,
    pub raw_text: String,
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub cached: bool,
    #[serde(default)]
    pub offline_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComparativePresetsResponse {
    #[serde(default)]
    pub presets: Vec<ComparativePreset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComparativeJurisdictionsResponse {
    #[serde(default)]
    pub jurisdictions: Vec<ComparativeJurisdiction>,
    #[serde(default)]
    pub cached: bool,
}

// ---------------------------------------------------------------------------
// Wave 5: Search & Operation Activity History (検索履歴・操作履歴)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityLogItem {
    pub id: i64,
    pub kind: String,
    pub action: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub query_text: Option<String>,
    #[serde(default)]
    pub target_kind: Option<String>,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default = "default_json_object")]
    pub metadata: Value,
    pub created_at: String,
}

impl Default for ActivityLogItem {
    fn default() -> Self {
        Self {
            id: 0,
            kind: String::new(),
            action: String::new(),
            title: String::new(),
            query_text: None,
            target_kind: None,
            law_path: None,
            file: None,
            case_id: None,
            metadata: default_json_object(),
            created_at: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityLogCreateRequest {
    pub kind: String,
    pub action: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub query_text: Option<String>,
    #[serde(default)]
    pub target_kind: Option<String>,
    #[serde(default)]
    pub law_path: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default = "default_json_object")]
    pub metadata: Value,
}

impl Default for ActivityLogCreateRequest {
    fn default() -> Self {
        Self {
            kind: String::new(),
            action: String::new(),
            title: String::new(),
            query_text: None,
            target_kind: None,
            law_path: None,
            file: None,
            case_id: None,
            metadata: default_json_object(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ActivityLogListResponse {
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub items: Vec<ActivityLogItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ActivityClearResponse {
    #[serde(default)]
    pub deleted_count: i64,
}

// ---------------------------------------------------------------------------
// Wave 5: User Reading & UX Preferences (表示・読みやすさ設定)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPreferences {
    #[serde(default = "default_layout_preset")]
    pub layout_preset: String,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default = "default_font_size")]
    pub font_size: u8,
    #[serde(default = "default_line_height")]
    pub line_height: String,
    #[serde(default = "default_max_width")]
    pub max_width: String,
    #[serde(default = "default_okurigana_mode")]
    pub okurigana_mode: String,
    #[serde(default = "default_true")]
    pub legal_terms_guide: bool,
    #[serde(default)]
    pub ruby_guide: bool,
    #[serde(default = "default_thinking_mode")]
    pub default_thinking_mode: String,
    #[serde(default)]
    pub zen_mode: bool,
    #[serde(default = "default_project_id")]
    pub active_project_id: String,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            layout_preset: default_layout_preset(),
            font_family: default_font_family(),
            font_size: default_font_size(),
            line_height: default_line_height(),
            max_width: default_max_width(),
            okurigana_mode: default_okurigana_mode(),
            legal_terms_guide: default_true(),
            ruby_guide: false,
            default_thinking_mode: default_thinking_mode(),
            zen_mode: false,
            active_project_id: default_project_id(),
        }
    }
}
