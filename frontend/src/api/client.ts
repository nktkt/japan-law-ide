import type {
  ActivityLogCreateRequest,
  ActivityLogListResponse,
  AnalyticsOverviewResponse,
  AnnotationCreateRequest,
  AnnotationItem,
  AnnotationUpdateRequest,
  ArticleBlameResponse,
  ArticleCasesResponse,
  ArticleDiagnosticsResponse,
  ArticleDiffResponse,
  ArticleGraphResponse,
  ArticleHistoryResponse,
  ArticleJunyoResponse,
  ArticleMishikoResponse,
  ArticleReferencesResponse,
  ArticleResponse,
  ArticleTrendResponse,
  AssistantChatRequest,
  AssistantChatResponse,
  AssistantConfigRequest,
  AssistantContextPromptRequest,
  AssistantContextPromptResponse,
  AssistantStatusResponse,
  AssistantTestResponse,
  AuthIssueKeyResponse,
  AuthLoginRequest,
  AuthLoginResponse,
  AuthProfileUpdateRequest,
  AuthSetupLoginRequest,
  AuthSetupStatusResponse,
  AuthStatusMessageResponse,
  AuthUserInfo,
  AuthVerify2faRequest,
  BilingualArticleResponse,
  CaseDetailResponse,
  CaselawStatsResponse,
  CasesListResponse,
  ChatSessionCreateRequest,
  ChatSessionDetailResponse,
  ChatSessionSummary,
  ChatSessionUpdateRequest,
  ComparativeJurisdictionsResponse,
  ComparativePresetsResponse,
  ComparativeProvisionResponse,
  ComparativeSearchResponse,
  ComplianceCheckRequest,
  ComplianceCheckResponse,
  CompliancePresetsResponse,
  GlobalDiagnosticsResponse,
  HealthResponse,
  HoverResponse,
  LawsListResponse,
  LawTocResponse,
  MishikoCalendarResponse,
  MishikoUpcomingResponse,
  ProjectCreateRequest,
  ProjectDuplicateRequest,
  ProjectSummary,
  ProjectUpdateRequest,
  SearchResponse,
  ThinkingStep,
  TotpConfirmRequest,
  TotpDisableRequest,
  TotpSetupResponse,
  UserPreferences,
  WebAuthnCredentialInfo,
  WebAuthnFinishRequest,
  WebAuthnRenameRequest,
  WebAuthnStartRequest,
  WebAuthnStartResponse,
  WorkspaceAnnotationsResponse,
  WorkspaceDeleteResponse,
  WorkspaceExportResponse,
  WorkspaceProjectsResponse,
} from '../types/api';

class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
    this.name = 'ApiError';
  }
}

let unauthorizedHandler: (() => void) | null = null;

export function setUnauthorizedHandler(cb: (() => void) | null): void {
  unauthorizedHandler = cb;
}

function maybeNotifyUnauthorized(url: string, status: number): void {
  if (status === 401 && unauthorizedHandler && !url.startsWith('/api/auth/')) {
    unauthorizedHandler();
  }
}

async function fetchJson<T>(url: string, signal?: AbortSignal): Promise<T> {
  const res = await fetch(url, { signal, credentials: 'same-origin' });
  if (!res.ok) {
    maybeNotifyUnauthorized(url, res.status);
    let msg = `HTTP ${res.status}`;
    try {
      const body = await res.json();
      msg = body.detail || body.message || msg;
    } catch {
      // ignore parse failure
    }
    throw new ApiError(res.status, msg);
  }
  return res.json() as Promise<T>;
}

async function mutateJson<T>(
  url: string,
  method: 'POST' | 'PATCH' | 'PUT' | 'DELETE',
  body?: unknown,
  signal?: AbortSignal
): Promise<T> {
  const res = await fetch(url, {
    method,
    credentials: 'same-origin',
    headers: body !== undefined ? { 'Content-Type': 'application/json' } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
    signal,
  });
  if (!res.ok) {
    maybeNotifyUnauthorized(url, res.status);
    let msg = `HTTP ${res.status}`;
    try {
      const parsed = await res.json();
      msg = parsed.detail || parsed.message || msg;
    } catch {
      // ignore parse failure
    }
    throw new ApiError(res.status, msg);
  }
  const text = await res.text();
  if (!text) return {} as T;
  return JSON.parse(text) as T;
}

export interface AssistantStreamHandlers {
  onStep?: (step: ThinkingStep) => void;
  onThinking?: (delta: string) => void;
  onDelta?: (delta: string) => void;
  onDone?: (response: AssistantChatResponse) => void;
  onError?: (message: string) => void;
}

// Simple bounded Map cache
class BoundedCache<V> {
  private map = new Map<string, V>();
  private maxSize: number;

  constructor(maxSize = 300) {
    this.maxSize = maxSize;
  }

  get(key: string): V | undefined {
    const val = this.map.get(key);
    if (val !== undefined) {
      this.map.delete(key);
      this.map.set(key, val);
    }
    return val;
  }

  set(key: string, val: V): void {
    if (this.map.has(key)) {
      this.map.delete(key);
    } else if (this.map.size >= this.maxSize) {
      const oldest = this.map.keys().next().value;
      if (oldest !== undefined) this.map.delete(oldest);
    }
    this.map.set(key, val);
  }

  clear(): void {
    this.map.clear();
  }
}

