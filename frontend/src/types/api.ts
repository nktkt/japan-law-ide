// Exact TypeScript interfaces matching the FastAPI backend REST API contract

export interface HealthResponse {
  status: string;
  repo_ready: boolean;
  index_ready: boolean;
  total_laws: number;
  mishiko_laws_count: number;
  mishiko_articles_count: number;
  repo_head: string | null;
  mishiko_head: string | null;
  caselaw_ready?: boolean;
  caselaw_index_ready?: boolean;
  total_cases?: number;
  caselaw_head?: string | null;
  crossref_index_ready?: boolean;
  total_cross_refs?: number;
  diagnostics_index_ready?: boolean;
  total_diagnostics?: number;
  workspace_ready?: boolean;
  assistant_ready?: boolean;
  comparative_ready?: boolean;
  glossary_terms_count?: number;
}

export interface LawKindCount {
  kind: string;
  label: string;
  count: number;
}

export interface LawSummary {
  law_path: string;
  kind: string;
  kind_label: string;
  year: string | number | null;
  number: string | null;
  law_num: string;
  title: string;
  law_id: string | null;
  has_mishiko: boolean;
  mishiko_article_count: number;
  revision_count: number;
  latest_in_force: string | null;
}

export interface LawsListResponse {
  total: number;
  kinds: LawKindCount[];
  items: LawSummary[];
}

export interface TocArticleEntry {
  file: string;
  section_type: string; // 'main' | 'suppl' | 'appdx' | etc.
  article_num: string;
  article_key: string;
  caption: string | null;
  chapter: string | null;
  has_mishiko: boolean;
}

export interface TocChapter {
  title: string;
  articles: string[];
}

export interface LawTocResponse {
  law: LawSummary;
  articles: TocArticleEntry[];
  chapters: TocChapter[];
  definitions_count: number;
  mishiko_files: string[];
  mishiko_next_date: string | null;
}

export interface ParenRange {
  start: number;
  end: number;
  depth: number;
}

export interface RefSpan {
  type: 'reference';
  start: number;
  end: number;
  text: string;
  target_law: string | null;
  target_law_title: string | null;
  target_file: string | null;
  target_para: number | null;
  target_item: string | null;
  resolved: boolean;
  ref_kind: 'relative' | 'same_law' | 'cross_law' | string;
}

export interface DefSpan {
  type: 'definition';
  start: number;
  end: number;
  text: string;
  term: string;
  def_kind: string;
  def_law: string | null;
  def_file: string | null;
  def_article_num: string | null;
  def_para: number | null;
  def_text: string;
}

export type TextSpan = RefSpan | DefSpan;

export interface ParsedParagraph {
  line_no: number;
  para_num: number | null;
  text: string;
  kind: 'heading' | 'paragraph' | 'item' | 'subitem' | 'blank' | string;
  indent_level: number;
  spans: TextSpan[];
  parens: ParenRange[];
}

export interface DefinitionInfo {
  term: string;
  def_kind: string;
  def_law?: string | null;
  def_file?: string | null;
  def_article_num?: string | null;
  def_para?: number | null;
  def_text: string;
  scope?: string | null;
}

export interface ReferenceSummary {
  text: string;
  target_law: string | null;
  target_law_title: string | null;
  target_file: string | null;
  target_para: number | null;
  target_item?: string | null;
  resolved: boolean;
  ref_kind: string;
  line_no?: number | null;
}

export interface MishikoSummaryInfo {
  in_force_date: string | null;
  date_note: string | null;
  amending_law: string | null;
}

export interface ArticleResponse {
  law: LawSummary;
  file: string;
  article_num: string;
  caption: string | null;
  branch: string;
  as_of_date: string | null;
  commit_sha: string | null;
  in_force_date: string | null;
  raw_markdown: string;
  has_mishiko: boolean;
  mishiko_summary: MishikoSummaryInfo | null;
  paragraphs: ParsedParagraph[];
  definitions_in_article: DefinitionInfo[];
  outgoing_refs: ReferenceSummary[];
}

export interface HoverParagraph {
  line_no: number;
  para_num: number | null;
  text: string;
  highlighted: boolean;
}

export interface HoverResponse {
  law_path: string;
  law_title: string;
  law_num: string;
  file: string;
  article_num: string;
  caption: string | null;
  target_para: number | null;
  paragraphs: HoverParagraph[];
  has_mishiko: boolean;
  as_of_date?: string | null;
  resolved_in_force_date?: string | null;
  predates_history?: boolean;
  amended_since?: boolean;
  amendment_count_since?: number;
  latest_in_force_date?: string | null;
}

