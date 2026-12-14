import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  BookOpen,
  Brain,
  Check,
  ChevronDown,
  ChevronUp,
  Clock,
  Columns2,
  Copy,
  Database,
  Eye,
  EyeOff,
  FileText,
  History,
  Landmark,
  Languages,
  Loader2,
  PanelRight,
  PlugZap,
  Plus,
  Scale,
  SendHorizontal,
  Settings,
  ShieldAlert,
  Sparkles,
  Trash2,
  X,
  Zap,
} from 'lucide-react';
import { api, ApiError } from '../../api/client';
import type {
  AssistantAction,
  AssistantChatResponse,
  AssistantCitation,
  AssistantHistoryMessage,
  AssistantProvider,
  AssistantStatusResponse,
  AssistantTestResponse,
  CaseDetailResponse,
  ChatSessionSummary,
  EditorTab,
  NavLocation,
  ThinkingMode,
  ThinkingStep,
} from '../../types/api';
import { formatArticleLabel } from '../../utils/format';
import { ChatSessionsDrawer } from './ChatSessionsDrawer';
import { SafeMarkdown } from './SafeMarkdown';
import { LiveThinkingStreamCard, ThinkingTraceAccordion } from './ThinkingTraceCard';

export interface AssistantTriggerRequest {
  nonce: number;
  action: AssistantAction;
  label?: string;
}

interface AssistantPanelProps {
  width: number;
  activeEditorTab: EditorTab | null;
  activeCaseDetail: CaseDetailResponse | null;
  activeProjectId?: string | null;
  activeProjectName?: string | null;
  defaultThinkingMode?: ThinkingMode;
  onChangeDefaultThinkingMode?: (mode: ThinkingMode) => void;
  pendingTrigger?: AssistantTriggerRequest | null;
  onClose: () => void;
  onSwitchToInspector?: () => void;
  onOpenLocation: (loc: NavLocation, openToSide?: boolean) => void;
  onChatCompleted?: () => void;
}

interface ChatMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  action?: AssistantAction;
  actionLabel?: string;
  contextTitle?: string;
  response?: AssistantChatResponse;
  error?: string;
  createdAt: number;
}

interface ModelPreset {
  id: string;
  tag: string;
}

interface ProviderOption {
  id: AssistantProvider;
  label: string;
  shortLabel: string;
  needsKey: boolean;
  needsBaseUrl: boolean;
  defaultModel: string;
  defaultBaseUrl: string;
  modelPlaceholder: string;
  presetModels: ModelPreset[];
}

const PROVIDER_OPTIONS: ProviderOption[] = [
  {
    id: 'local',
    label: 'ローカル RAG（APIキー不要）',
    shortLabel: 'ローカル RAG',
    needsKey: false,
    needsBaseUrl: false,
    defaultModel: 'grounded-rag-v1',
    defaultBaseUrl: '',
    modelPlaceholder: 'grounded-rag-v1',
    presetModels: [],
  },
  {
    id: 'gemini',
    label: 'Google Gemini',
    shortLabel: 'Gemini',
    needsKey: true,
    needsBaseUrl: false,
    defaultModel: 'gemini-4-neon',
    defaultBaseUrl: '',
    modelPlaceholder: '例: gemini-4-neon',
    presetModels: [
      { id: 'gemini-4-neon', tag: '主力' },
      { id: 'gemini-4-carbon', tag: '最上位' },
      { id: 'gemini-4-hydrogen', tag: '高速' },
      { id: 'gemini-3.8-flash', tag: 'Flash' },
      { id: 'gemini-3.5-flash-lite', tag: '軽量' },
    ],
  },
  {
    id: 'anthropic',
    label: 'Anthropic Claude',
    shortLabel: 'Claude',
    needsKey: true,
    needsBaseUrl: false,
    defaultModel: 'claude-sonnet-4-6',
    defaultBaseUrl: '',
    modelPlaceholder: '例: claude-sonnet-4-6',
    presetModels: [
      { id: 'claude-sonnet-4-6', tag: '安定主力' },
      { id: 'claude-opus-4-6', tag: '高性能' },
      { id: 'claude-haiku-4-5-20251001', tag: '最速' },
      { id: 'claude-sonnet-5-5', tag: '最新' },
      { id: 'claude-opus-5-5', tag: '最上位' },
    ],
  },
  {
    id: 'openai_compat',
    label: 'OpenAI / LM Studio 互換',
    shortLabel: 'OpenAI互換',
    needsKey: true,
    needsBaseUrl: true,
    defaultModel: 'gpt-6.2-sol',
    defaultBaseUrl: 'https://api.openai.com/v1',
    modelPlaceholder: '例: gpt-6.2-sol, local-model',
    presetModels: [
      { id: 'gpt-6.2-sol', tag: '主力' },
      { id: 'gpt-6.2-astra', tag: '最上位' },
      { id: 'gpt-6-luna', tag: '高速' },
      { id: 'gpt-6.1-terra', tag: '汎用' },
    ],
  },
  {
    id: 'ollama',
    label: 'Ollama（ローカルLLM）',
    shortLabel: 'Ollama',
    needsKey: false,
    needsBaseUrl: true,
    defaultModel: 'qwen3:14b',
    defaultBaseUrl: 'http://127.0.0.1:11434',
    modelPlaceholder: '例: qwen3:14b, gemma3:12b',
    presetModels: [
      { id: 'qwen3:14b', tag: '日本語◎' },
      { id: 'qwen2.5:14b', tag: '安定' },
      { id: 'gemma3:12b', tag: '軽量' },
      { id: 'gpt-oss:20b', tag: '推論' },
    ],
  },
];

function getProviderShortLabel(provider: string | undefined): string {
  const found = PROVIDER_OPTIONS.find((p) => p.id === provider);
  if (found) return found.shortLabel;
  return provider || 'ローカル RAG';
}

async function copyTextToClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // fallback below
  }
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