const hoverCache = new BoundedCache<HoverResponse>(400);
const tocCache = new BoundedCache<LawTocResponse>(120);
const articleCache = new BoundedCache<ArticleResponse>(160);
const historyCache = new BoundedCache<ArticleHistoryResponse>(120);
const blameCache = new BoundedCache<ArticleBlameResponse>(120);
const refsCache = new BoundedCache<ArticleReferencesResponse>(120);
const mishikoArticleCache = new BoundedCache<ArticleMishikoResponse>(120);
const caseDetailCache = new BoundedCache<CaseDetailResponse>(160);
const articleCasesCache = new BoundedCache<ArticleCasesResponse>(120);
const junyoCache = new BoundedCache<ArticleJunyoResponse>(160);
const graphCache = new BoundedCache<ArticleGraphResponse>(120);
const diagnosticsCache = new BoundedCache<ArticleDiagnosticsResponse>(120);
const articleTrendCache = new BoundedCache<ArticleTrendResponse>(160);
const bilingualCache = new BoundedCache<BilingualArticleResponse>(160);
const comparativeProvisionCache = new BoundedCache<ComparativeProvisionResponse>(120);
let comparativePresetsCache: ComparativePresetsResponse | null = null;
let comparativeJurisdictionsCache: ComparativeJurisdictionsResponse | null = null;