export interface BlameLine {
  line_no: number;
  commit_sha: string;
  author: string;
  in_force: string | null;
  promulgated: string | null;
  is_initial_egov: boolean;
  amending_laws: string[];
  summary: string;
}

export interface ArticleBlameResponse {
  law_path: string;
  file: string;
  lines: BlameLine[];
}

export interface RevisionEntry {
  commit_sha: string;
  in_force: string | null;
  promulgated: string | null;
  author: string;
  amending_laws: string[];
  kind: string | null;
  stage: string | null;
  subject: string;
  lines_added: number;
  lines_deleted: number;
}

export interface ArticleHistoryResponse {
  law_path: string;
  file: string;
  revisions: RevisionEntry[];
}

export interface DiffSegment {
  op: 'equal' | 'insert' | 'delete' | string;
  text: string;
}

export interface DiffRow {
  type: 'equal' | 'insert' | 'delete' | 'replace' | string;
  old_line_no: number | null;
  new_line_no: number | null;
  old_segments: DiffSegment[];
  new_segments: DiffSegment[];
}

export interface ArticleDiffResponse {
  law_path: string;
  file: string;
  from_label: string;
  to_label: string;
  from_sha: string | null;
  to_sha: string | null;
  from_text: string;
  to_text: string;
  rows: DiffRow[];
  stats: {
    added: number;
    deleted: number;
  };
}

export interface ArticleMishikoResponse {
  law_path: string;
  file: string;
  has_changes: boolean;
  status: string | null; // 'M' | 'A' | 'D' | 'none' | etc.
  in_force_date: string | null;
  promulgated_date: string | null;
  date_note: string | null;
  amending_law: string | null;
  commit_sha: string | null;
  diff: ArticleDiffResponse | null;
}

export interface IncomingReference {
  source_law: string;
  source_law_title: string;
  source_file: string;
  source_article_num: string;
  source_caption: string | null;
  line_no: number;
  snippet: string;
  source_kind_label?: string | null;
  is_junyo?: boolean;
}

export interface ArticleReferencesResponse {
  law_path: string;
  file: string;
  incoming: IncomingReference[];
  outgoing: ReferenceSummary[];
  definitions: DefinitionInfo[];
  cross_law_incoming?: IncomingReference[];
  cross_law_incoming_total?: number;
  cross_law_law_level_total?: number;
  crossref_index_ready?: boolean;
}

// Feature 2: 準用・読替え (Mutatis Mutandis & Substitution) Macro Expansion

export interface JunyoSubstitution {
  old_text: string;
  new_text: string;
  scope_note?: string | null;
  applied_count: number;
}

export interface JunyoSegment {
  op: 'equal' | 'delete' | 'insert';
  text: string;
  rule_index?: number | null;
}

export interface JunyoExpandedParagraph {
  para_num?: number | null;
  original_text: string;
  expanded_text: string;
  segments: JunyoSegment[];
}

export interface JunyoExpansion {
  id: string;
  source_line_no: number;
  source_para_num?: number | null;
  source_clause: string;
  target_law: string;
  target_law_title: string;
  target_file: string;
  target_article_num: string;
  target_caption?: string | null;
  target_paras: number[];
  substitutions: JunyoSubstitution[];
  original_text: string;
  expanded_text: string;
  expanded_paragraphs: JunyoExpandedParagraph[];
  nested_junyo_note?: string | null;
}

export interface ArticleJunyoResponse {
  law_path: string;
  file: string;
  article_num: string;
  as_of_date?: string | null;
  count: number;
  expansions: JunyoExpansion[];
}

// Feature 3: Cross-Law Call Graph

export type GraphNodeType =
  | 'center'
  | 'outgoing_same'
  | 'outgoing_cross'
  | 'incoming_same'
  | 'incoming_cross'
  | 'case';

export interface GraphNode {
  id: string;
  node_type: GraphNodeType;
  law_path?: string | null;
  file?: string | null;
  case_id?: string | null;
  title: string;
  subtitle?: string | null;
  badge?: string | null;
  court_group?: string | null;
  ref_count: number;
  decision_date?: string | null;
  has_mishiko: boolean;
}