export function AssistantPanel({
  width,
  activeEditorTab,
  activeCaseDetail,
  activeProjectId,
  activeProjectName,
  defaultThinkingMode = 'balanced',
  onChangeDefaultThinkingMode,
  pendingTrigger,
  onClose,
  onSwitchToInspector,
  onOpenLocation,
  onChatCompleted,
}: AssistantPanelProps) {
  const isCaseActive = activeEditorTab?.kind === 'case';

  // Provider status & config form
  const [status, setStatus] = useState<AssistantStatusResponse | null>(null);
  const [configOpen, setConfigOpen] = useState(false);
  const [cfgProvider, setCfgProvider] = useState<AssistantProvider>('local');
  const [cfgModel, setCfgModel] = useState('');
  const [cfgBaseUrl, setCfgBaseUrl] = useState('');
  const [cfgApiKey, setCfgApiKey] = useState('');
  const [showApiKey, setShowApiKey] = useState(false);
  const [cfgTemperature, setCfgTemperature] = useState(0.2);
  const [cfgSaving, setCfgSaving] = useState(false);
  const [cfgTesting, setCfgTesting] = useState(false);
  const [cfgError, setCfgError] = useState<string | null>(null);
  const [cfgSaved, setCfgSaved] = useState(false);
  const [testResult, setTestResult] = useState<AssistantTestResponse | null>(null);
  const [liveModelsByProvider, setLiveModelsByProvider] = useState<Record<string, string[]>>({});
  const formInitializedRef = useRef(false);

  // Wave 5: Persistent Chat Sessions + Thinking Mode + Live SSE Streaming
  const [thinkingMode, setThinkingMode] = useState<ThinkingMode>(defaultThinkingMode);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [sessions, setSessions] = useState<ChatSessionSummary[]>([]);
  const [sessionsLoading, setSessionsLoading] = useState(false);
  const [showArchivedSessions, setShowArchivedSessions] = useState(false);
  const [filterSessionsByProject, setFilterSessionsByProject] = useState(false);
  const [activeSessionId, setActiveSessionId] = useState<string | null>(null);
  const [loadingSession, setLoadingSession] = useState(false);

  // Live SSE streaming state
  const [streamSteps, setStreamSteps] = useState<ThinkingStep[]>([]);
  const [streamThinking, setStreamThinking] = useState('');
  const [streamAnswer, setStreamAnswer] = useState('');
  const streamAbortRef = useRef<AbortController | null>(null);

  // Conversation state
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [input, setInput] = useState('');
  const [sending, setSending] = useState(false);
  const [copiedPromptChars, setCopiedPromptChars] = useState<number | null>(null);
  const [copyingPrompt, setCopyingPrompt] = useState(false);
  const [copiedMessageId, setCopiedMessageId] = useState<string | null>(null);
  const [expandedCitations, setExpandedCitations] = useState<Record<string, boolean>>({});

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const lastHandledTriggerRef = useRef<number>(0);

  // Active target descriptor
  const activeTarget = useMemo(() => {
    if (!activeEditorTab) return null;
    if (activeEditorTab.kind === 'case' && activeEditorTab.caseId) {
      const court = activeCaseDetail?.case.court || activeEditorTab.court || '';
      const caseNo = activeCaseDetail?.case.case_no || activeEditorTab.caseNo || '';
      const title =
        [court, caseNo].filter(Boolean).join(' ') ||
        activeCaseDetail?.case.case_name ||
        activeEditorTab.caseTitle ||
        `判例 ${activeEditorTab.caseId}`;
      return {
        target_kind: 'case' as const,
        case_id: activeEditorTab.caseId,
        law_path: null,
        file: null,
        as_of_date: null,
        displayTitle: title,
        hasMishiko: false,
      };
    }
    const artLabel = formatArticleLabel(activeEditorTab.articleNum, activeEditorTab.file);
    return {
      target_kind: 'article' as const,
      law_path: activeEditorTab.lawPath,
      file: activeEditorTab.file,
      case_id: null,
      as_of_date: activeEditorTab.asOfDate || null,
      displayTitle: `${activeEditorTab.lawTitle} ${artLabel}`.trim(),
      hasMishiko: Boolean(activeEditorTab.hasMishiko),
    };
  }, [activeEditorTab, activeCaseDetail]);

  const syncFormFromStatus = useCallback((st: AssistantStatusResponse) => {
    setCfgProvider(st.active_provider);
    setCfgModel(st.active_model || '');
    setCfgBaseUrl(st.base_url || '');
    setCfgApiKey('');
    if (st.thinking_mode === 'fast' || st.thinking_mode === 'balanced' || st.thinking_mode === 'deep') {
      setThinkingMode(st.thinking_mode);
    }
  }, []);

  const loadStatus = useCallback(
    async (signal?: AbortSignal, syncForm = false) => {
      try {
        const res = await api.getAssistantStatus(signal);
        setStatus(res);
        if (syncForm && !formInitializedRef.current) {
          formInitializedRef.current = true;
          syncFormFromStatus(res);
        }
      } catch {
        // ignore transient errors
      }
    },
    [syncFormFromStatus]
  );

  const loadSessions = useCallback(
    async (signal?: AbortSignal) => {
      setSessionsLoading(true);
      try {
        const list = await api.listAssistantSessions(
          {
            project_id: filterSessionsByProject ? activeProjectId || undefined : undefined,
            include_archived: true,
          },
          signal
        );
        setSessions(list);
      } catch {
        // ignore transient errors
      } finally {
        if (!signal?.aborted) setSessionsLoading(false);
      }
    },
    [filterSessionsByProject, activeProjectId]
  );

  useEffect(() => {
    const controller = new AbortController();
    loadStatus(controller.signal, true);
    loadSessions(controller.signal);
    return () => controller.abort();
  }, [loadStatus, loadSessions]);

  // Refresh status silently when opening config drawer (NEVER overwrite user's in-progress form edits!)
  useEffect(() => {
    if (!configOpen) return;
    const controller = new AbortController();
    loadStatus(controller.signal, false);
    return () => controller.abort();
  }, [configOpen, loadStatus]);

  useEffect(() => {
    if (!historyOpen) return;
    const controller = new AbortController();
    loadSessions(controller.signal);
    return () => controller.abort();
  }, [historyOpen, loadSessions]);

  // Cleanup any in-flight stream on unmount
  useEffect(() => {
    return () => {
      streamAbortRef.current?.abort();
    };
  }, []);

  const handleSelectSession = useCallback(async (sess: ChatSessionSummary) => {
    setLoadingSession(true);
    try {
      const detail = await api.getAssistantSession(sess.id);
      setActiveSessionId(detail.session.id);
      const hydrated: ChatMessage[] = detail.messages.map((rec) => {
        if (rec.role === 'user') {
          return {
            id: rec.id,
            role: 'user',
            content: rec.content,
            action: (rec.action as AssistantAction) || 'custom',
            contextTitle: detail.session.title,
            createdAt: Date.parse(rec.created_at) || Date.now(),
          };
        }
        return {
          id: rec.id,
          role: 'assistant',
          content: rec.content,
          action: (rec.action as AssistantAction) || 'custom',
          contextTitle: detail.session.title,
          response: {
            answer_markdown: rec.content,
            provider_used: rec.provider_used || 'local',
            model_used: rec.model_used || '',
            action: rec.action || 'custom',
            context_title: detail.session.title,
            context_badges: [],
            citations: rec.citations || [],
            fallback_notice: rec.fallback_notice ?? null,
            latency_ms: rec.latency_ms || 0,
            session_id: detail.session.id,
            message_id: rec.id,
            thinking_text: rec.thinking_text ?? null,
            thinking_steps: rec.thinking_steps || [],
          },
          createdAt: Date.parse(rec.created_at) || Date.now(),
        };
      });
      setMessages(hydrated);
      setExpandedCitations({});
      setHistoryOpen(false);
    } catch {
      // ignore load error
    } finally {
      setLoadingSession(false);
    }
  }, []);

  const handleNewChat = useCallback(() => {
    streamAbortRef.current?.abort();
    setActiveSessionId(null);
    setMessages([]);
    setExpandedCitations({});
    setStreamSteps([]);
    setStreamThinking('');
    setStreamAnswer('');
    setHistoryOpen(false);
  }, []);

  const handleRenameSession = useCallback(async (sessionId: string, title: string) => {
    const updated = await api.updateAssistantSession(sessionId, { title });
    setSessions((prev) => prev.map((s) => (s.id === sessionId ? updated : s)));
  }, []);

  const handlePinSession = useCallback(async (sessionId: string, pinned: boolean) => {
    const updated = await api.updateAssistantSession(sessionId, { pinned });
    setSessions((prev) =>
      [...prev.map((s) => (s.id === sessionId ? updated : s))].sort(
        (a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at.localeCompare(a.updated_at)
      )
    );
  }, []);

  const handleArchiveSession = useCallback(async (sessionId: string, archived: boolean) => {
    const updated = await api.updateAssistantSession(sessionId, { archived });
    setSessions((prev) => prev.map((s) => (s.id === sessionId ? updated : s)));
  }, []);

  const handleDeleteSession = useCallback(
    async (sessionId: string) => {
      await api.deleteAssistantSession(sessionId);
      setSessions((prev) => prev.filter((s) => s.id !== sessionId));
      if (activeSessionId === sessionId) {
        setActiveSessionId(null);
        setMessages([]);
      }
    },
    [activeSessionId]
  );

  // Smart auto-scroll
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;

    const latest = messages[messages.length - 1];
    if (!sending && latest && latest.role === 'assistant') {
      const target = el.querySelector<HTMLElement>(`[data-msg-id="${latest.id}"]`);
      if (target) {
        const delta = target.getBoundingClientRect().top - el.getBoundingClientRect().top;
        el.scrollTop = Math.max(0, el.scrollTop + delta - 12);
        return;
      }
    }
    el.scrollTop = el.scrollHeight;
  }, [messages, sending, streamSteps, streamThinking, streamAnswer]);

  const quickActions = useMemo<
    Array<{
      action: AssistantAction;
      label: string;
      desc: string;
      icon: React.ComponentType<{ className?: string }>;
    }>
  >(() => {
    if (isCaseActive) {
      return [
        {
          action: 'case_summary',
          label: '判例3行要約',
          desc: '結論・争点・引用条文の改正影響を簡潔に整理',
          icon: FileText,
        },
        {
          action: 'explain',
          label: '争点と規範の整理',
          desc: '判決構成と法的判断枠組みを読み解く',
          icon: BookOpen,
        },
        {
          action: 'amendment_impact',
          label: '引用条文の改正影響',
          desc: '判決後の法改正有無と現行法との差分を確認',
          icon: ShieldAlert,
        },
      ];
    }
    return [
      {
        action: 'explain',
        label: '条文の構造解説',
        desc: '原則・ただし書・定義語・関連判例を体系化',
        icon: BookOpen,
      },
      {
        action: 'amendment_impact',
        label: '法改正・実務影響',
        desc: '未施行改正(mishiko)・波及法令・実務チェック',
        icon: ShieldAlert,
      },
      {
        action: 'translate_en',
        label: '英訳・英語解説',
        desc: '公式対訳・MOJ法令用語辞書・英語サマリー',
        icon: Languages,
      },
    ];
  }, [isCaseActive]);

  const runChat = useCallback(
    async (action: AssistantAction, questionText: string, actionLabel?: string) => {
      if (!activeTarget || sending) return;
      const trimmedQ = questionText.trim();
      const displayUserText =
        action === 'custom' ? trimmedQ : trimmedQ || actionLabel || action;
      if (!displayUserText) return;

      const userMsgId = `u-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
      const userMessage: ChatMessage = {
        id: userMsgId,
        role: 'user',
        content: displayUserText,
        action,
        actionLabel,
        contextTitle: activeTarget.displayTitle,
        createdAt: Date.now(),
      };

      const recentHistory: AssistantHistoryMessage[] = messages
        .filter((m) => !m.error)
        .slice(-8)
        .map((m) => ({ role: m.role, content: m.content }));

      setMessages((prev) => [...prev, userMessage]);
      if (action === 'custom') setInput('');
      setSending(true);
      setStreamSteps([]);
      setStreamThinking('');
      setStreamAnswer('');

      const controller = new AbortController();
      streamAbortRef.current = controller;

      const requestPayload = {
        target_kind: activeTarget.target_kind,
        law_path: activeTarget.law_path,
        file: activeTarget.file,
        case_id: activeTarget.case_id,
        as_of_date: activeTarget.as_of_date,
        action,
        question: trimmedQ,
        history: recentHistory,
        session_id: activeSessionId,
        project_id: activeProjectId || 'default',
        thinking_mode: thinkingMode,
      };

      let collectedSteps: ThinkingStep[] = [];
      let collectedThinking = '';
      let collectedAnswer = '';
      let streamErrorMsg: string | null = null;

      try {
        let finalResp: AssistantChatResponse | null = null;
        try {
          finalResp = await api.streamAssistantChat(
            requestPayload,
            {
              onStep: (step) => {
                setStreamSteps((prev) => {
                  const idx = prev.findIndex((s) => s.phase === step.phase);
                  const next =
                    idx >= 0
                      ? prev.map((s, i) => (i === idx ? step : s))
                      : [...prev, step];
                  collectedSteps = next;
                  return next;
                });
              },
              onThinking: (delta) => {
                collectedThinking += delta;
                setStreamThinking(collectedThinking);
              },
              onDelta: (delta) => {
                collectedAnswer += delta;
                setStreamAnswer(collectedAnswer);
              },
              onError: (msg) => {
                streamErrorMsg = msg;
              },
            },
            controller.signal
          );
        } catch (streamErr) {
          if (streamErr instanceof DOMException && streamErr.name === 'AbortError') {
            throw streamErr;
          }
          if (streamErr instanceof ApiError && (streamErr.status === 404 || streamErr.status === 501)) {
            finalResp = await api.chatAssistant(requestPayload, controller.signal);
          } else {
            throw streamErr;
          }
        }

        if (streamErrorMsg) {
          throw new Error(streamErrorMsg);
        }

        const resolvedResp: AssistantChatResponse = finalResp ?? {
          answer_markdown: collectedAnswer,
          provider_used: status?.active_provider || 'local',
          model_used: status?.active_model || 'grounded-rag-v1',
          action,
          context_title: activeTarget.displayTitle,
          context_badges: [],
          citations: [],
          latency_ms: 0,
          thinking_text: collectedThinking || null,
          thinking_steps: collectedSteps,
        };

        if (resolvedResp.session_id) {
          setActiveSessionId(resolvedResp.session_id);
        }

        const assistantMessage: ChatMessage = {
          id:
            resolvedResp.message_id ||
            `a-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
          role: 'assistant',
          content: resolvedResp.answer_markdown || collectedAnswer,
          action,
          contextTitle: resolvedResp.context_title || activeTarget.displayTitle,
          response: {
            ...resolvedResp,
            thinking_text: resolvedResp.thinking_text || collectedThinking || null,
            thinking_steps:
              resolvedResp.thinking_steps && resolvedResp.thinking_steps.length > 0
                ? resolvedResp.thinking_steps
                : collectedSteps,
          },
          createdAt: Date.now(),
        };
        setMessages((prev) => [...prev, assistantMessage]);

        // Refresh sessions list & notify parent (fire-and-forget)
        loadSessions();
        onChatCompleted?.();
        api
          .recordActivity({
            kind: 'ai',
            action: `assistant_${action}`,
            title: `${activeTarget.displayTitle} — ${displayUserText.slice(0, 48)}`,
            query_text: displayUserText.slice(0, 120),
            target_kind: activeTarget.target_kind,
            law_path: activeTarget.law_path,
            file: activeTarget.file,
            case_id: activeTarget.case_id,
            metadata: { thinking_mode: thinkingMode },
          })
          .catch(() => {});
      } catch (err) {
        if (err instanceof DOMException && err.name === 'AbortError') {
          if (collectedAnswer.trim()) {
            setMessages((prev) => [
              ...prev,
              {
                id: `a-stopped-${Date.now()}`,
                role: 'assistant',
                content: `${collectedAnswer}\n\n*(ユーザーにより生成を中断しました)*`,
                action,
                contextTitle: activeTarget.displayTitle,
                response: {
                  answer_markdown: collectedAnswer,
                  provider_used: status?.active_provider || 'local',
                  model_used: status?.active_model || '',
                  action,
                  context_title: activeTarget.displayTitle,
                  context_badges: [],
                  citations: [],
                  latency_ms: 0,
                  thinking_text: collectedThinking || null,
                  thinking_steps: collectedSteps,
                },
                createdAt: Date.now(),
              },
            ]);
          }
        } else {
          const msg =
            err instanceof Error ? err.message : 'AI アシスタントへの問い合わせに失敗しました';
          setMessages((prev) => [
            ...prev,
            {
              id: `e-${Date.now()}`,
              role: 'assistant',
              content: '',
              error: msg,
              createdAt: Date.now(),
            },
          ]);
        }
      } finally {
        streamAbortRef.current = null;
        setSending(false);
        setStreamSteps([]);
        setStreamThinking('');
        setStreamAnswer('');
      }
    },
    [
      activeTarget,
      messages,
      sending,
      activeSessionId,
      activeProjectId,
      thinkingMode,
      status?.active_provider,
      status?.active_model,
      loadSessions,
      onChatCompleted,
    ]
  );

  // Handle external triggers (e.g. "AI で全文英訳" button inside BilingualCompareView)
  useEffect(() => {
    if (
      !pendingTrigger ||
      pendingTrigger.nonce <= lastHandledTriggerRef.current ||
      !activeTarget ||
      sending
    ) {
      return;
    }
    lastHandledTriggerRef.current = pendingTrigger.nonce;
    runChat(
      pendingTrigger.action,
      '',
      pendingTrigger.label ||
        (pendingTrigger.action === 'translate_en' ? '英訳・英語解説' : pendingTrigger.action)
    );
  }, [pendingTrigger, activeTarget, sending, runChat]);

  const handleCopyContextPrompt = async () => {
    if (!activeTarget || copyingPrompt) return;
    setCopyingPrompt(true);
    try {
      const res = await api.getAssistantContextPrompt({
        target_kind: activeTarget.target_kind,
        law_path: activeTarget.law_path,
        file: activeTarget.file,
        case_id: activeTarget.case_id,
        as_of_date: activeTarget.as_of_date,
      });
      await copyTextToClipboard(res.prompt_text);
      setCopiedPromptChars(res.char_count || res.prompt_text.length);
      window.setTimeout(() => setCopiedPromptChars(null), 2200);
    } catch {
      // ignore clipboard / fetch error
    } finally {
      setCopyingPrompt(false);
    }
  };

  const handleCopyMessage = async (msgId: string, markdown: string) => {
    const ok = await copyTextToClipboard(markdown);
    if (ok) {
      setCopiedMessageId(msgId);
      window.setTimeout(() => {
        setCopiedMessageId((cur) => (cur === msgId ? null : cur));
      }, 1800);
    }
  };

  const handleProviderChange = (next: AssistantProvider) => {
    formInitializedRef.current = true;
    setCfgProvider(next);
    setCfgError(null);
    setCfgSaved(false);
    setTestResult(null);
    const meta = PROVIDER_OPTIONS.find((p) => p.id === next);
    if (!meta) return;
    if (next === 'ollama') {
      setCfgModel(status?.ollama_models?.[0] || meta.defaultModel);
      setCfgBaseUrl(meta.defaultBaseUrl);
    } else {
      const liveFirst = liveModelsByProvider[next]?.[0];
      setCfgModel(liveFirst || meta.defaultModel);
      setCfgBaseUrl(meta.defaultBaseUrl);
    }
  };

  const buildConfigPayload = (overrideApiKey?: string | null) => ({
    provider: cfgProvider,
    model: cfgModel.trim(),
    base_url: cfgBaseUrl.trim(),
    api_key:
      overrideApiKey !== undefined
        ? overrideApiKey
        : cfgApiKey.trim()
          ? cfgApiKey.trim()
          : null,
    temperature: Number.isFinite(cfgTemperature)
      ? Math.max(0, Math.min(2, cfgTemperature))
      : 0.2,
    thinking_mode: thinkingMode,
  });

  const handleTestConfig = async () => {
    setCfgTesting(true);
    setCfgError(null);
    setTestResult(null);
    try {
      const res = await api.testAssistantConfig(buildConfigPayload());
      setTestResult(res);
      if (res.ok && res.available_models.length > 0) {
        setLiveModelsByProvider((prev) => ({
          ...prev,
          [cfgProvider]: res.available_models,
        }));
        if (!cfgModel.trim() || !res.available_models.includes(cfgModel.trim())) {
          setCfgModel(res.available_models[0]);
        }
      }
    } catch (err) {
      setCfgError(err instanceof Error ? err.message : '接続テストに失敗しました');
    } finally {
      setCfgTesting(false);
    }
  };

  const handleClearApiKey = async () => {
    setCfgSaving(true);
    setCfgError(null);
    setTestResult(null);
    try {
      const updated = await api.updateAssistantConfig(buildConfigPayload(''));
      setStatus(updated);
      setCfgApiKey('');
    } catch (err) {
      setCfgError(err instanceof Error ? err.message : 'キーの削除に失敗しました');
    } finally {
      setCfgSaving(false);
    }
  };

  const handleSaveConfig = async () => {
    setCfgSaving(true);
    setCfgError(null);
    setCfgSaved(false);
    setTestResult(null);
    try {
      const payload = buildConfigPayload();
      const updated = await api.updateAssistantConfig(payload);
      setStatus(updated);
      setCfgApiKey('');
      setCfgSaved(true);
      window.setTimeout(() => setCfgSaved(false), 2500);

      // Immediately verify live provider connectivity & fetch real available models
      if (cfgProvider !== 'local') {
        try {
          const check = await api.testAssistantConfig({
            ...payload,
            api_key: null,
          });
          setTestResult(check);
          if (check.ok && check.available_models.length > 0) {
            setLiveModelsByProvider((prev) => ({
              ...prev,
              [cfgProvider]: check.available_models,
            }));
          }
        } catch {
          // keep saved state even if probe fails transiently
        }
      }
    } catch (err) {
      setCfgError(err instanceof Error ? err.message : '設定の保存に失敗しました');
    } finally {
      setCfgSaving(false);
    }
  };

  const handleOpenCitation = (cit: AssistantCitation, openToSide = false) => {
    if (cit.kind === 'case' && cit.case_id) {
      onOpenLocation({ kind: 'case', caseId: cit.case_id }, openToSide);
    } else if (cit.kind === 'article' && cit.law_path && cit.file) {
      onOpenLocation(
        {
          kind: 'article',
          lawPath: cit.law_path,
          file: cit.file,
          mode: 'code',
        },
        openToSide
      );
    }
  };

  const selectedProviderMeta =
    PROVIDER_OPTIONS.find((p) => p.id === cfgProvider) || PROVIDER_OPTIONS[0];
  const activeProviderLabel = getProviderShortLabel(status?.active_provider || 'local');
  const providerHasKey = Boolean(
    status?.configured_providers?.includes(cfgProvider) ||
      status?.env_providers_detected?.includes(cfgProvider) ||
      (status?.active_provider === cfgProvider && status?.has_api_key)
  );
  const providerKeyHint = status?.api_key_hints?.[cfgProvider] || '';
  const fetchedLiveModels = liveModelsByProvider[cfgProvider] || [];

  return (
    <aside
      style={{
        width: `${width}px`,
        backgroundColor: 'var(--bg-surface)',
        borderColor: 'var(--border-default)',
      }}
      className="shrink-0 h-full flex flex-col border-l min-w-0"
      data-testid="assistant-panel"
    >
      {/* Panel Header (h-9 aligned with InspectorPanel) */}
      <div
        className="h-9 px-2 border-b flex items-center justify-between gap-1 shrink-0 select-none"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="flex items-center gap-1.5 min-w-0">
          <Sparkles className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-ai)' }} />
          <span
            className="text-xs font-semibold tracking-tight whitespace-nowrap shrink-0"
            style={{ color: 'var(--text-primary)' }}
          >
            AI RAG
          </span>
          <span
            className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded-full border text-[10px] font-medium whitespace-nowrap shrink-0"
            style={{
              backgroundColor: 'var(--accent-ai-bg)',
              borderColor: 'var(--accent-ai-border)',
              color: 'var(--accent-ai)',
            }}
            title={
              status?.active_model
                ? `${activeProviderLabel} (${status.active_model})`
                : activeProviderLabel
            }
          >
            <span
              className="w-1.5 h-1.5 rounded-full shrink-0"
              style={{
                backgroundColor:
                  status?.active_provider === 'local'
                    ? 'var(--diff-add-text)'
                    : 'var(--accent-ai)',
              }}
            />
            <span className="whitespace-nowrap">{activeProviderLabel}</span>
          </span>
        </div>

        <div className="flex items-center gap-0.5 shrink-0">
          <button
            type="button"
            onClick={() => {
              setHistoryOpen((v) => !v);
              setConfigOpen(false);
            }}
            aria-expanded={historyOpen}
            data-testid="ai-history-toggle"
            title="チャット履歴を表示"
            className="h-6 px-1.5 rounded text-[11px] flex items-center gap-1 transition-colors cursor-pointer"
            style={{
              backgroundColor: historyOpen ? 'var(--bg-active)' : 'transparent',
              color: historyOpen ? 'var(--text-primary)' : 'var(--text-secondary)',
            }}
          >
            <History className="w-3.5 h-3.5" />
            <span className="hidden sm:inline">履歴</span>
            {sessions.filter((s) => !s.archived).length > 0 && (
              <span
                className="font-mono-ide text-[9.5px] px-1 rounded"
                style={{
                  backgroundColor: 'var(--bg-hover)',
                  color: 'var(--text-secondary)',
                }}
              >
                {sessions.filter((s) => !s.archived).length}
              </span>
            )}
          </button>

          <button
            type="button"
            onClick={handleNewChat}
            disabled={sending}
            data-testid="ai-new-chat-btn"
            title="新しいチャットを開始"
            className="h-6 px-1.5 rounded text-[11px] flex items-center gap-0.5 transition-colors cursor-pointer disabled:opacity-45"
            style={{ color: 'var(--text-secondary)' }}
          >
            <Plus className="w-3.5 h-3.5" />
          </button>

          <button
            type="button"
            onClick={() => {
              setConfigOpen((v) => !v);
              setHistoryOpen(false);
            }}
            aria-expanded={configOpen}
            data-testid="ai-config-toggle"
            title="AI エンジン・LLM プロバイダ設定"
            className="h-6 px-1.5 rounded text-[11px] flex items-center gap-1 transition-colors cursor-pointer"
            style={{
              backgroundColor: configOpen ? 'var(--bg-active)' : 'transparent',
              color: configOpen ? 'var(--text-primary)' : 'var(--text-secondary)',
            }}
          >
            <Settings className="w-3.5 h-3.5" />
            <span className="hidden sm:inline">設定</span>
            {configOpen ? (
              <ChevronUp className="w-3 h-3 opacity-70" />
            ) : (
              <ChevronDown className="w-3 h-3 opacity-70" />
            )}
          </button>

          {onSwitchToInspector && (
            <button
              type="button"
              onClick={onSwitchToInspector}
              title="右インスペクタ（参照・履歴・判例）へ切替"
              className="p-1 rounded hover:opacity-80 cursor-pointer"
              style={{ color: 'var(--text-muted)' }}
            >
              <PanelRight className="w-3.5 h-3.5" />
            </button>
          )}

          <button
            type="button"
            onClick={onClose}
            title="AI アシスタントを閉じる (⌘I)"
            className="p-1 rounded hover:opacity-80 cursor-pointer"
            style={{ color: 'var(--text-muted)' }}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Collapsible Chat Sessions History Drawer */}
      {historyOpen && (
        <ChatSessionsDrawer
          sessions={sessions}
          loading={sessionsLoading}
          activeSessionId={activeSessionId}
          activeProjectName={activeProjectName}
          filterByProject={filterSessionsByProject}
          onToggleFilterByProject={() => setFilterSessionsByProject((v) => !v)}
          showArchived={showArchivedSessions}
          onChangeShowArchived={setShowArchivedSessions}
          onSelectSession={handleSelectSession}
          onNewChat={handleNewChat}
          onRenameSession={handleRenameSession}
          onPinSession={handlePinSession}
          onArchiveSession={handleArchiveSession}
          onDeleteSession={handleDeleteSession}
        />
      )}

      {/* Collapsible Provider Config Drawer */}
      {configOpen && (
        <div
          className="px-3 py-2.5 border-b space-y-2.5 text-xs shrink-0"
          style={{
            backgroundColor: 'var(--bg-elevated)',
            borderColor: 'var(--border-default)',
          }}
        >
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <span className="text-[11px] font-semibold" style={{ color: 'var(--text-primary)' }}>
              推論プロバイダ設定
            </span>
            <div className="flex items-center gap-1.5 flex-wrap">
              {status?.persisted && (
                <span
                  className="text-[10px] px-1.5 py-0.5 rounded inline-flex items-center gap-1"
                  style={{
                    backgroundColor: 'var(--diff-add-bg)',
                    color: 'var(--diff-add-text)',
                  }}
                  title="PostgreSQL に AES-256-GCM で暗号化保存済み"
                >
                  <Database className="w-2.5 h-2.5" />
                  <span>DB永続保存済 — 次回以降も自動適用</span>
                </span>
              )}
              {status?.ollama_available && (
                <span
                  className="text-[10px] px-1.5 py-0.5 rounded font-mono-ide"
                  style={{
                    backgroundColor: 'var(--diff-add-bg)',
                    color: 'var(--diff-add-text)',
                  }}
                >
                  Ollama 検出 ({status.ollama_models.length})
                </span>
              )}
            </div>
          </div>

          {/* Provider Select */}
          <div className="space-y-1">
            <label
              className="block text-[10.5px] font-medium"
              style={{ color: 'var(--text-muted)' }}
            >
              エンジン
            </label>
            <select
              value={cfgProvider}
              onChange={(e) => handleProviderChange(e.target.value as AssistantProvider)}
              className="w-full h-7 px-2 rounded border text-xs outline-none cursor-pointer"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            >
              {PROVIDER_OPTIONS.map((opt) => (
                <option key={opt.id} value={opt.id}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>

          {/* Model Field (for non-local providers) */}
          {cfgProvider !== 'local' && (
            <div className="space-y-1">
              <div className="flex items-center justify-between">
                <label
                  className="text-[10.5px] font-medium"
                  style={{ color: 'var(--text-muted)' }}
                >
                  モデル名
                </label>
                {cfgProvider === 'ollama' && !status?.ollama_available && (
                  <span className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
                    localhost:11434 未検出
                  </span>
                )}
              </div>
              <input
                type="text"
                value={cfgModel}
                onChange={(e) => setCfgModel(e.target.value)}
                placeholder={selectedProviderMeta.modelPlaceholder}
                className="w-full h-7 px-2 rounded border text-xs font-mono-ide outline-none"
                style={{
                  backgroundColor: 'var(--bg-input)',
                  borderColor: 'var(--border-default)',
                  color: 'var(--text-primary)',
                }}
              />
              {/* Selectable Model Preset Chips (live account models -> detected Ollama -> curated presets) */}
              {fetchedLiveModels.length > 0 ? (
                <div className="space-y-1 pt-0.5">
                  <div className="text-[9.5px]" style={{ color: 'var(--diff-add-text)' }}>
                    アカウントで利用可能なモデル（クリックで選択）
                  </div>
                  <div className="flex flex-wrap gap-1 max-h-24 overflow-y-auto">
                    {fetchedLiveModels.slice(0, 12).map((m) => (
                      <button
                        key={m}
                        type="button"
                        onClick={() => setCfgModel(m)}
                        className="px-1.5 py-0.5 rounded border text-[10px] font-mono-ide cursor-pointer transition-colors"
                        style={{
                          backgroundColor:
                            cfgModel === m ? 'var(--accent-ai-bg)' : 'var(--bg-canvas)',
                          borderColor:
                            cfgModel === m ? 'var(--accent-ai-border)' : 'var(--border-default)',
                          color: cfgModel === m ? 'var(--accent-ai)' : 'var(--text-secondary)',
                        }}
                      >
                        {m}
                      </button>
                    ))}
                  </div>
                </div>
              ) : cfgProvider === 'ollama' && status && status.ollama_models.length > 0 ? (
                <div className="flex flex-wrap gap-1 pt-0.5">
                  {status.ollama_models.slice(0, 8).map((m) => (
                    <button
                      key={m}
                      type="button"
                      onClick={() => setCfgModel(m)}
                      className="px-1.5 py-0.5 rounded border text-[10px] font-mono-ide cursor-pointer transition-colors"
                      style={{
                        backgroundColor:
                          cfgModel === m ? 'var(--accent-ai-bg)' : 'var(--bg-canvas)',
                        borderColor:
                          cfgModel === m ? 'var(--accent-ai-border)' : 'var(--border-default)',
                        color: cfgModel === m ? 'var(--accent-ai)' : 'var(--text-secondary)',
                      }}
                    >
                      {m}
                    </button>
                  ))}
                </div>
              ) : selectedProviderMeta.presetModels.length > 0 ? (
                <div className="flex flex-wrap gap-1 pt-0.5">
                  {selectedProviderMeta.presetModels.map((preset) => {
                    const active = cfgModel === preset.id;
                    return (
                      <button
                        key={preset.id}
                        type="button"
                        onClick={() => setCfgModel(preset.id)}
                        className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded border text-[10px] cursor-pointer transition-colors"
                        style={{
                          backgroundColor: active ? 'var(--accent-ai-bg)' : 'var(--bg-canvas)',
                          borderColor: active ? 'var(--accent-ai-border)' : 'var(--border-default)',
                          color: active ? 'var(--accent-ai)' : 'var(--text-secondary)',
                        }}
                      >
                        <span className="font-mono-ide">{preset.id}</span>
                        <span
                          className="text-[9px] opacity-75"
                          style={{ color: active ? 'var(--accent-ai)' : 'var(--text-muted)' }}
                        >
                          {preset.tag}
                        </span>
                      </button>
                    );
                  })}
                </div>
              ) : null}
            </div>
          )}

          {/* Base URL Field (ollama / openai_compat) */}
          {selectedProviderMeta.needsBaseUrl && (
            <div className="space-y-1">
              <label
                className="block text-[10.5px] font-medium"
                style={{ color: 'var(--text-muted)' }}
              >
                Base URL
              </label>
              <input
                type="url"
                value={cfgBaseUrl}
                onChange={(e) => setCfgBaseUrl(e.target.value)}
                placeholder={selectedProviderMeta.defaultBaseUrl}
                className="w-full h-7 px-2 rounded border text-xs font-mono-ide outline-none"
                style={{
                  backgroundColor: 'var(--bg-input)',
                  borderColor: 'var(--border-default)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>
          )}

          {/* API Key Field (per-provider status, show/hide toggle, clear button) */}
          {selectedProviderMeta.needsKey && (
            <div className="space-y-1">
              <div className="flex items-center justify-between gap-1.5">
                <label
                  className="text-[10.5px] font-medium"
                  style={{ color: 'var(--text-muted)' }}
                >
                  API キー
                </label>
                {providerHasKey && (
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span
                      className="text-[10px] font-medium font-mono-ide truncate"
                      style={{ color: 'var(--diff-add-text)' }}
                      title="PostgreSQL に AES-256-GCM で暗号化永続保存済み"
                    >
                      DB暗号化保存済 {providerKeyHint ? `(${providerKeyHint})` : ''}
                    </span>
                    <button
                      type="button"
                      onClick={handleClearApiKey}
                      disabled={cfgSaving}
                      className="text-[10px] underline cursor-pointer hover:opacity-80 shrink-0"
                      style={{ color: 'var(--text-muted)' }}
                      title="保存済み API キーを削除"
                    >
                      削除
                    </button>
                  </div>
                )}
              </div>
              <div className="relative">
                <input
                  type={showApiKey ? 'text' : 'password'}
                  value={cfgApiKey}
                  onChange={(e) => {
                    formInitializedRef.current = true;
                    setCfgApiKey(e.target.value);
                  }}
                  autoComplete="off"
                  spellCheck={false}
                  placeholder={
                    providerHasKey
                      ? '変更する場合のみ新しいキーを入力'
                      : cfgProvider === 'anthropic'
                        ? 'sk-ant-api03-... を入力'
                        : 'API キーを入力（AES-256-GCM で暗号化して DB 保存）'
                  }
                  className="w-full h-7 pl-2 pr-7 rounded border text-xs font-mono-ide outline-none"
                  style={{
                    backgroundColor: 'var(--bg-input)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-primary)',
                  }}
                />
                <button
                  type="button"
                  onClick={() => setShowApiKey((v) => !v)}
                  className="absolute right-1.5 top-1/2 -translate-y-1/2 p-0.5 rounded hover:opacity-80 cursor-pointer"
                  style={{ color: 'var(--text-muted)' }}
                  title={showApiKey ? 'キーを隠す' : 'キーを表示'}
                >
                  {showApiKey ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
                </button>
              </div>
            </div>
          )}

          {/* Save & Test Row */}
          <div className="flex items-center justify-between gap-1.5 pt-0.5">
            <div className="flex items-center gap-1.5 text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
              <span>温度</span>
              <input
                type="number"
                step="0.1"
                min="0"
                max={cfgProvider === 'anthropic' ? '1.0' : '1.5'}
                value={cfgTemperature}
                onChange={(e) => setCfgTemperature(parseFloat(e.target.value) || 0)}
                className="w-14 h-6 px-1.5 rounded border text-[11px] font-mono-ide outline-none"
                style={{
                  backgroundColor: 'var(--bg-input)',
                  borderColor: 'var(--border-default)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>

            <div className="flex items-center gap-1.5">
              {cfgProvider !== 'local' && (
                <button
                  type="button"
                  onClick={handleTestConfig}
                  disabled={cfgTesting || cfgSaving}
                  className="h-7 px-2 rounded-md border text-[11px] font-medium flex items-center gap-1 cursor-pointer transition-colors disabled:opacity-60"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-primary)',
                  }}
                  title="API キーの接続テストと利用可能モデル一覧の取得"
                >
                  {cfgTesting ? (
                    <Loader2 className="w-3 h-3 animate-spin" />
                  ) : (
                    <PlugZap className="w-3 h-3" style={{ color: 'var(--accent-ai)' }} />
                  )}
                  <span>接続テスト</span>
                </button>
              )}

              <button
                type="button"
                onClick={handleSaveConfig}
                disabled={cfgSaving || cfgTesting}
                className="h-7 px-3 rounded-md text-xs font-semibold flex items-center gap-1.5 cursor-pointer transition-opacity disabled:opacity-60"
                style={{
                  backgroundColor: cfgSaved ? 'var(--diff-add-text)' : 'var(--accent-ai)',
                  color: '#ffffff',
                }}
              >
                {cfgSaving ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : cfgSaved ? (
                  <Check className="w-3.5 h-3.5" />
                ) : null}
                <span>{cfgSaved ? '保存済み' : '保存'}</span>
              </button>
            </div>
          </div>

          {testResult && (
            <div
              className="px-2 py-1.5 rounded border text-[11px] flex items-start gap-1.5 leading-relaxed"
              style={{
                backgroundColor: testResult.ok ? 'var(--diff-add-bg)' : 'var(--diff-del-bg)',
                borderColor: testResult.ok
                  ? 'color-mix(in srgb, var(--diff-add-text) 45%, transparent)'
                  : 'color-mix(in srgb, var(--diff-del-text) 45%, transparent)',
                color: testResult.ok ? 'var(--diff-add-text)' : 'var(--diff-del-text)',
              }}
            >
              {testResult.ok ? (
                <Check className="w-3.5 h-3.5 shrink-0 mt-0.5" />
              ) : (
                <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
              )}
              <span className="break-all">{testResult.message}</span>
            </div>
          )}

          {cfgError && (
            <div
              className="px-2 py-1.5 rounded border text-[11px] flex items-start gap-1.5"
              style={{
                backgroundColor: 'var(--diff-del-bg)',
                borderColor: 'color-mix(in srgb, var(--diff-del-text) 45%, transparent)',
                color: 'var(--diff-del-text)',
              }}
            >
              <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
              <span>{cfgError}</span>
            </div>
          )}
        </div>
      )}

      {/* Live Active Context Strip */}
      <div
        className="px-2.5 py-2 border-b space-y-1.5 shrink-0"
        style={{
          backgroundColor: 'var(--bg-canvas)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5 min-w-0">
            <span
              className="text-[10px] px-1.5 py-0.5 rounded font-semibold shrink-0"
              style={{
                backgroundColor: isCaseActive ? 'var(--accent-case-bg)' : 'var(--accent-ref-bg)',
                color: isCaseActive ? 'var(--accent-case)' : 'var(--accent-ref)',
              }}
            >
              現在の文脈
            </span>
            {activeTarget ? (
              <span
                className="text-[11.5px] font-semibold truncate flex items-center gap-1"
                style={{ color: 'var(--text-primary)' }}
                title={activeTarget.displayTitle}
              >
                {isCaseActive ? (
                  <Landmark
                    className="w-3 h-3 shrink-0"
                    style={{ color: 'var(--accent-case)' }}
                  />
                ) : (
                  <Scale className="w-3 h-3 shrink-0" style={{ color: 'var(--accent-ref)' }} />
                )}
                <span className="truncate">{activeTarget.displayTitle}</span>
              </span>
            ) : (
              <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                条文または判例を開いてください
              </span>
            )}
          </div>

          {activeTarget && (
            <button
              type="button"
              onClick={handleCopyContextPrompt}
              disabled={copyingPrompt}
              title="現在の一次法源（条文・定義・判例・未施行改正）をまとめた RAG プロンプトをコピー"
              className="h-6 px-2 rounded border text-[10.5px] font-medium flex items-center gap-1 shrink-0 cursor-pointer transition-colors"
              style={{
                backgroundColor: copiedPromptChars
                  ? 'var(--diff-add-bg)'
                  : 'var(--bg-surface)',
                borderColor: copiedPromptChars
                  ? 'color-mix(in srgb, var(--diff-add-text) 50%, transparent)'
                  : 'var(--border-default)',
                color: copiedPromptChars ? 'var(--diff-add-text)' : 'var(--text-secondary)',
              }}
            >
              {copyingPrompt ? (
                <Loader2 className="w-3 h-3 animate-spin" />
              ) : copiedPromptChars ? (
                <Check className="w-3 h-3" />
              ) : (
                <Copy className="w-3 h-3" />
              )}
              <span className="whitespace-nowrap">
                {copiedPromptChars
                  ? `コピー済 (${copiedPromptChars.toLocaleString()})`
                  : '文脈プロンプトコピー'}
              </span>
            </button>
          )}
        </div>

        {/* Context metadata micro-pills + Quick Actions Strip */}
        {activeTarget && (
          <div className="flex items-center gap-1 flex-wrap">
            {activeTarget.as_of_date && (
              <span
                className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-mono-ide"
                style={{
                  backgroundColor: 'var(--accent-timetravel-bg)',
                  color: 'var(--accent-timetravel)',
                }}
              >
                <Clock className="w-2.5 h-2.5" />
                <span>{activeTarget.as_of_date} 時点</span>
              </span>
            )}
            {activeTarget.hasMishiko && (
              <span
                className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px]"
                style={{
                  backgroundColor: 'var(--accent-mishiko-bg)',
                  color: 'var(--accent-mishiko)',
                }}
              >
                <Sparkles className="w-2.5 h-2.5" />
                <span>未施行改正あり</span>
              </span>
            )}
            {messages.length > 0 &&
              quickActions.map((qa) => {
                const Icon = qa.icon;
                return (
                  <button
                    key={qa.action}
                    type="button"
                    disabled={sending}
                    onClick={() => runChat(qa.action, '', qa.label)}
                    className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border text-[10.5px] font-medium cursor-pointer transition-colors disabled:opacity-50"
                    style={{
                      backgroundColor: 'var(--bg-surface)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    <Icon className="w-3 h-3" />
                    <span>{qa.label}</span>
                  </button>
                );
              })}
          </div>
        )}
      </div>

      {/* Conversation Feed */}
      <div ref={scrollRef} className="flex-1 min-h-0 overflow-y-auto p-3 space-y-3">
        {messages.length === 0 ? (
          <div className="py-3 space-y-3">
            <div className="space-y-1">
              <div
                className="text-xs font-semibold flex items-center gap-1.5"
                style={{ color: 'var(--text-primary)' }}
              >
                <Sparkles className="w-3.5 h-3.5" style={{ color: 'var(--accent-ai)' }} />
                <span>一次法源グラウンデッド AI 分析</span>
              </div>
              <p className="text-[11.5px] leading-relaxed" style={{ color: 'var(--text-muted)' }}>
                現在開いている{isCaseActive ? '裁判例・引用条文・改正履歴' : '条文・定義語・準用・未施行改正・関連判例'}
                を自動注入して構造的に解説します。API キー不要で即座に動作します。
              </p>
            </div>

            {activeTarget ? (
              <>
                {/* Prominent Context-Aware Quick Action Cards */}
                <div className="space-y-1.5">
                  <div
                    className="text-[10.5px] font-semibold uppercase tracking-wide"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    クイック分析アクション
                  </div>
                  {quickActions.map((qa) => {
                    const Icon = qa.icon;
                    return (
                      <button
                        key={qa.action}
                        type="button"
                        disabled={sending}
                        onClick={() => runChat(qa.action, '', qa.label)}
                        className="w-full text-left p-2.5 rounded-lg border transition-colors cursor-pointer group hover:border-violet-400/60"
                        style={{
                          backgroundColor: 'var(--bg-elevated)',
                          borderColor: 'var(--border-default)',
                        }}
                      >
                        <div className="flex items-center justify-between gap-2">
                          <span
                            className="text-xs font-semibold flex items-center gap-1.5"
                            style={{ color: 'var(--text-primary)' }}
                          >
                            <Icon className="w-3.5 h-3.5 shrink-0" />
                            <span>{qa.label}</span>
                          </span>
                          <span
                            className="text-[10px] font-mono-ide px-1.5 py-0.5 rounded"
                            style={{
                              backgroundColor: 'var(--accent-ai-bg)',
                              color: 'var(--accent-ai)',
                            }}
                          >
                            実行
                          </span>
                        </div>
                        <p
                          className="text-[11px] mt-1 leading-snug"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {qa.desc}
                        </p>
                      </button>
                    );
                  })}
                </div>

                {/* Sample Free-Form Prompts */}
                <div className="space-y-1.5 pt-1">
                  <div
                    className="text-[10.5px] font-medium"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    質問例（クリックで送信）
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {(isCaseActive
                      ? [
                          'この判決の結論と実務上の意義は？',
                          '引用条文でその後改正された箇所は？',
                        ]
                      : [
                          'ただし書・例外規定のポイントは？',
                          '関連する最高裁判例の傾向を教えて',
                        ]
                    ).map((q) => (
                      <button
                        key={q}
                        type="button"
                        disabled={sending}
                        onClick={() => runChat('custom', q)}
                        className="text-left px-2.5 py-1 rounded-md border text-[11px] cursor-pointer transition-colors"
                        style={{
                          backgroundColor: 'var(--bg-canvas)',
                          borderColor: 'var(--border-default)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        {q}
                      </button>
                    ))}
                  </div>
                </div>
              </>
            ) : (
              <div
                className="p-4 rounded-lg border text-center text-xs"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-muted)',
                }}
              >
                エディタで条文または判例を開くと、ここに文脈連動アクションが表示されます。
              </div>
            )}
          </div>
        ) : (
          messages.map((msg) => {
            if (msg.role === 'user') {
              return (
                <div key={msg.id} className="flex justify-end">
                  <div
                    className="max-w-[92%] rounded-xl rounded-tr-sm px-3 py-2 border text-xs space-y-1"
                    style={{
                      backgroundColor: 'var(--accent-ai-bg)',
                      borderColor: 'var(--accent-ai-border)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    {msg.contextTitle && (
                      <div
                        className="text-[10px] font-mono-ide truncate opacity-80"
                        style={{ color: 'var(--accent-ai)' }}
                      >
                        {msg.contextTitle}
                      </div>
                    )}
                    <div className="whitespace-pre-wrap break-words font-medium">
                      {msg.content}
                    </div>
                  </div>
                </div>
              );
            }

            if (msg.error) {
              return (
                <div
                  key={msg.id}
                  className="rounded-lg border p-2.5 text-xs flex items-start gap-2"
                  style={{
                    backgroundColor: 'var(--diff-del-bg)',
                    borderColor: 'color-mix(in srgb, var(--diff-del-text) 45%, transparent)',
                    color: 'var(--diff-del-text)',
                  }}
                >
                  <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" />
                  <div className="min-w-0 break-words">{msg.error}</div>
                </div>
              );
            }

            const resp = msg.response;
            const citations = resp?.citations || [];
            const badges = resp?.context_badges || [];
            const MAX_COLLAPSED_CITATIONS = 5;
            const isCitationsExpanded = Boolean(expandedCitations[msg.id]);
            const visibleCitations = isCitationsExpanded
              ? citations
              : citations.slice(0, MAX_COLLAPSED_CITATIONS);
            const hiddenCitationsCount = Math.max(0, citations.length - visibleCitations.length);

            return (
              <div
                key={msg.id}
                data-msg-id={msg.id}
                className="rounded-xl rounded-tl-sm border p-3 space-y-2.5"
                style={{
                  backgroundColor: 'var(--bg-elevated)',
                  borderColor: 'var(--border-default)',
                }}
              >
                {/* Context Badges */}
                {badges.length > 0 && (
                  <div className="flex items-center gap-1 flex-wrap">
                    {badges.map((b, idx) => (
                      <span
                        key={`${msg.id}-badge-${idx}`}
                        className="px-1.5 py-0.5 rounded text-[10px] font-mono-ide"
                        style={{
                          backgroundColor: 'var(--bg-canvas)',
                          color: 'var(--text-secondary)',
                          border: '1px solid var(--border-subtle)',
                        }}
                      >
                        {b}
                      </span>
                    ))}
                  </div>
                )}

                {/* Fallback Notice Banner */}
                {resp?.fallback_notice && (
                  <div
                    className="px-2.5 py-1.5 rounded-md border text-[11px] flex items-start gap-1.5"
                    style={{
                      backgroundColor: 'var(--note-amber-bg)',
                      borderColor: 'var(--note-amber-border)',
                      color: 'var(--note-amber)',
                    }}
                  >
                    <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                    <span className="break-words">{resp.fallback_notice}</span>
                  </div>
                )}

                {/* Collapsible Thinking Process & Search Steps Accordion */}
                {((resp?.thinking_steps && resp.thinking_steps.length > 0) ||
                  resp?.thinking_text) && (
                  <ThinkingTraceAccordion
                    steps={resp?.thinking_steps || []}
                    thinkingText={resp?.thinking_text}
                  />
                )}

                {/* Rendered Safe Markdown */}
                <SafeMarkdown markdown={msg.content} />

                {/* Clickable Citations */}
                {citations.length > 0 && (
                  <div
                    className="pt-2 border-t space-y-1.5"
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span
                        className="text-[10px] font-semibold uppercase tracking-wide"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        参照ソース（{citations.length}件・クリックでジャンプ）
                      </span>
                      {citations.length > MAX_COLLAPSED_CITATIONS && (
                        <button
                          type="button"
                          onClick={() =>
                            setExpandedCitations((prev) => ({
                              ...prev,
                              [msg.id]: !prev[msg.id],
                            }))
                          }
                          className="text-[10.5px] font-medium cursor-pointer hover:underline shrink-0"
                          style={{ color: 'var(--accent-ai)' }}
                        >
                          {isCitationsExpanded
                            ? '折りたたむ'
                            : `他 ${hiddenCitationsCount} 件を表示`}
                        </button>
                      )}
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {visibleCitations.map((cit, cIdx) => {
                        const isCaseCit = cit.kind === 'case';
                        const canJump = isCaseCit
                          ? Boolean(cit.case_id)
                          : Boolean(cit.law_path && cit.file);

                        return (
                          <div
                            key={`${msg.id}-cit-${cIdx}`}
                            className="inline-flex items-center rounded-md border overflow-hidden max-w-full"
                            style={{
                              backgroundColor: isCaseCit
                                ? 'var(--accent-case-bg)'
                                : 'var(--accent-ref-bg)',
                              borderColor: isCaseCit
                                ? 'var(--accent-case-border)'
                                : 'color-mix(in srgb, var(--accent-ref) 38%, transparent)',
                            }}
                          >
                            <button
                              type="button"
                              disabled={!canJump}
                              onClick={() => handleOpenCitation(cit, false)}
                              className="px-2 py-1 text-[11px] font-medium flex items-center gap-1 min-w-0 cursor-pointer hover:opacity-85 disabled:cursor-default"
                              style={{
                                color: isCaseCit ? 'var(--accent-case)' : 'var(--accent-ref)',
                              }}
                              title={cit.label}
                            >
                              {isCaseCit ? (
                                <Landmark className="w-3 h-3 shrink-0" />
                              ) : (
                                <Scale className="w-3 h-3 shrink-0" />
                              )}
                              <span className="truncate max-w-[200px]">{cit.label}</span>
                              {cit.badge && (
                                <span
                                  className="text-[9.5px] px-1 rounded font-mono-ide shrink-0"
                                  style={{
                                    backgroundColor: 'var(--bg-canvas)',
                                    color: 'var(--text-secondary)',
                                  }}
                                >
                                  {cit.badge}
                                </span>
                              )}
                            </button>
                            {canJump && (
                              <button
                                type="button"
                                onClick={() => handleOpenCitation(cit, true)}
                                title="分割エディタで横に開く"
                                className="px-1.5 py-1 border-l cursor-pointer hover:opacity-80 shrink-0"
                                style={{
                                  borderColor: isCaseCit
                                    ? 'var(--accent-case-border)'
                                    : 'color-mix(in srgb, var(--accent-ref) 30%, transparent)',
                                  color: isCaseCit ? 'var(--accent-case)' : 'var(--accent-ref)',
                                }}
                              >
                                <Columns2 className="w-3 h-3" />
                              </button>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}

                {/* Tiny Footer: Provider + Model + Latency + Copy */}
                <div
                  className="pt-1.5 border-t flex items-center justify-between gap-2 text-[10px] font-mono-ide"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-muted)',
                  }}
                >
                  <span className="truncate">
                    {resp
                      ? `${getProviderShortLabel(resp.provider_used)} · ${resp.model_used} · ${resp.latency_ms}ms`
                      : 'AI RAG'}
                  </span>
                  <button
                    type="button"
                    onClick={() => handleCopyMessage(msg.id, msg.content)}
                    className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded cursor-pointer hover:opacity-85 shrink-0"
                    style={{
                      color:
                        copiedMessageId === msg.id
                          ? 'var(--diff-add-text)'
                          : 'var(--text-secondary)',
                    }}
                    title="回答を Markdown 形式でコピー"
                  >
                    {copiedMessageId === msg.id ? (
                      <>
                        <Check className="w-3 h-3" />
                        <span>コピー済</span>
                      </>
                    ) : (
                      <>
                        <Copy className="w-3 h-3" />
                        <span>コピー</span>
                      </>
                    )}
                  </button>
                </div>
              </div>
            );
          })
        )}

        {loadingSession && (
          <div
            className="rounded-xl border p-3 flex items-center gap-2 text-xs"
            style={{
              backgroundColor: 'var(--bg-elevated)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-muted)',
            }}
          >
            <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
            <span>チャット履歴を読み込み中…</span>
          </div>
        )}

        {sending && (
          <LiveThinkingStreamCard
            steps={streamSteps}
            thinkingText={streamThinking}
            answerMarkdown={streamAnswer}
            thinkingMode={thinkingMode}
            onStop={() => streamAbortRef.current?.abort()}
          />
        )}
      </div>

      {/* Bottom Sticky Chat Composer */}
      <div
        className="p-2.5 border-t shrink-0 space-y-2"
        style={{
          backgroundColor: 'var(--bg-elevated)',
          borderColor: 'var(--border-default)',
        }}
      >
        {/* 3-Pill Thinking Mode Selector */}
        <div className="flex items-center justify-between gap-2">
          <div
            className="inline-flex items-center rounded-md border p-0.5 text-[10.5px] flex-1"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
            }}
            role="radiogroup"
            aria-label="推論・思考モード"
          >
            {(
              [
                { id: 'fast', label: '高速', icon: Zap, title: 'コンパクト文脈で最速応答' },
                { id: 'balanced', label: '標準', icon: Scale, title: '標準の一次法源グラウンデッド分析' },
                { id: 'deep', label: 'じっくり思考', icon: Brain, title: '深層 RAG 検索＋拡張思考トレース' },
              ] as const
            ).map((opt) => {
              const Icon = opt.icon;
              const active = thinkingMode === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  data-testid={`thinking-mode-${opt.id}`}
                  disabled={sending}
                  onClick={() => {
                    setThinkingMode(opt.id);
                    onChangeDefaultThinkingMode?.(opt.id);
                  }}
                  title={opt.title}
                  className="flex-1 py-1 px-1.5 rounded flex items-center justify-center gap-1 transition-colors cursor-pointer whitespace-nowrap disabled:opacity-50"
                  style={{
                    backgroundColor: active
                      ? opt.id === 'deep'
                        ? 'var(--accent-ai-bg)'
                        : 'var(--bg-active)'
                      : 'transparent',
                    color: active
                      ? opt.id === 'deep'
                        ? 'var(--accent-ai)'
                        : 'var(--text-primary)'
                      : 'var(--text-muted)',
                    fontWeight: active ? 600 : 400,
                  }}
                >
                  <Icon className="w-3 h-3 shrink-0" />
                  <span>{opt.label}</span>
                </button>
              );
            })}
          </div>
        </div>

        <textarea
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              if (input.trim() && activeTarget && !sending) {
                runChat('custom', input);
              }
            }
          }}
          rows={2}
          disabled={!activeTarget || sending}
          placeholder={
            activeTarget
              ? thinkingMode === 'deep'
                ? 'じっくり思考モードで深く質問…（Enter で送信 / Shift+Enter で改行）'
                : 'この条文・判例について質問…（Enter で送信 / Shift+Enter で改行）'
              : '条文または判例を開くと質問できます'
          }
          className="w-full resize-none rounded-lg border px-2.5 py-2 text-xs leading-relaxed outline-none disabled:opacity-60"
          style={{
            backgroundColor: 'var(--bg-input)',
            borderColor: 'var(--border-default)',
            color: 'var(--text-primary)',
          }}
        />
        <div className="flex items-center justify-between gap-2">
          <button
            type="button"
            onClick={handleNewChat}
            disabled={messages.length === 0 || sending}
            className="h-7 px-2 rounded-md border text-[11px] flex items-center gap-1 cursor-pointer transition-colors disabled:opacity-40 disabled:cursor-default"
            style={{
              backgroundColor: 'var(--bg-surface)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
            title="新しいチャットを開始"
          >
            <Trash2 className="w-3 h-3" />
            <span>新規</span>
          </button>

          <button
            type="button"
            onClick={() => {
              if (input.trim() && activeTarget && !sending) {
                runChat('custom', input);
              }
            }}
            disabled={!input.trim() || !activeTarget || sending}
            data-testid="ai-send-btn"
            className="h-7 px-3 rounded-md text-xs font-semibold flex items-center gap-1.5 cursor-pointer transition-opacity disabled:opacity-45 disabled:cursor-default"
            style={{
              backgroundColor: 'var(--accent-ai)',
              color: '#ffffff',
            }}
          >
            {sending ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <SendHorizontal className="w-3.5 h-3.5" />
            )}
            <span>送信</span>
          </button>
        </div>
      </div>
    </aside>
  );
}