export const api = {
  getHealth(signal?: AbortSignal): Promise<HealthResponse> {
    return fetchJson<HealthResponse>('/api/health', signal);
  },

  getLaws(
    params: {
      q?: string;
      kind?: string;
      has_mishiko?: boolean;
      featured?: boolean;
      limit?: number;
      offset?: number;
    } = {},
    signal?: AbortSignal
  ): Promise<LawsListResponse> {
    const sp = new URLSearchParams();
    if (params.q) sp.set('q', params.q);
    if (params.kind) sp.set('kind', params.kind);
    if (params.has_mishiko) sp.set('has_mishiko', 'true');
    if (params.featured) sp.set('featured', 'true');
    if (params.limit !== undefined) sp.set('limit', String(params.limit));
    if (params.offset !== undefined) sp.set('offset', String(params.offset));
    return fetchJson<LawsListResponse>(`/api/laws?${sp.toString()}`, signal);
  },

  async getLawToc(law: string, signal?: AbortSignal): Promise<LawTocResponse> {
    const cached = tocCache.get(law);
    if (cached) return cached;
    const sp = new URLSearchParams({ law });
    const data = await fetchJson<LawTocResponse>(`/api/law/toc?${sp.toString()}`, signal);
    tocCache.set(law, data);
    return data;
  },

  async getArticle(
    params: {
      law: string;
      file: string;
      date?: string | null;
      branch?: string;
    },
    signal?: AbortSignal
  ): Promise<ArticleResponse> {
    const key = `${params.law}|${params.file}|${params.date || ''}|${params.branch || 'main'}`;
    const cached = articleCache.get(key);
    if (cached) return cached;

    const sp = new URLSearchParams({
      law: params.law,
      file: params.file,
    });
    if (params.date) sp.set('date', params.date);
    if (params.branch && params.branch !== 'main') sp.set('branch', params.branch);
    const data = await fetchJson<ArticleResponse>(`/api/article?${sp.toString()}`, signal);
    articleCache.set(key, data);
    return data;
  },

  async getHover(
    params: {
      law: string;
      file: string;
      para?: number | null;
      item?: string | null;
      date?: string | null;
      compareCurrent?: boolean;
    },
    signal?: AbortSignal
  ): Promise<HoverResponse> {
    const compareFlag = Boolean(params.compareCurrent && params.date);
    const key = `${params.law}|${params.file}|${params.para ?? ''}|${params.item ?? ''}|${params.date ?? ''}|${compareFlag ? '1' : '0'}`;
    const cached = hoverCache.get(key);
    if (cached) return cached;

    const sp = new URLSearchParams({
      law: params.law,
      file: params.file,
    });
    if (params.para !== null && params.para !== undefined) sp.set('para', String(params.para));
    if (params.item) sp.set('item', params.item);
    if (params.date) sp.set('date', params.date);
    if (compareFlag) sp.set('compare_current', 'true');

    const data = await fetchJson<HoverResponse>(`/api/hover?${sp.toString()}`, signal);
    hoverCache.set(key, data);
    return data;
  },

  async getArticleBlame(law: string, file: string, signal?: AbortSignal): Promise<ArticleBlameResponse> {
    const key = `${law}|${file}`;
    const cached = blameCache.get(key);
    if (cached) return cached;
    const sp = new URLSearchParams({ law, file });
    const data = await fetchJson<ArticleBlameResponse>(`/api/article/blame?${sp.toString()}`, signal);
    blameCache.set(key, data);
    return data;
  },

  async getArticleHistory(law: string, file: string, signal?: AbortSignal): Promise<ArticleHistoryResponse> {
    const key = `${law}|${file}`;
    const cached = historyCache.get(key);
    if (cached) return cached;
    const sp = new URLSearchParams({ law, file });
    const data = await fetchJson<ArticleHistoryResponse>(`/api/article/history?${sp.toString()}`, signal);
    historyCache.set(key, data);
    return data;
  },

  getArticleDiff(
    params: {
      law: string;
      file: string;
      from_sha?: string;
      to_sha?: string;
      from_date?: string;
      to_date?: string;
    },
    signal?: AbortSignal
  ): Promise<ArticleDiffResponse> {
    const sp = new URLSearchParams({
      law: params.law,
      file: params.file,
    });
    if (params.from_sha) sp.set('from_sha', params.from_sha);
    if (params.to_sha) sp.set('to_sha', params.to_sha);
    if (params.from_date) sp.set('from_date', params.from_date);
    if (params.to_date) sp.set('to_date', params.to_date);
    return fetchJson<ArticleDiffResponse>(`/api/article/diff?${sp.toString()}`, signal);
  },

  async getArticleMishiko(law: string, file: string, signal?: AbortSignal): Promise<ArticleMishikoResponse> {
    const key = `${law}|${file}`;
    const cached = mishikoArticleCache.get(key);
    if (cached) return cached;
    const sp = new URLSearchParams({ law, file });
    const data = await fetchJson<ArticleMishikoResponse>(`/api/article/mishiko?${sp.toString()}`, signal);
    mishikoArticleCache.set(key, data);
    return data;
  },

  async getArticleReferences(law: string, file: string, signal?: AbortSignal): Promise<ArticleReferencesResponse> {
    const key = `${law}|${file}`;
    const cached = refsCache.get(key);
    if (cached) return cached;
    const sp = new URLSearchParams({ law, file });
    const data = await fetchJson<ArticleReferencesResponse>(`/api/article/references?${sp.toString()}`, signal);
    if (data.crossref_index_ready !== false) {
      refsCache.set(key, data);
    }
    return data;
  },

  async getArticleJunyo(
    params: {
      law: string;
      file: string;
      date?: string | null;
    },
    signal?: AbortSignal
  ): Promise<ArticleJunyoResponse> {
    const key = `${params.law}|${params.file}|${params.date ?? ''}`;
    const cached = junyoCache.get(key);
    if (cached) return cached;
    const sp = new URLSearchParams({ law: params.law, file: params.file });
    if (params.date) sp.set('date', params.date);
    const data = await fetchJson<ArticleJunyoResponse>(`/api/article/junyo?${sp.toString()}`, signal);
    junyoCache.set(key, data);
    return data;
  },

  async getArticleGraph(
    params: {
      law: string;
      file: string;
      max_incoming?: number;
      max_outgoing?: number;
      max_cases?: number;
    },
    signal?: AbortSignal
  ): Promise<ArticleGraphResponse> {
    const maxIn = params.max_incoming ?? 18;
    const maxOut = params.max_outgoing ?? 18;
    const maxCases = params.max_cases ?? 10;
    const key = `${params.law}|${params.file}|${maxIn}|${maxOut}|${maxCases}`;
    const cached = graphCache.get(key);
    if (cached) return cached;
    const sp = new URLSearchParams({
      law: params.law,
      file: params.file,
      max_incoming: String(maxIn),
      max_outgoing: String(maxOut),
      max_cases: String(maxCases),
    });
    const data = await fetchJson<ArticleGraphResponse>(`/api/article/graph?${sp.toString()}`, signal);
    if (data.crossref_index_ready !== false) {
      graphCache.set(key, data);
    }
    return data;
  },

  search(
    params: {
      q: string;
      scope?: 'all' | 'laws' | 'articles' | 'cases';
      kind?: string;
      law?: string;
      limit?: number;
    },
    signal?: AbortSignal
  ): Promise<SearchResponse> {
    const sp = new URLSearchParams({ q: params.q });
    if (params.scope) sp.set('scope', params.scope);
    if (params.kind) sp.set('kind', params.kind);
    if (params.law) sp.set('law', params.law);
    if (params.limit !== undefined) sp.set('limit', String(params.limit));
    return fetchJson<SearchResponse>(`/api/search?${sp.toString()}`, signal);
  },

  getMishikoUpcoming(
    params: { q?: string; limit?: number } = {},
    signal?: AbortSignal
  ): Promise<MishikoUpcomingResponse> {
    const sp = new URLSearchParams();
    if (params.q) sp.set('q', params.q);
    if (params.limit !== undefined) sp.set('limit', String(params.limit));
    return fetchJson<MishikoUpcomingResponse>(`/api/mishiko/upcoming?${sp.toString()}`, signal);
  },

  getCases(
    params: {
      q?: string;
      court?: string;
      court_group?: string;
      year?: number;
      year_from?: number;
      year_to?: number;
      case_type?: string;
      law?: string;
      file?: string;
      sort?: 'date_desc' | 'date_asc' | string;
      limit?: number;
      offset?: number;
    } = {},
    signal?: AbortSignal
  ): Promise<CasesListResponse> {
    const sp = new URLSearchParams();
    if (params.q) sp.set('q', params.q);
    if (params.court) sp.set('court', params.court);
    if (params.court_group) sp.set('court_group', params.court_group);
    if (params.year !== undefined) sp.set('year', String(params.year));
    if (params.year_from !== undefined) sp.set('year_from', String(params.year_from));
    if (params.year_to !== undefined) sp.set('year_to', String(params.year_to));
    if (params.case_type) sp.set('case_type', params.case_type);
    if (params.law) sp.set('law', params.law);
    if (params.file) sp.set('file', params.file);
    if (params.sort) sp.set('sort', params.sort);
    if (params.limit !== undefined) sp.set('limit', String(params.limit));
    if (params.offset !== undefined) sp.set('offset', String(params.offset));
    return fetchJson<CasesListResponse>(`/api/cases?${sp.toString()}`, signal);
  },

  async getCase(
    params: { id?: string; path?: string },
    signal?: AbortSignal
  ): Promise<CaseDetailResponse> {
    const key = params.id ? `id:${params.id}` : `path:${params.path || ''}`;
    const cached = caseDetailCache.get(key);
    if (cached) return cached;

    const sp = new URLSearchParams();
    if (params.id) sp.set('id', params.id);
    else if (params.path) sp.set('path', params.path);
    const data = await fetchJson<CaseDetailResponse>(`/api/case?${sp.toString()}`, signal);
    caseDetailCache.set(key, data);
    if (data.case?.case_id) {
      caseDetailCache.set(`id:${data.case.case_id}`, data);
    }
    return data;
  },

  async getArticleCases(
    law: string,
    file: string,
    limit = 30,
    signal?: AbortSignal
  ): Promise<ArticleCasesResponse> {
    const key = `${law}|${file}|${limit}`;
    const cached = articleCasesCache.get(key);
    if (cached) return cached;
    const sp = new URLSearchParams({ law, file, limit: String(limit) });
    const data = await fetchJson<ArticleCasesResponse>(`/api/article/cases?${sp.toString()}`, signal);
    articleCasesCache.set(key, data);
    return data;
  },

  getCaselawStats(signal?: AbortSignal): Promise<CaselawStatsResponse> {
    return fetchJson<CaselawStatsResponse>('/api/cases/stats', signal);
  },

  // -------------------------------------------------------------------------
  // Wave 3 Feature 5: Workspace Projects & Annotations (+ Wave 5 lifecycle)
  // -------------------------------------------------------------------------

  getWorkspaceProjects(
    optionsOrSignal?: { include_archived?: boolean } | AbortSignal,
    maybeSignal?: AbortSignal
  ): Promise<WorkspaceProjectsResponse> {
    let includeArchived = false;
    let signal: AbortSignal | undefined = maybeSignal;
    if (optionsOrSignal instanceof AbortSignal) {
      signal = optionsOrSignal;
    } else if (optionsOrSignal && typeof optionsOrSignal === 'object') {
      includeArchived = Boolean(optionsOrSignal.include_archived);
    }
    const qs = includeArchived ? '?include_archived=true' : '';
    return fetchJson<WorkspaceProjectsResponse>(`/api/workspace/projects${qs}`, signal);
  },

  createWorkspaceProject(
    body: ProjectCreateRequest,
    signal?: AbortSignal
  ): Promise<ProjectSummary> {
    return mutateJson<ProjectSummary>('/api/workspace/projects', 'POST', body, signal);
  },

  updateWorkspaceProject(
    projectId: string,
    body: ProjectUpdateRequest,
    signal?: AbortSignal
  ): Promise<ProjectSummary> {
    return mutateJson<ProjectSummary>(
      `/api/workspace/projects/${encodeURIComponent(projectId)}`,
      'PATCH',
      body,
      signal
    );
  },

  duplicateWorkspaceProject(
    projectId: string,
    body?: ProjectDuplicateRequest,
    signal?: AbortSignal
  ): Promise<ProjectSummary> {
    return mutateJson<ProjectSummary>(
      `/api/workspace/projects/${encodeURIComponent(projectId)}/duplicate`,
      'POST',
      body ?? {},
      signal
    );
  },

  deleteWorkspaceProject(
    projectId: string,
    signal?: AbortSignal
  ): Promise<WorkspaceDeleteResponse> {
    return mutateJson<WorkspaceDeleteResponse>(
      `/api/workspace/projects/${encodeURIComponent(projectId)}`,
      'DELETE',
      undefined,
      signal
    );
  },

  getWorkspaceAnnotations(
    params: {
      project_id?: string;
      target_kind?: 'article' | 'case';
      law?: string;
      file?: string;
      case_id?: string;
      tag?: string;
      color?: string;
      q?: string;
    } = {},
    signal?: AbortSignal
  ): Promise<WorkspaceAnnotationsResponse> {
    const sp = new URLSearchParams();
    if (params.project_id) sp.set('project_id', params.project_id);
    if (params.target_kind) sp.set('target_kind', params.target_kind);
    if (params.law) sp.set('law', params.law);
    if (params.file) sp.set('file', params.file);
    if (params.case_id) sp.set('case_id', params.case_id);
    if (params.tag) sp.set('tag', params.tag);
    if (params.color) sp.set('color', params.color);
    if (params.q) sp.set('q', params.q);
    const qs = sp.toString();
    return fetchJson<WorkspaceAnnotationsResponse>(
      `/api/workspace/annotations${qs ? `?${qs}` : ''}`,
      signal
    );
  },

  createWorkspaceAnnotation(
    body: AnnotationCreateRequest,
    signal?: AbortSignal
  ): Promise<AnnotationItem> {
    return mutateJson<AnnotationItem>('/api/workspace/annotations', 'POST', body, signal);
  },

  updateWorkspaceAnnotation(
    annotationId: string,
    body: AnnotationUpdateRequest,
    signal?: AbortSignal
  ): Promise<AnnotationItem> {
    return mutateJson<AnnotationItem>(
      `/api/workspace/annotations/${encodeURIComponent(annotationId)}`,
      'PATCH',
      body,
      signal
    );
  },

  deleteWorkspaceAnnotation(
    annotationId: string,
    signal?: AbortSignal
  ): Promise<WorkspaceDeleteResponse> {
    return mutateJson<WorkspaceDeleteResponse>(
      `/api/workspace/annotations/${encodeURIComponent(annotationId)}`,
      'DELETE',
      undefined,
      signal
    );
  },

  exportWorkspaceProject(
    projectId: string,
    format: 'markdown' | 'json' = 'markdown',
    signal?: AbortSignal
  ): Promise<WorkspaceExportResponse> {
    const sp = new URLSearchParams({ format });
    return fetchJson<WorkspaceExportResponse>(
      `/api/workspace/projects/${encodeURIComponent(projectId)}/export?${sp.toString()}`,
      signal
    );
  },

  // -------------------------------------------------------------------------
  // Wave 3 Feature 6: Mishiko Calendar & Compliance Impact Check
  // -------------------------------------------------------------------------

  getMishikoCalendar(
    params: { year?: number; month?: number } = {},
    signal?: AbortSignal
  ): Promise<MishikoCalendarResponse> {
    const sp = new URLSearchParams();
    if (params.year !== undefined) sp.set('year', String(params.year));
    if (params.month !== undefined) sp.set('month', String(params.month));
    const qs = sp.toString();
    return fetchJson<MishikoCalendarResponse>(
      `/api/mishiko/calendar${qs ? `?${qs}` : ''}`,
      signal
    );
  },

  getCompliancePresets(signal?: AbortSignal): Promise<CompliancePresetsResponse> {
    return fetchJson<CompliancePresetsResponse>('/api/compliance/presets', signal);
  },

  checkCompliance(
    body: ComplianceCheckRequest,
    signal?: AbortSignal
  ): Promise<ComplianceCheckResponse> {
    return mutateJson<ComplianceCheckResponse>('/api/compliance/check', 'POST', body, signal);
  },

  // -------------------------------------------------------------------------
  // Wave 3 Feature 7: Diagnostics / Legal Linter
  // -------------------------------------------------------------------------

  async getArticleDiagnostics(
    law: string,
    file: string,
    signal?: AbortSignal
  ): Promise<ArticleDiagnosticsResponse> {
    const key = `${law}|${file}`;
    const cached = diagnosticsCache.get(key);
    if (cached && cached.index_ready) return cached;
    const sp = new URLSearchParams({ law, file });
    const data = await fetchJson<ArticleDiagnosticsResponse>(
      `/api/article/diagnostics?${sp.toString()}`,
      signal
    );
    if (data.index_ready) {
      diagnosticsCache.set(key, data);
    }
    return data;
  },

  getDiagnosticsOverview(
    params: {
      category?: string;
      severity?: string;
      reviewed_only?: boolean;
      drafting_errors_only?: boolean;
      q?: string;
      law?: string;
      limit?: number;
      offset?: number;
    } = {},
    signal?: AbortSignal
  ): Promise<GlobalDiagnosticsResponse> {
    const sp = new URLSearchParams();
    if (params.category) sp.set('category', params.category);
    if (params.severity) sp.set('severity', params.severity);
    if (params.reviewed_only) sp.set('reviewed_only', 'true');
    if (params.drafting_errors_only) sp.set('drafting_errors_only', 'true');
    if (params.q) sp.set('q', params.q);
    if (params.law) sp.set('law', params.law);
    if (params.limit !== undefined) sp.set('limit', String(params.limit));
    if (params.offset !== undefined) sp.set('offset', String(params.offset));
    const qs = sp.toString();
    return fetchJson<GlobalDiagnosticsResponse>(
      `/api/diagnostics/overview${qs ? `?${qs}` : ''}`,
      signal
    );
  },

  // -------------------------------------------------------------------------
  // Wave 3 Feature 8: Analytics Dashboard & Article Case Trend
  // -------------------------------------------------------------------------

  getAnalyticsOverview(signal?: AbortSignal): Promise<AnalyticsOverviewResponse> {
    return fetchJson<AnalyticsOverviewResponse>('/api/analytics/overview', signal);
  },

  async getArticleTrend(
    law: string,
    file: string,
    signal?: AbortSignal
  ): Promise<ArticleTrendResponse> {
    const key = `${law}|${file}`;
    const cached = articleTrendCache.get(key);
    if (cached) return cached;
    const sp = new URLSearchParams({ law, file });
    const data = await fetchJson<ArticleTrendResponse>(
      `/api/analytics/article-trend?${sp.toString()}`,
      signal
    );
    articleTrendCache.set(key, data);
    return data;
  },

  // -------------------------------------------------------------------------
  // Wave 4 Feature 9: AI Legal RAG Assistant
  // -------------------------------------------------------------------------

  getAssistantStatus(signal?: AbortSignal): Promise<AssistantStatusResponse> {
    return fetchJson<AssistantStatusResponse>('/api/assistant/status', signal);
  },

  updateAssistantConfig(
    body: AssistantConfigRequest,
    signal?: AbortSignal
  ): Promise<AssistantStatusResponse> {
    return mutateJson<AssistantStatusResponse>('/api/assistant/config', 'POST', body, signal);
  },

  testAssistantConfig(
    body: AssistantConfigRequest,
    signal?: AbortSignal
  ): Promise<AssistantTestResponse> {
    return mutateJson<AssistantTestResponse>('/api/assistant/test', 'POST', body, signal);
  },

  chatAssistant(
    body: AssistantChatRequest,
    signal?: AbortSignal
  ): Promise<AssistantChatResponse> {
    return mutateJson<AssistantChatResponse>('/api/assistant/chat', 'POST', body, signal);
  },

  getAssistantContextPrompt(
    body: AssistantContextPromptRequest,
    signal?: AbortSignal
  ): Promise<AssistantContextPromptResponse> {
    return mutateJson<AssistantContextPromptResponse>(
      '/api/assistant/context-prompt',
      'POST',
      body,
      signal
    );
  },

  // -------------------------------------------------------------------------
  // Wave 4 Feature 10: Bilingual JP/EN & Comparative Global Law Split
  // -------------------------------------------------------------------------

  async getBilingualArticle(
    law: string,
    file: string,
    signal?: AbortSignal
  ): Promise<BilingualArticleResponse> {
    const key = `${law}|${file}`;
    const cached = bilingualCache.get(key);
    if (cached) return cached;
    const sp = new URLSearchParams({ law, file });
    const data = await fetchJson<BilingualArticleResponse>(
      `/api/bilingual/article?${sp.toString()}`,
      signal
    );
    bilingualCache.set(key, data);
    return data;
  },

  async getComparativePresets(signal?: AbortSignal): Promise<ComparativePresetsResponse> {
    if (comparativePresetsCache) return comparativePresetsCache;
    const data = await fetchJson<ComparativePresetsResponse>('/api/comparative/presets', signal);
    comparativePresetsCache = data;
    return data;
  },

  async getComparativeJurisdictions(
    signal?: AbortSignal
  ): Promise<ComparativeJurisdictionsResponse> {
    if (comparativeJurisdictionsCache && comparativeJurisdictionsCache.jurisdictions.length > 0) {
      return comparativeJurisdictionsCache;
    }
    const data = await fetchJson<ComparativeJurisdictionsResponse>(
      '/api/comparative/jurisdictions',
      signal
    );
    if (data.jurisdictions.length > 0) {
      comparativeJurisdictionsCache = data;
    }
    return data;
  },

  searchComparative(
    params: { q: string; jurisdiction?: string; limit?: number },
    signal?: AbortSignal
  ): Promise<ComparativeSearchResponse> {
    const sp = new URLSearchParams({ q: params.q });
    if (params.jurisdiction) sp.set('jurisdiction', params.jurisdiction);
    if (params.limit !== undefined) sp.set('limit', String(params.limit));
    return fetchJson<ComparativeSearchResponse>(`/api/comparative/search?${sp.toString()}`, signal);
  },

  async getComparativeProvision(
    params: { path: string; date?: string | null },
    signal?: AbortSignal
  ): Promise<ComparativeProvisionResponse> {
    const key = `${params.path}|${params.date || ''}`;
    const cached = comparativeProvisionCache.get(key);
    if (cached && !cached.offline_error) return cached;
    const sp = new URLSearchParams({ path: params.path });
    if (params.date) sp.set('date', params.date);
    const data = await fetchJson<ComparativeProvisionResponse>(
      `/api/comparative/provision?${sp.toString()}`,
      signal
    );
    if (!data.offline_error && data.raw_text) {
      comparativeProvisionCache.set(key, data);
    }
    return data;
  },

  // -------------------------------------------------------------------------
  // Wave 5 Feature 1: Auth, Setup Key, TOTP 2FA & YubiKey WebAuthn
  // -------------------------------------------------------------------------

  getAuthSetupStatus(signal?: AbortSignal): Promise<AuthSetupStatusResponse> {
    return fetchJson<AuthSetupStatusResponse>('/api/auth/setup-status', signal);
  },

  issueSetupKey(signal?: AbortSignal): Promise<AuthIssueKeyResponse> {
    return mutateJson<AuthIssueKeyResponse>('/api/auth/setup/issue-key', 'POST', {}, signal);
  },

  loginWithSetupKey(
    body: AuthSetupLoginRequest,
    signal?: AbortSignal
  ): Promise<AuthLoginResponse> {
    return mutateJson<AuthLoginResponse>('/api/auth/setup/login-with-key', 'POST', body, signal);
  },

  regenerateRecoveryKey(
    body: { current_password?: string | null; totp_code?: string | null } = {},
    signal?: AbortSignal
  ): Promise<AuthIssueKeyResponse> {
    return mutateJson<AuthIssueKeyResponse>(
      '/api/auth/recovery-key/regenerate',
      'POST',
      body,
      signal
    );
  },

  loginPassword(body: AuthLoginRequest, signal?: AbortSignal): Promise<AuthLoginResponse> {
    return mutateJson<AuthLoginResponse>('/api/auth/login', 'POST', body, signal);
  },

  verify2fa(body: AuthVerify2faRequest, signal?: AbortSignal): Promise<AuthLoginResponse> {
    return mutateJson<AuthLoginResponse>('/api/auth/login/verify-2fa', 'POST', body, signal);
  },

  logout(signal?: AbortSignal): Promise<AuthStatusMessageResponse> {
    return mutateJson<AuthStatusMessageResponse>('/api/auth/logout', 'POST', {}, signal);
  },

  getAuthMe(signal?: AbortSignal): Promise<AuthUserInfo> {
    return fetchJson<AuthUserInfo>('/api/auth/me', signal);
  },

  updateAuthProfile(
    body: AuthProfileUpdateRequest,
    signal?: AbortSignal
  ): Promise<AuthUserInfo> {
    return mutateJson<AuthUserInfo>('/api/auth/profile', 'PATCH', body, signal);
  },

  setupTotp(signal?: AbortSignal): Promise<TotpSetupResponse> {
    return mutateJson<TotpSetupResponse>('/api/auth/totp/setup', 'POST', {}, signal);
  },

  enableTotp(
    body: TotpConfirmRequest,
    signal?: AbortSignal
  ): Promise<AuthStatusMessageResponse> {
    return mutateJson<AuthStatusMessageResponse>('/api/auth/totp/enable', 'POST', body, signal);
  },

  disableTotp(
    body: TotpDisableRequest,
    signal?: AbortSignal
  ): Promise<AuthStatusMessageResponse> {
    return mutateJson<AuthStatusMessageResponse>('/api/auth/totp/disable', 'POST', body, signal);
  },

  async listWebAuthnCredentials(signal?: AbortSignal): Promise<WebAuthnCredentialInfo[]> {
    const res = await fetchJson<
      WebAuthnCredentialInfo[] | { credentials?: WebAuthnCredentialInfo[]; items?: WebAuthnCredentialInfo[] }
    >('/api/auth/webauthn/credentials', signal);
    if (Array.isArray(res)) return res;
    return res.credentials ?? res.items ?? [];
  },

  renameWebAuthnCredential(
    credentialId: string,
    body: WebAuthnRenameRequest,
    signal?: AbortSignal
  ): Promise<WebAuthnCredentialInfo> {
    return mutateJson<WebAuthnCredentialInfo>(
      `/api/auth/webauthn/credentials/${encodeURIComponent(credentialId)}`,
      'PATCH',
      body,
      signal
    );
  },

  deleteWebAuthnCredential(
    credentialId: string,
    signal?: AbortSignal
  ): Promise<{ deleted?: boolean; id?: string }> {
    return mutateJson<{ deleted?: boolean; id?: string }>(
      `/api/auth/webauthn/credentials/${encodeURIComponent(credentialId)}`,
      'DELETE',
      undefined,
      signal
    );
  },

  startWebAuthnRegister(
    body: WebAuthnStartRequest = {},
    signal?: AbortSignal
  ): Promise<WebAuthnStartResponse> {
    return mutateJson<WebAuthnStartResponse>(
      '/api/auth/webauthn/register/start',
      'POST',
      body,
      signal
    );
  },

  finishWebAuthnRegister(
    body: WebAuthnFinishRequest,
    signal?: AbortSignal
  ): Promise<WebAuthnCredentialInfo> {
    return mutateJson<WebAuthnCredentialInfo>(
      '/api/auth/webauthn/register/finish',
      'POST',
      body,
      signal
    );
  },

  startWebAuthnLogin(
    body: WebAuthnStartRequest = {},
    signal?: AbortSignal
  ): Promise<WebAuthnStartResponse> {
    return mutateJson<WebAuthnStartResponse>(
      '/api/auth/webauthn/login/start',
      'POST',
      body,
      signal
    );
  },

  finishWebAuthnLogin(
    body: WebAuthnFinishRequest,
    signal?: AbortSignal
  ): Promise<AuthLoginResponse> {
    return mutateJson<AuthLoginResponse>(
      '/api/auth/webauthn/login/finish',
      'POST',
      body,
      signal
    );
  },

  // -------------------------------------------------------------------------
  // Wave 5 Feature 2: AI Chat Sessions & Live SSE Streaming
  // -------------------------------------------------------------------------

  async listAssistantSessions(
    params: { project_id?: string | null; include_archived?: boolean } = {},
    signal?: AbortSignal
  ): Promise<ChatSessionSummary[]> {
    const sp = new URLSearchParams();
    if (params.project_id) sp.set('project_id', params.project_id);
    if (params.include_archived) sp.set('include_archived', 'true');
    const qs = sp.toString();
    const res = await fetchJson<
      ChatSessionSummary[] | { sessions?: ChatSessionSummary[]; items?: ChatSessionSummary[] }
    >(`/api/assistant/sessions${qs ? `?${qs}` : ''}`, signal);
    if (Array.isArray(res)) return res;
    return res.sessions ?? res.items ?? [];
  },

  createAssistantSession(
    body: ChatSessionCreateRequest = {},
    signal?: AbortSignal
  ): Promise<ChatSessionSummary> {
    return mutateJson<ChatSessionSummary>('/api/assistant/sessions', 'POST', body, signal);
  },

  getAssistantSession(
    sessionId: string,
    signal?: AbortSignal
  ): Promise<ChatSessionDetailResponse> {
    return fetchJson<ChatSessionDetailResponse>(
      `/api/assistant/sessions/${encodeURIComponent(sessionId)}`,
      signal
    );
  },

  updateAssistantSession(
    sessionId: string,
    body: ChatSessionUpdateRequest,
    signal?: AbortSignal
  ): Promise<ChatSessionSummary> {
    return mutateJson<ChatSessionSummary>(
      `/api/assistant/sessions/${encodeURIComponent(sessionId)}`,
      'PATCH',
      body,
      signal
    );
  },

  deleteAssistantSession(
    sessionId: string,
    signal?: AbortSignal
  ): Promise<{ deleted?: boolean; id?: string }> {
    return mutateJson<{ deleted?: boolean; id?: string }>(
      `/api/assistant/sessions/${encodeURIComponent(sessionId)}`,
      'DELETE',
      undefined,
      signal
    );
  },

  async streamAssistantChat(
    body: AssistantChatRequest,
    handlers: AssistantStreamHandlers,
    signal?: AbortSignal
  ): Promise<AssistantChatResponse | null> {
    const res = await fetch('/api/assistant/chat/stream', {
      method: 'POST',
      credentials: 'same-origin',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'text/event-stream',
      },
      body: JSON.stringify(body),
      signal,
    });

    if (!res.ok) {
      maybeNotifyUnauthorized('/api/assistant/chat/stream', res.status);
      let msg = `HTTP ${res.status}`;
      try {
        const parsed = await res.json();
        msg = parsed.detail || parsed.message || msg;
      } catch {
        // ignore parse failure
      }
      throw new ApiError(res.status, msg);
    }

    if (!res.body) {
      throw new Error('ストリーミングレスポンスを受信できませんでした');
    }

    const reader = res.body.getReader();
    const decoder = new TextDecoder('utf-8');
    let buffer = '';
    let finalResponse: AssistantChatResponse | null = null;

    const dispatchBlock = (rawBlock: string) => {
      const block = rawBlock.replace(/\r/g, '');
      if (!block.trim()) return;
      let eventType = 'message';
      const dataLines: string[] = [];
      for (const line of block.split('\n')) {
        if (line.startsWith('event:')) {
          eventType = line.slice(6).trim();
        } else if (line.startsWith('data:')) {
          dataLines.push(line.slice(5).trimStart());
        }
      }
      if (dataLines.length === 0) return;
      const dataRaw = dataLines.join('\n');
      let parsed: unknown = dataRaw;
      try {
        parsed = JSON.parse(dataRaw);
      } catch {
        // leave as string
      }

      if (eventType === 'step' && parsed && typeof parsed === 'object') {
        handlers.onStep?.(parsed as ThinkingStep);
      } else if (eventType === 'thinking') {
        const delta =
          typeof parsed === 'string'
            ? parsed
            : typeof (parsed as Record<string, unknown>)?.delta === 'string'
              ? ((parsed as Record<string, unknown>).delta as string)
              : typeof (parsed as Record<string, unknown>)?.text === 'string'
                ? ((parsed as Record<string, unknown>).text as string)
                : '';
        if (delta) handlers.onThinking?.(delta);
      } else if (eventType === 'delta') {
        const delta =
          typeof parsed === 'string'
            ? parsed
            : typeof (parsed as Record<string, unknown>)?.delta === 'string'
              ? ((parsed as Record<string, unknown>).delta as string)
              : typeof (parsed as Record<string, unknown>)?.text === 'string'
                ? ((parsed as Record<string, unknown>).text as string)
                : '';
        if (delta) handlers.onDelta?.(delta);
      } else if (eventType === 'done' && parsed && typeof parsed === 'object') {
        finalResponse = parsed as AssistantChatResponse;
        handlers.onDone?.(finalResponse);
      } else if (eventType === 'error') {
        const msg =
          typeof parsed === 'string'
            ? parsed
            : typeof (parsed as Record<string, unknown>)?.message === 'string'
              ? ((parsed as Record<string, unknown>).message as string)
              : 'ストリーミング中にエラーが発生しました';
        handlers.onError?.(msg);
      }
    };

    try {
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        buffer = buffer.replace(/\r\n/g, '\n');

        let sepIdx = buffer.indexOf('\n\n');
        while (sepIdx !== -1) {
          const block = buffer.slice(0, sepIdx);
          buffer = buffer.slice(sepIdx + 2);
          dispatchBlock(block);
          sepIdx = buffer.indexOf('\n\n');
        }
      }
      if (buffer.trim()) {
        dispatchBlock(buffer);
      }
    } finally {
      reader.releaseLock();
    }

    return finalResponse;
  },

  // -------------------------------------------------------------------------
  // Wave 5 Feature 3: Search & Operation Activity History
  // -------------------------------------------------------------------------

  getActivityHistory(
    params: { kind?: string; q?: string; limit?: number; offset?: number } = {},
    signal?: AbortSignal
  ): Promise<ActivityLogListResponse> {
    const sp = new URLSearchParams();
    if (params.kind && params.kind !== 'all') sp.set('kind', params.kind);
    if (params.q) sp.set('q', params.q);
    if (params.limit !== undefined) sp.set('limit', String(params.limit));
    if (params.offset !== undefined) sp.set('offset', String(params.offset));
    const qs = sp.toString();
    return fetchJson<ActivityLogListResponse>(`/api/history${qs ? `?${qs}` : ''}`, signal);
  },

  recordActivity(body: ActivityLogCreateRequest, signal?: AbortSignal): Promise<unknown> {
    return mutateJson<unknown>('/api/history', 'POST', body, signal);
  },

  deleteActivityItem(id: number, signal?: AbortSignal): Promise<{ deleted?: boolean }> {
    return mutateJson<{ deleted?: boolean }>(`/api/history/${id}`, 'DELETE', undefined, signal);
  },

  clearActivityHistory(
    kind?: string,
    signal?: AbortSignal
  ): Promise<{ deleted_count?: number; deleted?: number }> {
    const sp = new URLSearchParams();
    if (kind && kind !== 'all') sp.set('kind', kind);
    const qs = sp.toString();
    return mutateJson<{ deleted_count?: number; deleted?: number }>(
      `/api/history${qs ? `?${qs}` : ''}`,
      'DELETE',
      undefined,
      signal
    );
  },

  // -------------------------------------------------------------------------
  // Wave 5 Feature 4: User Reading / UX Preferences
  // -------------------------------------------------------------------------

  getUserPreferences(signal?: AbortSignal): Promise<UserPreferences> {
    return fetchJson<UserPreferences>('/api/user/preferences', signal);
  },

  saveUserPreferences(
    prefs: UserPreferences,
    signal?: AbortSignal
  ): Promise<UserPreferences> {
    return mutateJson<UserPreferences>('/api/user/preferences', 'PUT', prefs, signal);
  },
};

export function clearApiCaches(): void {
  hoverCache.clear();
  tocCache.clear();
  articleCache.clear();
  historyCache.clear();
  blameCache.clear();
  refsCache.clear();
  mishikoArticleCache.clear();
  caseDetailCache.clear();
  articleCasesCache.clear();
  junyoCache.clear();
  graphCache.clear();
  diagnosticsCache.clear();
  articleTrendCache.clear();
  bilingualCache.clear();
  comparativeProvisionCache.clear();
  comparativePresetsCache = null;
  comparativeJurisdictionsCache = null;
}

export { ApiError };