export type GraphEdgeType = 'cites' | 'cited_by' | 'junyo' | 'case_cites';

export interface GraphEdge {
  id: string;
  source: string;
  target: string;
  edge_type: GraphEdgeType;
  label?: string | null;
}

export interface GraphStats {
  outgoing_count: number;
  incoming_same_count: number;
  incoming_cross_count: number;
  case_count: number;
}

export interface ArticleGraphResponse {
  law_path: string;
  file: string;
  center: GraphNode;
  nodes: GraphNode[];
  edges: GraphEdge[];
  stats: GraphStats;
  crossref_index_ready: boolean;
}

export interface SearchArticleHit {
  law_path: string;
  law_title: string;
  kind_label: string;
  file: string;
  article_num: string;
  caption: string | null;
  snippet: string;
  has_mishiko: boolean;
}

export interface CaseCourtCount {
  court: string;
  court_group: string;
  label: string;
  count: number;
}

export interface CaseCourtGroupCount {
  group: string;
  label: string;
  count: number;
}

export interface CaseYearCount {
  year: number;
  count: number;
}

export interface CaseTypeCount {
  case_type: string;
  count: number;
}

export interface CaseSummary {
  case_id: string;
  path: string;
  court: string;
  court_group: string;
  court_group_label: string;
  year: number | null;
  month: number | null;
  decision_date: string | null;
  case_no: string;
  case_name: string;
  case_type: string;
  decision_type: string;
  summary: string;
  cited_laws: string[];
  cited_law_titles: string[];
  cited_count: number;
  commit_sha: string | null;
}

export interface CasesListResponse {
  total: number;
  courts: CaseCourtCount[];
  court_groups: CaseCourtGroupCount[];
  years: CaseYearCount[];
  case_types: CaseTypeCount[];
  items: CaseSummary[];
}

export interface CaseSection {
  title: string;
  line_no: number;
  level: number;
}

export interface CaseLine {
  line_no: number;
  text: string;
  kind: 'heading' | 'section' | 'meta' | 'paragraph' | 'blank' | string;
  spans: RefSpan[];
}

export interface CaseCitedStatute {
  text: string;
  target_law: string | null;
  target_law_title: string | null;
  target_file: string | null;
  target_article_num: string | null;
  target_para: number | null;
  resolved: boolean;
  occurrences: number;
  first_line_no: number;
  amended_since?: boolean;
  amendment_count_since?: number;
  latest_in_force_date?: string | null;
  predates_history?: boolean;
}

export interface CaseDetailResponse {
  case: CaseSummary;
  raw_text: string;
  source_url: string | null;
  commit_message: string | null;
  sections: CaseSection[];
  lines: CaseLine[];
  cited_statutes: CaseCitedStatute[];
  related_cases: CaseSummary[];
}

export interface ArticleCasesResponse {
  law_path: string;
  file: string;
  article_num: string;
  total_exact: number;
  total_law: number;
  exact_article_cases: CaseSummary[];
  law_level_cases: CaseSummary[];
}

export interface TopCitedLaw {
  law_path: string;
  law_title: string;
  count: number;
}

export interface CaselawStatsResponse {
  caselaw_ready: boolean;
  index_ready: boolean;
  total_cases: number;
  courts: CaseCourtCount[];
  court_groups: CaseCourtGroupCount[];
  years: CaseYearCount[];
  case_types: CaseTypeCount[];
  top_cited_laws: TopCitedLaw[];
}

export interface CaseSearchHit {
  case_id: string;
  path: string;
  court: string;
  court_group: string;
  court_group_label: string;
  decision_date: string | null;
  case_no: string;
  case_name: string;
  case_type: string;
  snippet: string;
  cited_count: number;
}

export interface SearchResponse {
  query: string;
  laws: LawSummary[];
  articles: SearchArticleHit[];
  cases?: CaseSearchHit[];
}

export interface MishikoChangedFile {
  file: string;
  status: string;
  article_num: string;
  caption: string | null;
}

export interface MishikoUpcomingItem {
  law_path: string;
  law_title: string;
  law_num: string;
  kind_label: string;
  in_force_date: string | null;
  date_note: string | null;
  amending_law: string | null;
  changed_files: MishikoChangedFile[];
}

export interface MishikoUpcomingResponse {
  total_laws: number;
  total_articles: number;
  items: MishikoUpcomingItem[];
}

// ---------------------------------------------------------------------------
// Wave 3 Feature 5: Workspace Notes & Highlight Markers (案件別リサーチノート)
// ---------------------------------------------------------------------------

export type NoteColor = 'amber' | 'sky' | 'emerald' | 'rose' | 'violet';

export interface ProjectSummary {
  id: string;
  name: string;
  description: string;
  color: string;
  created_at: string;
  updated_at: string;
  note_count: number;
  archived?: boolean;
  pinned?: boolean;
  archived_at?: string | null;
  chat_count?: number;
}

export interface ProjectCreateRequest {
  name: string;
  description?: string;
  color?: string;
}

export interface ProjectUpdateRequest {
  name?: string | null;
  description?: string | null;
  color?: string | null;
  archived?: boolean | null;
  pinned?: boolean | null;
}

export interface ProjectDuplicateRequest {
  name?: string | null;
}

export interface WorkspaceProjectsResponse {
  projects: ProjectSummary[];
}

export interface AnnotationItem {
  id: string;
  project_id: string;
  target_kind: 'article' | 'case';
  law_path: string | null;
  file: string | null;
  case_id: string | null;
  target_title: string;
  line_no: number;
  para_num: number | null;
  quote_text: string;
  memo: string;
  color: NoteColor;
  tags: string[];
  created_at: string;
  updated_at: string;
}

export interface AnnotationCreateRequest {
  project_id: string;
  target_kind: 'article' | 'case';
  law_path?: string | null;
  file?: string | null;
  case_id?: string | null;
  target_title: string;
  line_no: number;
  para_num?: number | null;
  quote_text?: string;
  memo?: string;
  color?: NoteColor;
  tags?: string[];
}

export interface AnnotationUpdateRequest {
  project_id?: string | null;
  target_title?: string | null;
  line_no?: number | null;
  para_num?: number | null;
  memo?: string | null;
  color?: NoteColor | null;
  tags?: string[] | null;
  quote_text?: string | null;
}

export interface WorkspaceAnnotationsResponse {
  total: number;
  items: AnnotationItem[];
}

export interface WorkspaceExportResponse {
  project_id: string;
  project_name: string;
  format: 'markdown' | 'json' | string;
  filename: string;
  content: string;
}

export interface WorkspaceDeleteResponse {
  deleted: boolean;
  id: string;
}

// ---------------------------------------------------------------------------
// Wave 3 Feature 6: Mishiko Calendar & Compliance Impact Check
// ---------------------------------------------------------------------------

export interface MishikoCalendarLaw {
  law_path: string;
  law_title: string;
  law_num: string;
  kind_label: string;
  amending_law: string | null;
  date_note: string | null;
  article_count: number;
  sample_file: string | null;
}

export interface MishikoCalendarDay {
  date: string;
  law_count: number;
  article_count: number;
  laws: MishikoCalendarLaw[];
}

export interface MishikoCalendarMonth {
  ym: string;
  year: number;
  month: number;
  law_count: number;
  article_count: number;
  days: MishikoCalendarDay[];
}

export interface MishikoCalendarResponse {
  total_laws: number;
  total_articles: number;
  undated_count: number;
  months: MishikoCalendarMonth[];
}

export interface ComplianceCheckRequest {
  text: string;
  title?: string;
  max_laws?: number;
}

export interface ComplianceMatchLocation {
  line_no: number;
  snippet: string;
  matched_text: string;
  match_type: 'citation' | 'keyword';
}

export type ComplianceSeverity = 'high' | 'medium' | 'info' | 'ok';

export interface ComplianceFinding {
  id: string;
  severity: ComplianceSeverity;
  severity_label: string;
  reason: string;
  law_path: string;
  law_title: string;
  law_num: string;
  kind_label: string;
  file: string | null;
  article_num: string | null;
  caption: string | null;
  has_mishiko_article: boolean;
  has_mishiko_law: boolean;
  mishiko_in_force_date: string | null;
  mishiko_amending_law: string | null;
  mishiko_date_note: string | null;
  mishiko_changed_files: string[];
  latest_in_force: string | null;
  recent_amended: boolean;
  doc_matches: ComplianceMatchLocation[];
}

export interface ComplianceSummary {
  high_risk: number;
  medium_risk: number;
  recent_amended: number;
  ok_count: number;
  total_findings: number;
}

export interface ComplianceCheckResponse {
  doc_title: string;
  char_count: number;
  line_count: number;
  summary: ComplianceSummary;
  findings: ComplianceFinding[];
}

export interface CompliancePreset {
  id: string;
  title: string;
  category: string;
  description: string;
  text: string;
}

export interface CompliancePresetsResponse {
  presets: CompliancePreset[];
}

// ---------------------------------------------------------------------------
// Wave 3 Feature 7: Legal Linter / Diagnostics (問題パネル)
// ---------------------------------------------------------------------------

export interface ArticleComplexityMetrics {
  char_count: number;
  paragraph_count: number;
  max_paren_depth: number;
  total_parens: number;
  ref_count: number;
  unresolved_ref_count: number;
  complexity_score: number;
  complexity_grade: 'A' | 'B' | 'C' | 'D';
}

export type DiagnosticSeverity = 'error' | 'warning' | 'info';

export interface DiagnosticItem {
  id: string;
  source: 'vulnerability' | 'linter';
  severity: DiagnosticSeverity;
  category: string;
  category_label: string;
  message: string;
  line_no: number | null;
  snippet: string | null;
  reviewed: boolean;
  review_verdict: string | null;
  review_note: string | null;
}

export interface ArticleDiagnosticsResponse {
  law_path: string;
  file: string;
  article_num: string;
  index_ready: boolean;
  metrics: ArticleComplexityMetrics;
  error_count: number;
  warning_count: number;
  info_count: number;
  vulnerability_count: number;
  items: DiagnosticItem[];
}

export interface DiagnosticCategoryCount {
  category: string;
  label: string;
  count: number;
  reviewed_count: number;
}

export interface GlobalDiagnosticItem {
  id: string;
  law_path: string;
  law_title: string;
  kind_label: string;
  file: string | null;
  article_num: string | null;
  severity: DiagnosticSeverity;
  category: string;
  category_label: string;
  message: string;
  line_no: number | null;
  snippet: string | null;
  reviewed: boolean;
  review_verdict: string | null;
  review_note: string | null;
}

export interface GlobalDiagnosticsResponse {
  index_ready: boolean;
  total_flags: number;
  total_reviewed: number;
  drafting_error_count: number;
  filtered_total: number;
  categories: DiagnosticCategoryCount[];
  items: GlobalDiagnosticItem[];
}

// ---------------------------------------------------------------------------
// Wave 3 Feature 8: Analytics Dashboard & Article Trend Sparkline
// ---------------------------------------------------------------------------

export interface YearlyCaseCount {
  year: number;
  total: number;
  supreme: number;
}

export interface RankedLawMetric {
  law_path: string;
  law_title: string;
  kind_label: string;
  count: number;
  extra: string | null;
}

export interface RankedArticleMetric {
  law_path: string;
  law_title: string;
  file: string;
  article_num: string;
  caption: string | null;
  count: number;
}

export interface MonthlyMishikoMetric {
  ym: string;
  year: number;
  month: number;
  law_count: number;
  article_count: number;
}

export interface AnalyticsOverviewResponse {
  total_laws: number;
  total_articles: number;
  total_cases: number;
  total_cross_refs: number;
  total_diagnostics: number;
  mishiko_laws_count: number;
  mishiko_articles_count: number;
  cases_by_year: YearlyCaseCount[];
  cases_by_court_group: Array<Record<string, unknown>>;
  cases_by_type: Array<Record<string, unknown>>;
  top_cited_laws: RankedLawMetric[];
  top_cited_articles: RankedArticleMetric[];
  top_crossref_laws: RankedLawMetric[];
  top_amended_laws: RankedLawMetric[];
  mishiko_by_month: MonthlyMishikoMetric[];
}

export interface ArticleTrendResponse {
  law_path: string;
  file: string;
  article_num: string;
  total_cases: number;
  peak_year: number | null;
  peak_count: number;
  by_year: YearlyCaseCount[];
}

// ---------------------------------------------------------------------------
// Wave 4 Feature 9: AI Legal RAG Assistant
// ---------------------------------------------------------------------------

export type AssistantProvider = 'local' | 'ollama' | 'openai_compat' | 'gemini' | 'anthropic';

export type ThinkingMode = 'fast' | 'balanced' | 'deep';

export interface ThinkingStep {
  phase: string;
  label: string;
  detail?: string | null;
  status: 'running' | 'done' | string;
  duration_ms?: number | null;
}

export type AssistantAction =
  | 'explain'
  | 'amendment_impact'
  | 'case_summary'
  | 'translate_en'
  | 'custom';

export interface AssistantCitation {
  kind: 'article' | 'case';
  label: string;
  law_path?: string | null;
  file?: string | null;
  case_id?: string | null;
  badge?: string | null;
}

export interface AssistantHistoryMessage {
  role: 'user' | 'assistant';
  content: string;
}

export interface AssistantChatRequest {
  target_kind: 'article' | 'case';
  law_path?: string | null;
  file?: string | null;
  case_id?: string | null;
  as_of_date?: string | null;
  action: AssistantAction;
  question?: string;
  history?: AssistantHistoryMessage[];
  session_id?: string | null;
  project_id?: string | null;
  thinking_mode?: ThinkingMode;
}

export interface AssistantChatResponse {
  answer_markdown: string;
  provider_used: string;
  model_used: string;
  action: string;
  context_title: string;
  context_badges: string[];
  citations: AssistantCitation[];
  fallback_notice?: string | null;
  latency_ms: number;
  session_id?: string | null;
  message_id?: string | null;
  thinking_text?: string | null;
  thinking_steps?: ThinkingStep[];
}

export interface AssistantContextPromptRequest {
  target_kind: 'article' | 'case';
  law_path?: string | null;
  file?: string | null;
  case_id?: string | null;
  as_of_date?: string | null;
}

export interface AssistantContextPromptResponse {
  title: string;
  prompt_text: string;
  char_count: number;
  citations: AssistantCitation[];
}

export interface AssistantConfigRequest {
  provider: AssistantProvider;
  model?: string;
  base_url?: string;
  api_key?: string | null;
  temperature?: number;
  thinking_mode?: ThinkingMode;
}

export interface AssistantSupportedProviderInfo {
  id?: string;
  provider?: string;
  label?: string;
  description?: string;
  requires_key?: boolean;
  default_model?: string;
  default_base_url?: string;
  [key: string]: unknown;
}

export interface AssistantStatusResponse {
  active_provider: AssistantProvider;
  active_model: string;
  base_url: string;
  has_api_key: boolean;
  configured_providers?: string[];
  api_key_hints?: Record<string, string>;
  ollama_available: boolean;
  ollama_models: string[];
  env_providers_detected: string[];
  supported_providers: AssistantSupportedProviderInfo[];
  thinking_mode?: ThinkingMode;
  persisted?: boolean;
  temperature?: number;
}

export interface AssistantTestResponse {
  ok: boolean;
  provider: AssistantProvider;
  message: string;
  available_models: string[];
  latency_ms: number;
}

export interface ChatSessionSummary {
  id: string;
  project_id?: string | null;
  title: string;
  target_kind: string;
  law_path?: string | null;
  file?: string | null;
  case_id?: string | null;
  archived: boolean;
  pinned: boolean;
  message_count: number;
  last_message_preview?: string | null;
  created_at: string;
  updated_at: string;
}

export interface ChatMessageRecord {
  id: string;
  session_id: string;
  role: 'user' | 'assistant' | string;
  action?: string | null;
  content: string;
  thinking_text?: string | null;
  thinking_steps: ThinkingStep[];
  citations: AssistantCitation[];
  provider_used?: string | null;
  model_used?: string | null;
  fallback_notice?: string | null;
  latency_ms: number;
  created_at: string;
}

export interface ChatSessionDetailResponse {
  session: ChatSessionSummary;
  messages: ChatMessageRecord[];
}

export interface ChatSessionCreateRequest {
  project_id?: string | null;
  title?: string;
  target_kind?: string;
  law_path?: string | null;
  file?: string | null;
  case_id?: string | null;
}

export interface ChatSessionUpdateRequest {
  title?: string | null;
  project_id?: string | null;
  archived?: boolean | null;
  pinned?: boolean | null;
}

// ---------------------------------------------------------------------------
// Wave 4 Feature 10: Bilingual JP/EN & Comparative Global Law Split
// ---------------------------------------------------------------------------

export interface BilingualGlossaryTerm {
  ja: string;
  en: string;
  reading: string;
  category: string;
  note: string;
  occurrences: number;
}

export interface BilingualParagraphPair {
  para_num?: number | null;
  line_no: number;
  ja_text: string;
  en_text?: string | null;
}

export interface BilingualArticleResponse {
  law_path: string;
  law_title: string;
  law_title_en?: string | null;
  file: string;
  article_num: string;
  article_num_en?: string | null;
  caption?: string | null;
  caption_en?: string | null;
  has_official_translation: boolean;
  translation_source?: string | null;
  jlt_search_url: string;
  pairs: BilingualParagraphPair[];
  glossary_terms: BilingualGlossaryTerm[];
}

export interface ComparativeJurisdiction {
  id: string;
  label_ja: string;
  label_en: string;
  flag: string;
  region: string;
  corpus_count: number;
}

export interface ComparativePreset {
  id: string;
  title: string;
  topic: string;
  description: string;
  jp_law_path: string;
  jp_file: string;
  jp_label: string;
  foreign_jurisdiction: string;
  foreign_flag: string;
  foreign_label: string;
  foreign_provision_path: string;
  comparison_notes: string[];
}

export interface ComparativeSearchHit {
  path: string;
  jurisdiction: string;
  title: string;
  snippet: string;
}

export interface ComparativeSearchResponse {
  query: string;
  jurisdiction: string;
  summary: string;
  total_shown: number;
  cached: boolean;
  offline_error?: string | null;
  items: ComparativeSearchHit[];
}

export interface ComparativeProvisionResponse {
  path: string;
  jurisdiction: string;
  jurisdiction_label_ja: string;
  title: string;
  date?: string | null;
  raw_text: string;
  lines: string[];
  source_url?: string | null;
  cached: boolean;
  offline_error?: string | null;
}

export interface ComparativePresetsResponse {
  presets: ComparativePreset[];
}

export interface ComparativeJurisdictionsResponse {
  jurisdictions: ComparativeJurisdiction[];
  cached: boolean;
}

// ---------------------------------------------------------------------------
// Wave 5: Auth, 2FA (TOTP), YubiKey (WebAuthn), Activity History, Preferences
// ---------------------------------------------------------------------------

export interface AuthUserInfo {
  id: string;
  username: string | null;
  display_name: string;
  role: string;
  has_password: boolean;
  totp_enabled: boolean;
  webauthn_count: number;
  setup_completed: boolean;
  created_at: string;
}

export interface AuthSetupStatusResponse {
  needs_setup: boolean;
  has_issued_key: boolean;
  auth_enabled: boolean;
  authenticated: boolean;
  user: AuthUserInfo | null;
}

export interface AuthIssueKeyResponse {
  setup_key: string;
  key_hint: string;
  message: string;
}

export interface AuthSetupLoginRequest {
  setup_key: string;
}

export interface AuthLoginRequest {
  username: string;
  password: string;
}

export interface AuthLoginResponse {
  authenticated: boolean;
  requires_2fa: boolean;
  pending_token: string | null;
  methods: string[];
  user: AuthUserInfo | null;
}

export interface AuthVerify2faRequest {
  pending_token: string;
  code: string;
}

export interface AuthProfileUpdateRequest {
  username?: string | null;
  display_name?: string | null;
  current_password?: string | null;
  new_password?: string | null;
}

export interface AuthStatusMessageResponse {
  ok: boolean;
  message: string;
}

export interface TotpSetupResponse {
  secret: string;
  otpauth_uri: string;
  qr_svg: string;
  backup_codes: string[];
}

export interface TotpConfirmRequest {
  code: string;
}

export interface TotpDisableRequest {
  password?: string | null;
  code?: string | null;
}

export interface WebAuthnCredentialInfo {
  id: string;
  label: string;
  transports: string[];
  created_at: string;
  last_used_at: string | null;
}

export interface AuthStepUpRequest {
  current_password?: string | null;
  totp_code?: string | null;
}

export interface WebAuthnStartRequest {
  label?: string | null;
  username?: string | null;
  pending_token?: string | null;
  current_password?: string | null;
  totp_code?: string | null;
}

export interface WebAuthnStartResponse {
  challenge_id: string;
  public_key: Record<string, unknown>;
}

export interface WebAuthnFinishRequest {
  challenge_id: string;
  label?: string | null;
  pending_token?: string | null;
  credential: Record<string, unknown>;
}

export interface WebAuthnRenameRequest {
  label: string;
}

export type ActivityKind = 'search' | 'article' | 'case' | 'ai' | 'tool';

export interface ActivityLogItem {
  id: number;
  kind: ActivityKind | string;
  action: string;
  title: string;
  query_text?: string | null;
  target_kind?: string | null;
  law_path?: string | null;
  file?: string | null;
  case_id?: string | null;
  metadata?: Record<string, unknown>;
  created_at: string;
}

export interface ActivityLogCreateRequest {
  kind: ActivityKind | string;
  action: string;
  title?: string;
  query_text?: string | null;
  target_kind?: string | null;
  law_path?: string | null;
  file?: string | null;
  case_id?: string | null;
  metadata?: Record<string, unknown>;
}

export interface ActivityLogListResponse {
  total: number;
  items: ActivityLogItem[];
}

export type LayoutPreset = 'standard' | 'zen' | 'research' | 'compact';
export type FontFamilyPref = 'sans' | 'serif';
export type LineHeightPref = 'compact' | 'normal' | 'relaxed';
export type MaxWidthPref = 'narrow' | 'comfortable' | 'wide' | 'full';
export type OkuriganaMode = 'original' | 'modern' | 'ruby' | 'both';

export interface UserPreferences {
  layout_preset: LayoutPreset | string;
  font_family: FontFamilyPref | string;
  font_size: number;
  line_height: LineHeightPref | string;
  max_width: MaxWidthPref | string;
  okurigana_mode: OkuriganaMode | string;
  legal_terms_guide: boolean;
  ruby_guide: boolean;
  default_thinking_mode: ThinkingMode | string;
  zen_mode: boolean;
  active_project_id: string;
}

// UI-specific IDE Types

export type ThemeMode = 'dark' | 'light';
export type ActivityTab =
  | 'explorer'
  | 'caselaw'
  | 'search'
  | 'mishiko'
  | 'notes'
  | 'history'
  | 'bookmarks';
export type WorkbenchMode = 'editor' | 'compliance' | 'analytics';
export type EditorViewMode = 'code' | 'diff' | 'mishiko' | 'graph' | 'bilingual';
export type BilingualSubMode = 'jpen' | 'comparative';
export type EditorTabKind = 'article' | 'case';
export type InspectorTab = 'symbols' | 'cases' | 'history' | 'mishiko' | 'blame';
export type CaseInspectorTab = 'statutes' | 'outline' | 'related';
export type ParenDisplayMode = 'normal' | 'rainbow' | 'dim' | 'collapse';

export interface DiffSelection {
  fromSha?: string;
  toSha?: string;
  fromDate?: string;
  toDate?: string;
}

export interface EditorTab {
  id: string; // article: `${lawPath}::${file}`, case: `case::${caseId}`
  kind?: EditorTabKind; // undefined treated as 'article'
  lawPath: string;
  lawTitle: string;
  file: string;
  articleNum: string;
  caption: string | null;
  hasMishiko: boolean;
  mode: EditorViewMode;
  asOfDate: string | null; // YYYY-MM-DD for Time-Travel
  highlightPara: number | null;
  highlightLine: number | null;
  highlightNonce?: number;
  diffSelection?: DiffSelection;
  // Case law fields (when kind === 'case')
  caseId?: string;
  casePath?: string;
  court?: string;
  courtGroup?: string;
  courtGroupLabel?: string;
  caseNo?: string;
  caseTitle?: string;
  decisionDate?: string | null;
  caseType?: string;
}

export interface BookmarkItem {
  kind?: EditorTabKind; // undefined treated as 'article'
  lawPath: string;
  lawTitle: string;
  file: string;
  articleNum: string;
  caption: string | null;
  caseId?: string;
  casePath?: string;
  court?: string;
  courtGroup?: string;
  caseNo?: string;
  caseTitle?: string;
  decisionDate?: string | null;
  addedAt: number;
}

export interface ArticleNavLocation {
  kind?: 'article';
  lawPath: string;
  lawTitle?: string;
  file: string;
  articleNum?: string;
  caption?: string | null;
  hasMishiko?: boolean;
  mode?: EditorViewMode;
  asOfDate?: string | null;
  highlightPara?: number | null;
  highlightLine?: number | null;
  diffSelection?: DiffSelection;
}

export interface CaseNavLocation {
  kind: 'case';
  caseId: string;
  casePath?: string;
  court?: string;
  courtGroup?: string;
  courtGroupLabel?: string;
  caseNo?: string;
  caseTitle?: string;
  decisionDate?: string | null;
  caseType?: string;
  highlightLine?: number | null;
}

export type NavLocation = ArticleNavLocation | CaseNavLocation;
