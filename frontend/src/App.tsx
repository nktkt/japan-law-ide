import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Loader2, Minimize2, RefreshCw } from 'lucide-react';
import { api, ApiError, clearApiCaches, setUnauthorizedHandler } from './api/client';
import {
  AssistantPanel,
  type AssistantTriggerRequest,
} from './components/assistant/AssistantPanel';
import { AuthScreen } from './components/auth/AuthScreen';
import { SecuritySettingsModal } from './components/auth/SecuritySettingsModal';
import { EditorWorkspace, type PaneState } from './components/editor/EditorWorkspace';
import { ActivityBar } from './components/ide/ActivityBar';
import { LawIdeLogo } from './components/ide/LawIdeLogo';
import { ProblemsDrawer } from './components/ide/ProblemsDrawer';
import { StatusBar } from './components/ide/StatusBar';
import { TopBar } from './components/ide/TopBar';
import { InspectorPanel } from './components/inspector/InspectorPanel';
import { CommandPalette } from './components/modals/CommandPalette';
import { KeyboardShortcutsModal } from './components/modals/KeyboardShortcutsModal';
import { ProjectManagerModal } from './components/modals/ProjectManagerModal';
import type { CaselawLawFilter } from './components/sidebar/CaselawView';
import type { MishikoViewMode } from './components/sidebar/MishikoView';
import { Sidebar } from './components/sidebar/Sidebar';
import { AnalyticsView } from './components/workbench/AnalyticsView';
import { ComplianceView } from './components/workbench/ComplianceView';
import { useBookmarks } from './hooks/useBookmarks';
import { useKeyboardShortcuts } from './hooks/useKeyboardShortcuts';
import { useResizable } from './hooks/useResizable';
import { useTheme } from './hooks/useTheme';
import { useUserPreferences } from './hooks/useUserPreferences';
import { useWorkspaceNotes } from './hooks/useWorkspaceNotes';
import {
  makeEmptyPane,
  resolveInitialWorkspace,
  useWorkspacePersistence,
  type ParsedUrlLocations,
  type WorkspaceSnapshot,
} from './hooks/useWorkspacePersistence';
import type {
  ActivityTab,
  ArticleDiagnosticsResponse,
  ArticleResponse,
  AuthSetupStatusResponse,
  AuthUserInfo,
  BilingualSubMode,
  CaseDetailResponse,
  CaseInspectorTab,
  DiffSelection,
  EditorTab,
  HealthResponse,
  InspectorTab,
  LawSummary,
  LawTocResponse,
  LayoutPreset,
  NavLocation,
  ParenDisplayMode,
  RevisionEntry,
  ThemeMode,
  ThinkingMode,
  WorkbenchMode,
} from './types/api';
import {
  loadDiffStyle,
  loadParenMode,
  loadShowBlame,
  saveDiffStyle,
  saveParenMode,
  saveShowBlame,
} from './utils/storage';

function isSameNavLocation(a: NavLocation | undefined, b: NavLocation): boolean {
  if (!a) return false;
  if (a.kind === 'case' && b.kind === 'case') {
    return a.caseId === b.caseId;
  }
  if (a.kind !== 'case' && b.kind !== 'case') {
    return (
      a.lawPath === b.lawPath &&
      a.file === b.file &&
      (a.asOfDate ?? null) === (b.asOfDate ?? null) &&
      (a.mode ?? 'code') === (b.mode ?? 'code')
    );
  }
  return false;
}

function openLocationInPane(
  pane: PaneState,
  loc: NavLocation,
  recordHistory = true
): PaneState {
  if (loc.kind === 'case') {
    const tabId = `case::${loc.caseId}`;
    const existing = pane.tabs.find((t) => t.id === tabId);
    const nextTab: EditorTab = existing
      ? {
          ...existing,
          kind: 'case',
          caseId: loc.caseId,
          casePath: loc.casePath ?? existing.casePath,
          court: loc.court ?? existing.court,
          courtGroup: loc.courtGroup ?? existing.courtGroup,
          courtGroupLabel: loc.courtGroupLabel ?? existing.courtGroupLabel,
          caseNo: loc.caseNo ?? existing.caseNo,
          caseTitle: loc.caseTitle ?? existing.caseTitle,
          decisionDate: loc.decisionDate !== undefined ? loc.decisionDate : existing.decisionDate,
          caseType: loc.caseType ?? existing.caseType,
          highlightLine: loc.highlightLine !== undefined ? loc.highlightLine : null,
          highlightNonce:
            loc.highlightLine !== undefined && loc.highlightLine !== null
              ? (existing.highlightNonce || 0) + 1
              : existing.highlightNonce,
        }
      : {
          id: tabId,
          kind: 'case',
          lawPath: '',
          lawTitle: '',
          file: '',
          articleNum: '',
          caption: null,
          hasMishiko: false,
          mode: 'code',
          asOfDate: null,
          highlightPara: null,
          highlightLine: loc.highlightLine ?? null,
          highlightNonce: loc.highlightLine ? 1 : 0,
          caseId: loc.caseId,
          casePath: loc.casePath,
          court: loc.court,
          courtGroup: loc.courtGroup,
          courtGroupLabel: loc.courtGroupLabel,
          caseNo: loc.caseNo,
          caseTitle: loc.caseTitle,
          decisionDate: loc.decisionDate ?? null,
          caseType: loc.caseType,
        };

    const tabs = existing
      ? pane.tabs.map((t) => (t.id === tabId ? nextTab : t))
      : [...pane.tabs, nextTab];

    if (!recordHistory) {
      return { ...pane, tabs, activeTabId: tabId };
    }

    const trimmedHistory = pane.history.slice(0, pane.historyIndex + 1);
    const last = trimmedHistory[trimmedHistory.length - 1];
    const history = isSameNavLocation(last, loc) ? trimmedHistory : [...trimmedHistory, loc];
    return {
      tabs,
      activeTabId: tabId,
      history,
      historyIndex: history.length - 1,
    };
  }

  const tabId = `${loc.lawPath}::${loc.file}`;
  const existing = pane.tabs.find((t) => t.id === tabId);

  const nextTab: EditorTab = existing
    ? {
        ...existing,
        kind: 'article',
        lawTitle: loc.lawTitle || existing.lawTitle,
        articleNum: loc.articleNum || existing.articleNum,
        caption: loc.caption !== undefined ? loc.caption : existing.caption,
        hasMishiko: loc.hasMishiko !== undefined ? loc.hasMishiko : existing.hasMishiko,
        mode: loc.mode || existing.mode,
        asOfDate: loc.asOfDate !== undefined ? loc.asOfDate : existing.asOfDate,
        highlightPara: loc.highlightPara !== undefined ? loc.highlightPara : null,
        highlightLine: loc.highlightLine !== undefined ? loc.highlightLine : null,
        highlightNonce:
          loc.highlightLine !== undefined && loc.highlightLine !== null
            ? (existing.highlightNonce || 0) + 1
            : existing.highlightNonce,
        diffSelection: loc.diffSelection !== undefined ? loc.diffSelection : existing.diffSelection,
      }
    : {
        id: tabId,
        kind: 'article',
        lawPath: loc.lawPath,
        lawTitle: loc.lawTitle || loc.lawPath,
        file: loc.file,
        articleNum: loc.articleNum || '',
        caption: loc.caption ?? null,
        hasMishiko: loc.hasMishiko ?? false,
        mode: loc.mode || 'code',
        asOfDate: loc.asOfDate ?? null,
        highlightPara: loc.highlightPara ?? null,
        highlightLine: loc.highlightLine ?? null,
        highlightNonce: loc.highlightLine ? 1 : 0,
        diffSelection: loc.diffSelection,
      };

  const tabs = existing
    ? pane.tabs.map((t) => (t.id === tabId ? nextTab : t))
    : [...pane.tabs, nextTab];

  if (!recordHistory) {
    return { ...pane, tabs, activeTabId: tabId };
  }

  const trimmedHistory = pane.history.slice(0, pane.historyIndex + 1);
  const last = trimmedHistory[trimmedHistory.length - 1];
  const history = isSameNavLocation(last, loc) ? trimmedHistory : [...trimmedHistory, loc];
  return {
    tabs,
    activeTabId: tabId,
    history,
    historyIndex: history.length - 1,
  };
}

interface LawIdeWorkbenchProps {
  theme: ThemeMode;
  onToggleTheme: () => void;
  authUser: AuthUserInfo | null;
  authEnabled: boolean;
  initialOpenSecuritySetup: boolean;
  onUserUpdated: (user: AuthUserInfo) => void;
  onLogout: () => Promise<void>;
}

function LawIdeWorkbench({
  theme,
  onToggleTheme,
  authUser,
  authEnabled,
  initialOpenSecuritySetup,
  onUserUpdated,
  onLogout,
}: LawIdeWorkbenchProps) {
  const { bookmarks, isBookmarked, toggleBookmark, removeBookmark } = useBookmarks();
  const notes = useWorkspaceNotes(true);
  const userPrefs = useUserPreferences(true);

  // Sync active project from server preferences once loaded
  const syncedPrefProjectRef = useRef(false);
  useEffect(() => {
    if (
      userPrefs.loadedFromServer &&
      !syncedPrefProjectRef.current &&
      userPrefs.preferences.active_project_id &&
      notes.allProjects.length > 0
    ) {
      syncedPrefProjectRef.current = true;
      if (notes.allProjects.some((p) => p.id === userPrefs.preferences.active_project_id)) {
        notes.setActiveProjectId(userPrefs.preferences.active_project_id);
      }
    }
  }, [
    userPrefs.loadedFromServer,
    userPrefs.preferences.active_project_id,
    notes.allProjects,
    notes.setActiveProjectId,
  ]);

  // Resolve initial workspace once (URL permalink > localStorage lawide_workspace_v1 > default)
  const initialRef = useRef<WorkspaceSnapshot | null>(null);
  if (!initialRef.current) {
    initialRef.current = resolveInitialWorkspace();
  }
  const initialWorkspace = initialRef.current;

  // Layout panels
  const [sidebarOpen, setSidebarOpen] = useState(initialWorkspace.sidebarOpen);
  const [activityTab, setActivityTab] = useState<ActivityTab>(initialWorkspace.activityTab);
  const [inspectorOpen, setInspectorOpen] = useState(initialWorkspace.inspectorOpen);
  const [aiOpen, setAiOpen] = useState(false);
  const [aiTrigger, setAiTrigger] = useState<AssistantTriggerRequest | null>(null);
  const [bilingualSubMode, setBilingualSubMode] = useState<BilingualSubMode>('jpen');
  const [bilingualSubModeSignal, setBilingualSubModeSignal] = useState(0);
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>(initialWorkspace.inspectorTab);
  const [caseInspectorTab, setCaseInspectorTab] = useState<CaseInspectorTab>(
    initialWorkspace.caseInspectorTab
  );
  const [splitMode, setSplitMode] = useState(initialWorkspace.splitMode);
  const [focusedPane, setFocusedPane] = useState<'left' | 'right'>(initialWorkspace.focusedPane);
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const [searchFocusTrigger, setSearchFocusTrigger] = useState(0);
  const [externalSearchQuery, setExternalSearchQuery] = useState<string | null>(null);
  const [externalSearchSignal, setExternalSearchSignal] = useState(0);
  const [historyRefreshSignal, setHistoryRefreshSignal] = useState(0);
  const [caselawLawFilter, setCaselawLawFilter] = useState<CaselawLawFilter | null>(null);
  const [workbenchMode, setWorkbenchMode] = useState<WorkbenchMode>('editor');
  const [problemsOpen, setProblemsOpen] = useState(false);
  const [problemsHeight, setProblemsHeight] = useState(250);
  const [mishikoInitialMode, setMishikoInitialMode] = useState<MishikoViewMode>('list');
  const [mishikoTargetMonth, setMishikoTargetMonth] = useState<string | null>(null);
  const [mishikoModeSignal, setMishikoModeSignal] = useState(0);

  // Wave 5 Modals
  const [securityModalOpen, setSecurityModalOpen] = useState(initialOpenSecuritySetup);
  const [isInitialSetupPrompt, setIsInitialSetupPrompt] = useState(initialOpenSecuritySetup);
  const [projectManagerOpen, setProjectManagerOpen] = useState(false);
  const [projectManagerCreateOpen, setProjectManagerCreateOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);

  const zenMode = Boolean(userPrefs.preferences.zen_mode);

  // Resizable widths
  const leftResize = useResizable({
    initialWidth: 300,
    minWidth: 220,
    maxWidth: 480,
    direction: 'left',
  });
  const rightResize = useResizable({
    initialWidth: 320,
    minWidth: 260,
    maxWidth: 500,
    direction: 'right',
  });
  const aiResize = useResizable({
    initialWidth: 390,
    minWidth: 330,
    maxWidth: 580,
    direction: 'right',
  });

  // Editor preferences
  const [showBlame, setShowBlame] = useState(
    () => initialWorkspace.showBlame ?? loadShowBlame()
  );
  const [parenMode, setParenMode] = useState<ParenDisplayMode>(
    () => initialWorkspace.parenMode ?? loadParenMode()
  );
  const [diffStyle, setDiffStyle] = useState<'split' | 'unified'>(() => loadDiffStyle());

  useEffect(() => saveShowBlame(showBlame), [showBlame]);
  useEffect(() => saveParenMode(parenMode), [parenMode]);
  useEffect(() => saveDiffStyle(diffStyle), [diffStyle]);

  // Panes state
  const [leftPane, setLeftPane] = useState<PaneState>(initialWorkspace.leftPane);
  const [rightPane, setRightPane] = useState<PaneState>(initialWorkspace.rightPane);

  // Browser Back/Forward (`popstate`) restoration handler
  const handleApplyUrlLocations = useCallback((locs: ParsedUrlLocations) => {
    if (locs.primary) {
      setLeftPane((p) => openLocationInPane(p, locs.primary!, false));
    }
    if (locs.split) {
      setRightPane((p) => openLocationInPane(p, locs.split!, false));
      setSplitMode(true);
    } else {
      setSplitMode(false);
      setRightPane(makeEmptyPane());
      setFocusedPane('left');
    }
  }, []);

  // Sync URL permalink & localStorage (`lawide_workspace_v1`)
  useWorkspacePersistence({
    leftPane,
    rightPane,
    splitMode,
    focusedPane,
    sidebarOpen,
    inspectorOpen,
    activityTab,
    inspectorTab,
    caseInspectorTab,
    showBlame,
    parenMode,
    onApplyUrlLocations: handleApplyUrlLocations,
  });

  // Health & Active Law TOC & Metrics & Active Case Detail
  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [activeLawToc, setActiveLawToc] = useState<LawTocResponse | null>(null);
  const [activeTocLoading, setActiveTocLoading] = useState(false);
  const [activeCaseDetail, setActiveCaseDetail] = useState<CaseDetailResponse | null>(null);
  const [activeArticleDiagnostics, setActiveArticleDiagnostics] =
    useState<ArticleDiagnosticsResponse | null>(null);
  const [articleDiagnosticsLoading, setArticleDiagnosticsLoading] = useState(false);
  const [activeMetrics, setActiveMetrics] = useState<{
    revisions: number | null;
    refs: number | null;
    defs: number | null;
  }>({ revisions: null, refs: null, defs: null });

  const activePane = focusedPane === 'right' && splitMode ? rightPane : leftPane;
  const activeEditorTab = useMemo(
    () => activePane.tabs.find((t) => t.id === activePane.activeTabId) || null,
    [activePane]
  );

  const activeArticleLawPath =
    activeEditorTab && activeEditorTab.kind !== 'case' ? activeEditorTab.lawPath : null;
  const activeArticleLawTitle =
    activeEditorTab && activeEditorTab.kind !== 'case' ? activeEditorTab.lawTitle : null;
  const activeArticleFile =
    activeEditorTab && activeEditorTab.kind !== 'case' ? activeEditorTab.file : null;
  const activeCaseId =
    activeEditorTab && activeEditorTab.kind === 'case' ? activeEditorTab.caseId || null : null;

  // Poll /api/health until indexes are ready
  useEffect(() => {
    let active = true;
    let timer: number | null = null;

    const poll = () => {
      api
        .getHealth()
        .then((res) => {
          if (!active) return;
          setHealth(res);
          const stillIndexing =
            !res.index_ready ||
            (res.caselaw_ready === true && res.caselaw_index_ready === false) ||
            res.crossref_index_ready === false ||
            res.diagnostics_index_ready === false;
          if (stillIndexing) {
            timer = window.setTimeout(poll, 3000);
          }
        })
        .catch(() => {
          if (active) timer = window.setTimeout(poll, 4000);
        });
    };

    poll();
    return () => {
      active = false;
      if (timer) window.clearTimeout(timer);
    };
  }, []);

  // Load TOC for the active statute law
  useEffect(() => {
    if (!activeArticleLawPath) {
      return;
    }
    const controller = new AbortController();
    setActiveTocLoading(true);
    api
      .getLawToc(activeArticleLawPath, controller.signal)
      .then((res) => setActiveLawToc(res))
      .catch(() => {})
      .finally(() => setActiveTocLoading(false));
    return () => controller.abort();
  }, [activeArticleLawPath]);

  // Load diagnostics for the active statute article
  const diagnosticsIndexReady = health?.diagnostics_index_ready;
  useEffect(() => {
    if (!activeArticleLawPath || !activeArticleFile) {
      setActiveArticleDiagnostics(null);
      setArticleDiagnosticsLoading(false);
      return;
    }
    const controller = new AbortController();
    setArticleDiagnosticsLoading(true);
    api
      .getArticleDiagnostics(activeArticleLawPath, activeArticleFile, controller.signal)
      .then((res) => setActiveArticleDiagnostics(res))
      .catch(() => {})
      .finally(() => setArticleDiagnosticsLoading(false));
    return () => controller.abort();
  }, [activeArticleLawPath, activeArticleFile, diagnosticsIndexReady]);

  const setPane = useCallback(
    (pane: 'left' | 'right', updater: (prev: PaneState) => PaneState) => {
      if (pane === 'left') setLeftPane(updater);
      else setRightPane(updater);
    },
    []
  );

  // Fire-and-forget activity logger (never blocks UI)
  const logActivity = useCallback(
    (payload: Parameters<typeof api.recordActivity>[0]) => {
      api
        .recordActivity(payload)
        .then(() => setHistoryRefreshSignal((n) => n + 1))
        .catch(() => {});
    },
    []
  );

  const handleOpenArticle = useCallback(
    (
      loc: NavLocation,
      fromPane: 'left' | 'right' = focusedPane,
      target: 'current' | 'side' = 'current'
    ) => {
      setWorkbenchMode('editor');
      if (target === 'side') {
        const dest: 'left' | 'right' = fromPane === 'left' ? 'right' : 'left';
        if (dest === 'right') setSplitMode(true);
        setPane(dest, (p) => openLocationInPane(p, loc, true));
        setFocusedPane(dest);
      } else {
        const dest: 'left' | 'right' =
          fromPane === 'right' && !splitMode ? 'left' : fromPane;
        setPane(dest, (p) => openLocationInPane(p, loc, true));
        setFocusedPane(dest);
      }

      // Auto-record article / case navigation in Activity History
      if (loc.kind === 'case') {
        logActivity({
          kind: 'case',
          action: 'open_case',
          title:
            loc.caseTitle ||
            [loc.court, loc.caseNo].filter(Boolean).join(' ') ||
            `判例 #${loc.caseId}`,
          target_kind: 'case',
          case_id: loc.caseId,
        });
      } else {
        logActivity({
          kind: 'article',
          action: 'open_article',
          title: [loc.lawTitle || loc.lawPath, loc.articleNum || loc.file]
            .filter(Boolean)
            .join(' '),
          target_kind: 'article',
          law_path: loc.lawPath,
          file: loc.file,
        });
      }
    },
    [focusedPane, splitMode, setPane, logActivity]
  );

  const handleOpenLawByPath = useCallback(
    async (lawPath: string, lawTitle: string) => {
      try {
        const toc = await api.getLawToc(lawPath);
        setActiveLawToc(toc);
        const first = toc.articles[0];
        if (first) {
          handleOpenArticle(
            {
              kind: 'article',
              lawPath,
              lawTitle: toc.law.title || lawTitle,
              file: first.file,
              articleNum: first.article_num,
              caption: first.caption || null,
              hasMishiko: first.has_mishiko,
              mode: 'code',
            },
            focusedPane,
            'current'
          );
          return;
        }
      } catch {
        // fallback below
      }
      handleOpenArticle(
        {
          kind: 'article',
          lawPath,
          lawTitle,
          file: 'art-001.md',
          mode: 'code',
        },
        focusedPane,
        'current'
      );
    },
    [focusedPane, handleOpenArticle]
  );

  const handleSelectLaw = useCallback(
    async (law: LawSummary) => {
      try {
        const toc = await api.getLawToc(law.law_path);
        setActiveLawToc(toc);
        const first = toc.articles[0];
        if (first) {
          handleOpenArticle(
            {
              kind: 'article',
              lawPath: law.law_path,
              lawTitle: law.title,
              file: first.file,
              articleNum: first.article_num,
              caption: first.caption || null,
              hasMishiko: first.has_mishiko,
              mode: 'code',
            },
            focusedPane,
            'current'
          );
        }
      } catch {
        handleOpenArticle(
          {
            kind: 'article',
            lawPath: law.law_path,
            lawTitle: law.title,
            file: 'art-001.md',
            mode: 'code',
          },
          focusedPane,
          'current'
        );
      }
    },
    [focusedPane, handleOpenArticle]
  );

  const handleSelectTab = useCallback(
    (pane: 'left' | 'right', tabId: string) => {
      setWorkbenchMode('editor');
      setFocusedPane(pane);
      setPane(pane, (p) => ({ ...p, activeTabId: tabId }));
    },
    [setPane]
  );

  const handleCloseTab = useCallback(
    (pane: 'left' | 'right', tabId: string) => {
      setPane(pane, (p) => {
        const idx = p.tabs.findIndex((t) => t.id === tabId);
        if (idx === -1) return p;
        const nextTabs = p.tabs.filter((t) => t.id !== tabId);
        let nextActive = p.activeTabId;
        if (p.activeTabId === tabId) {
          nextActive = nextTabs[Math.min(idx, nextTabs.length - 1)]?.id ?? null;
        }
        return { ...p, tabs: nextTabs, activeTabId: nextActive };
      });
    },
    [setPane]
  );

  const handleUpdateTab = useCallback(
    (pane: 'left' | 'right', tabId: string, patch: Partial<EditorTab>) => {
      setPane(pane, (p) => ({
        ...p,
        tabs: p.tabs.map((t) => (t.id === tabId ? { ...t, ...patch } : t)),
      }));
    },
    [setPane]
  );

  const handleGoBack = useCallback(
    (pane: 'left' | 'right') => {
      setPane(pane, (p) => {
        if (p.historyIndex <= 0) return p;
        const nextIdx = p.historyIndex - 1;
        const loc = p.history[nextIdx];
        const updated = openLocationInPane(p, loc, false);
        return { ...updated, historyIndex: nextIdx };
      });
    },
    [setPane]
  );

  const handleGoForward = useCallback(
    (pane: 'left' | 'right') => {
      setPane(pane, (p) => {
        if (p.historyIndex >= p.history.length - 1) return p;
        const nextIdx = p.historyIndex + 1;
        const loc = p.history[nextIdx];
        const updated = openLocationInPane(p, loc, false);
        return { ...updated, historyIndex: nextIdx };
      });
    },
    [setPane]
  );

  const handleToggleSplit = useCallback(() => {
    setSplitMode((prev) => {
      if (!prev) {
        if (rightPane.tabs.length === 0 && activeEditorTab) {
          const seedLoc: NavLocation =
            activeEditorTab.kind === 'case' && activeEditorTab.caseId
              ? {
                  kind: 'case',
                  caseId: activeEditorTab.caseId,
                  casePath: activeEditorTab.casePath,
                  court: activeEditorTab.court,
                  courtGroup: activeEditorTab.courtGroup,
                  courtGroupLabel: activeEditorTab.courtGroupLabel,
                  caseNo: activeEditorTab.caseNo,
                  caseTitle: activeEditorTab.caseTitle,
                  decisionDate: activeEditorTab.decisionDate,
                  caseType: activeEditorTab.caseType,
                }
              : {
                  kind: 'article',
                  lawPath: activeEditorTab.lawPath,
                  lawTitle: activeEditorTab.lawTitle,
                  file: activeEditorTab.file,
                  articleNum: activeEditorTab.articleNum,
                  caption: activeEditorTab.caption,
                  hasMishiko: activeEditorTab.hasMishiko,
                  mode: 'code',
                };
          setRightPane((rp) => openLocationInPane(rp, seedLoc, true));
        }
        return true;
      }
      setFocusedPane('left');
      return false;
    });
  }, [rightPane.tabs.length, activeEditorTab]);

  const handleSelectActivityTab = useCallback(
    (tab: ActivityTab) => {
      if (sidebarOpen && activityTab === tab) {
        setSidebarOpen(false);
      } else {
        setActivityTab(tab);
        setSidebarOpen(true);
        if (tab === 'search') {
          setSearchFocusTrigger((n) => n + 1);
        }
        if (tab === 'history') {
          setHistoryRefreshSignal((n) => n + 1);
        }
      }
    },
    [sidebarOpen, activityTab]
  );

  const handleOpenGlobalSearch = useCallback(() => {
    setActivityTab('search');
    setSidebarOpen(true);
    setSearchFocusTrigger((n) => n + 1);
  }, []);

  const handleReRunSearchFromHistory = useCallback((q: string) => {
    setExternalSearchQuery(q);
    setExternalSearchSignal((n) => n + 1);
    setActivityTab('search');
    setSidebarOpen(true);
    setSearchFocusTrigger((n) => n + 1);
  }, []);

  const handleOpenHistorySidebar = useCallback(() => {
    setActivityTab('history');
    setSidebarOpen(true);
    setHistoryRefreshSignal((n) => n + 1);
  }, []);

  const handleOpenMishikoSidebar = useCallback(() => {
    setActivityTab('mishiko');
    setSidebarOpen(true);
  }, []);

  const handleOpenMishikoCalendar = useCallback((ym?: string) => {
    setMishikoInitialMode('calendar');
    setMishikoTargetMonth(ym ?? null);
    setMishikoModeSignal((n) => n + 1);
    setActivityTab('mishiko');
    setSidebarOpen(true);
  }, []);

  const handleOpenNotesSidebar = useCallback(() => {
    setActivityTab('notes');
    setSidebarOpen(true);
  }, []);

  const handleSelectWorkbench = useCallback(
    (mode: Exclude<WorkbenchMode, 'editor'>) => {
      setWorkbenchMode((prev) => {
        const next = prev === mode ? 'editor' : mode;
        if (next === 'compliance') {
          logActivity({
            kind: 'ai',
            action: 'open_compliance',
            title: '規約チェック（法改正インパクト）を開く',
          });
        } else if (next === 'analytics') {
          logActivity({
            kind: 'ai',
            action: 'open_analytics',
            title: '分析ダッシュボードを開く',
          });
        }
        return next;
      });
    },
    [logActivity]
  );

  const handleToggleProblems = useCallback(() => {
    setProblemsOpen((v) => !v);
  }, []);

  const handleToggleAi = useCallback(() => {
    setAiOpen((prev) => {
      const next = !prev;
      if (next) {
        setInspectorOpen(false);
        setWorkbenchMode('editor');
      }
      return next;
    });
  }, []);

  const handleToggleInspector = useCallback(() => {
    setInspectorOpen((prev) => {
      const next = !prev;
      if (next) {
        setAiOpen(false);
      }
      return next;
    });
  }, []);

  const handleAskAiTranslate = useCallback(() => {
    setWorkbenchMode('editor');
    setInspectorOpen(false);
    setAiOpen(true);
    setAiTrigger({
      nonce: Date.now(),
      action: 'translate_en',
      label: '英訳・英語解説',
    });
  }, []);

  const handleOpenBilingualMode = useCallback(
    (subMode: BilingualSubMode) => {
      setWorkbenchMode('editor');
      setBilingualSubMode(subMode);
      setBilingualSubModeSignal((n) => n + 1);
      if (activeEditorTab && activeEditorTab.kind !== 'case') {
        const pane = focusedPane === 'right' && splitMode ? 'right' : 'left';
        handleUpdateTab(pane, activeEditorTab.id, { mode: 'bilingual' });
      } else {
        handleOpenArticle(
          {
            kind: 'article',
            lawPath: 'act/1947/049',
            lawTitle: '労働基準法',
            file: 'art-039.md',
            articleNum: '第三十九条',
            mode: 'bilingual',
          },
          focusedPane,
          'current'
        );
      }
    },
    [activeEditorTab, focusedPane, splitMode, handleUpdateTab, handleOpenArticle]
  );

  const handleOpenCaselawSidebar = useCallback(() => {
    setActivityTab('caselaw');
    setSidebarOpen(true);
  }, []);

  const handleOpenCaselawForLaw = useCallback((lawPath: string, lawTitle: string) => {
    setCaselawLawFilter({ lawPath, lawTitle });
    setActivityTab('caselaw');
    setSidebarOpen(true);
  }, []);

  const handleArticleLoaded = useCallback(
    (article: ArticleResponse, revisions: RevisionEntry[]) => {
      const defSet = new Set<string>();
      for (const p of article.paragraphs) {
        for (const s of p.spans) {
          if (s.type === 'definition') defSet.add(s.term);
        }
      }
      setActiveMetrics({
        revisions: revisions.length,
        refs: article.outgoing_refs.length,
        defs: defSet.size,
      });
    },
    []
  );

  const handleCaseLoaded = useCallback((detail: CaseDetailResponse) => {
    setActiveCaseDetail(detail);
  }, []);

  const handleInspectorOpenDiff = useCallback(
    (sel: DiffSelection) => {
      if (!activeEditorTab || activeEditorTab.kind === 'case') return;
      const pane = focusedPane === 'right' && splitMode ? 'right' : 'left';
      handleUpdateTab(pane, activeEditorTab.id, {
        mode: 'diff',
        diffSelection: sel,
      });
    },
    [activeEditorTab, focusedPane, splitMode, handleUpdateTab]
  );

  const handleInspectorTimeTravel = useCallback(
    (date: string) => {
      if (!activeEditorTab || activeEditorTab.kind === 'case') return;
      const pane = focusedPane === 'right' && splitMode ? 'right' : 'left';
      handleUpdateTab(pane, activeEditorTab.id, {
        asOfDate: date,
        mode: 'code',
      });
    },
    [activeEditorTab, focusedPane, splitMode, handleUpdateTab]
  );

  const handleInspectorOpenMishikoDiff = useCallback(() => {
    if (!activeEditorTab || activeEditorTab.kind === 'case') return;
    const pane = focusedPane === 'right' && splitMode ? 'right' : 'left';
    handleUpdateTab(pane, activeEditorTab.id, { mode: 'mishiko' });
  }, [activeEditorTab, focusedPane, splitMode, handleUpdateTab]);

  const handleInspectorJumpToLine = useCallback(
    (lineNo: number) => {
      if (!activeEditorTab) return;
      const pane = focusedPane === 'right' && splitMode ? 'right' : 'left';
      handleUpdateTab(pane, activeEditorTab.id, {
        mode: 'code',
        highlightLine: lineNo,
        highlightPara: null,
        highlightNonce: (activeEditorTab.highlightNonce || 0) + 1,
      });
    },
    [activeEditorTab, focusedPane, splitMode, handleUpdateTab]
  );

  // Wave 5: Layout Presets & Zen Mode
  const handleApplyLayoutPreset = useCallback(
    (preset: LayoutPreset) => {
      if (preset === 'zen') {
        userPrefs.updatePreferences({ layout_preset: 'zen', zen_mode: true });
        setWorkbenchMode('editor');
        return;
      }
      if (preset === 'standard') {
        userPrefs.updatePreferences({
          layout_preset: 'standard',
          zen_mode: false,
          font_size: 15,
          line_height: 'normal',
          max_width: 'comfortable',
        });
        setSidebarOpen(true);
        setInspectorOpen(true);
        setAiOpen(false);
        return;
      }
      if (preset === 'research') {
        userPrefs.updatePreferences({
          layout_preset: 'research',
          zen_mode: false,
          max_width: 'wide',
        });
        setSidebarOpen(true);
        setAiOpen(true);
        setInspectorOpen(false);
        return;
      }
      if (preset === 'compact') {
        userPrefs.updatePreferences({
          layout_preset: 'compact',
          zen_mode: false,
          font_size: 13,
          line_height: 'compact',
          max_width: 'full',
        });
        setSidebarOpen(false);
        setInspectorOpen(false);
        setAiOpen(false);
      }
    },
    [userPrefs]
  );

  const handleToggleZenMode = useCallback(() => {
    const nextZen = !userPrefs.preferences.zen_mode;
    userPrefs.updatePreferences({
      zen_mode: nextZen,
      layout_preset: nextZen ? 'zen' : 'standard',
    });
  }, [userPrefs]);

  const handleSelectProject = useCallback(
    (projectId: string) => {
      notes.setActiveProjectId(projectId);
      userPrefs.updatePreferences({ active_project_id: projectId });
    },
    [notes, userPrefs]
  );

  // Global keyboard shortcuts
  const shortcutHandlers = useMemo(
    () => ({
      onCommandPalette: () => setCommandPaletteOpen((v) => !v),
      onGlobalSearch: handleOpenGlobalSearch,
      onBack: () => handleGoBack(focusedPane === 'right' && splitMode ? 'right' : 'left'),
      onForward: () => handleGoForward(focusedPane === 'right' && splitMode ? 'right' : 'left'),
      onEscape: () => {
        if (commandPaletteOpen) {
          setCommandPaletteOpen(false);
        } else if (shortcutsOpen) {
          setShortcutsOpen(false);
        } else if (projectManagerOpen) {
          setProjectManagerOpen(false);
        } else if (securityModalOpen) {
          setSecurityModalOpen(false);
        } else if (zenMode) {
          userPrefs.updatePreferences({ zen_mode: false, layout_preset: 'standard' });
        }
      },
      onToggleSidebar: () => setSidebarOpen((v) => !v),
      onToggleAi: handleToggleAi,
      onToggleSplit: handleToggleSplit,
      onToggleProblems: handleToggleProblems,
      onToggleZen: handleToggleZenMode,
      onOpenShortcuts: () => setShortcutsOpen((v) => !v),
    }),
    [
      handleOpenGlobalSearch,
      handleGoBack,
      handleGoForward,
      focusedPane,
      splitMode,
      handleToggleAi,
      handleToggleSplit,
      handleToggleProblems,
      handleToggleZenMode,
      commandPaletteOpen,
      shortcutsOpen,
      projectManagerOpen,
      securityModalOpen,
      zenMode,
      userPrefs,
    ]
  );
  useKeyboardShortcuts(shortcutHandlers);

  const matchingActiveCaseDetail =
    activeCaseDetail && activeCaseId && activeCaseDetail.case.case_id === activeCaseId
      ? activeCaseDetail
      : null;

  const articleProblemsCount = activeArticleDiagnostics
    ? activeArticleDiagnostics.error_count +
      activeArticleDiagnostics.warning_count +
      activeArticleDiagnostics.info_count
    : 0;
  const articleErrorCount = activeArticleDiagnostics?.error_count ?? 0;

  return (
    <div
      className="h-screen w-screen flex flex-col overflow-hidden relative"
      style={{ backgroundColor: 'var(--bg-canvas)', color: 'var(--text-primary)' }}
    >
      {/* Floating Zen Mode Exit Pill */}
      {zenMode && (
        <button
          type="button"
          onClick={() =>
            userPrefs.updatePreferences({ zen_mode: false, layout_preset: 'standard' })
          }
          data-testid="zen-exit-pill"
          className="fixed top-3 right-4 z-40 h-8 px-3 rounded-full border text-xs font-semibold flex items-center gap-1.5 cursor-pointer shadow-lg transition-opacity hover:opacity-95 no-print"
          style={{
            backgroundColor: 'var(--bg-elevated)',
            borderColor: 'var(--border-strong)',
            color: 'var(--text-primary)',
            boxShadow: 'var(--shadow-popover)',
          }}
        >
          <Minimize2 className="w-3.5 h-3.5" style={{ color: 'var(--accent-primary)' }} />
          <span>集中モード終了</span>
          <kbd
            className="font-mono-ide text-[10px] px-1 rounded border ml-0.5"
            style={{
              backgroundColor: 'var(--bg-surface)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-muted)',
            }}
          >
            Esc / ⌘⇧Z
          </kbd>
        </button>
      )}

      {/* Top IDE Bar (hidden in Zen Mode) */}
      {!zenMode && (
        <TopBar
          theme={theme}
          onToggleTheme={onToggleTheme}
          sidebarOpen={sidebarOpen}
          onToggleSidebar={() => setSidebarOpen((v) => !v)}
          inspectorOpen={inspectorOpen}
          onToggleInspector={handleToggleInspector}
          aiOpen={aiOpen}
          onToggleAi={handleToggleAi}
          splitMode={splitMode}
          onToggleSplit={handleToggleSplit}
          onOpenCommandPalette={() => setCommandPaletteOpen(true)}
          activeAsOfDate={
            activeEditorTab && activeEditorTab.kind !== 'case' ? activeEditorTab.asOfDate : null
          }
          onClearAsOfDate={() => {
            if (activeEditorTab && activeEditorTab.kind !== 'case') {
              const pane = focusedPane === 'right' && splitMode ? 'right' : 'left';
              handleUpdateTab(pane, activeEditorTab.id, { asOfDate: null });
            }
          }}
          totalLaws={health?.total_laws ?? null}
          totalCases={health?.total_cases ?? null}
          preferences={userPrefs.preferences}
          onUpdatePreferences={userPrefs.updatePreferences}
          onApplyLayoutPreset={handleApplyLayoutPreset}
          onResetPreferences={userPrefs.resetPreferences}
          projects={notes.projects}
          activeProject={notes.activeProject}
          onSelectProject={handleSelectProject}
          onOpenProjectManager={(createNew = false) => {
            setProjectManagerCreateOpen(createNew);
            setProjectManagerOpen(true);
          }}
          authUser={authUser}
          authEnabled={authEnabled}
          onOpenSecuritySettings={() => {
            setIsInitialSetupPrompt(false);
            setSecurityModalOpen(true);
          }}
          onOpenShortcuts={() => setShortcutsOpen(true)}
        />
      )}

      {/* Main Workbench Area */}
      <div className="flex-1 flex min-h-0 min-w-0 overflow-hidden">
        {/* Far-Left Activity Bar (hidden in Zen Mode) */}
        {!zenMode && (
          <ActivityBar
            activeTab={activityTab}
            sidebarOpen={sidebarOpen}
            workbenchMode={workbenchMode}
            onSelectTab={handleSelectActivityTab}
            onSelectWorkbench={handleSelectWorkbench}
            mishikoCount={health?.mishiko_laws_count ?? 0}
            casesCount={health?.total_cases ?? 0}
            caselawIndexing={health?.caselaw_ready === true && health?.caselaw_index_ready === false}
            noteCount={notes.totalNoteCount}
            bookmarkCount={bookmarks.length}
          />
        )}

        {/* Right of Activity Bar: Main Row + Resizable Bottom Problems Drawer */}
        <div className="flex-1 flex flex-col min-w-0 min-h-0 overflow-hidden">
          <div className="flex-1 flex min-w-0 min-h-0 overflow-hidden">
            {/* Resizable Left Sidebar */}
            {!zenMode && sidebarOpen && (
              <>
                <Sidebar
                  width={leftResize.width}
                  activeTab={activityTab}
                  activeLawPath={activeArticleLawPath}
                  activeLawTitle={activeArticleLawTitle}
                  activeFile={activeArticleFile}
                  activeCaseId={activeCaseId}
                  activeToc={activeLawToc}
                  activeTocLoading={activeTocLoading}
                  bookmarks={bookmarks}
                  notes={notes}
                  health={health}
                  caselawLawFilter={caselawLawFilter}
                  onClearCaselawLawFilter={() => setCaselawLawFilter(null)}
                  searchFocusTrigger={searchFocusTrigger}
                  externalSearchQuery={externalSearchQuery}
                  externalSearchSignal={externalSearchSignal}
                  historyRefreshSignal={historyRefreshSignal}
                  mishikoInitialMode={mishikoInitialMode}
                  mishikoTargetMonth={mishikoTargetMonth}
                  mishikoModeSignal={mishikoModeSignal}
                  onClose={() => setSidebarOpen(false)}
                  onSelectLaw={handleSelectLaw}
                  onOpenArticle={(loc, toSide) =>
                    handleOpenArticle(loc, focusedPane, toSide ? 'side' : 'current')
                  }
                  onRemoveBookmark={removeBookmark}
                  onReRunSearch={handleReRunSearchFromHistory}
                  onOpenAiPanel={() => {
                    setInspectorOpen(false);
                    setAiOpen(true);
                    setWorkbenchMode('editor');
                  }}
                  onOpenProjectManager={() => {
                    setProjectManagerCreateOpen(false);
                    setProjectManagerOpen(true);
                  }}
                />
                <div
                  onMouseDown={leftResize.onMouseDown}
                  className={`resize-handle ${leftResize.isDragging ? 'dragging' : ''}`}
                />
              </>
            )}

            {/* Center Workspace: Compliance Workbench | Analytics Dashboard | Multi-Tab Split Editor */}
            {workbenchMode === 'compliance' ? (
              <ComplianceView
                onOpenArticle={(loc, toSide) =>
                  handleOpenArticle(loc, focusedPane, toSide ? 'side' : 'current')
                }
                onOpenLawByPath={handleOpenLawByPath}
                onReturnToEditor={() => setWorkbenchMode('editor')}
              />
            ) : workbenchMode === 'analytics' ? (
              <AnalyticsView
                onOpenArticle={(loc, toSide) =>
                  handleOpenArticle(loc, focusedPane, toSide ? 'side' : 'current')
                }
                onOpenLawByPath={handleOpenLawByPath}
                onOpenMishikoCalendarMonth={(ym) => handleOpenMishikoCalendar(ym)}
                onReturnToEditor={() => setWorkbenchMode('editor')}
              />
            ) : (
              <EditorWorkspace
                leftPane={leftPane}
                rightPane={rightPane}
                splitMode={splitMode}
                focusedPane={focusedPane}
                onFocusPane={setFocusedPane}
                onSelectTab={handleSelectTab}
                onCloseTab={handleCloseTab}
                onUpdateTab={handleUpdateTab}
                onGoBack={handleGoBack}
                onGoForward={handleGoForward}
                isBookmarked={isBookmarked}
                onToggleBookmark={(tab) => {
                  if (tab.kind === 'case' && tab.caseId) {
                    toggleBookmark({
                      kind: 'case',
                      lawPath: '',
                      lawTitle: '',
                      file: '',
                      articleNum: '',
                      caption: null,
                      caseId: tab.caseId,
                      casePath: tab.casePath,
                      court: tab.court,
                      courtGroup: tab.courtGroup,
                      caseNo: tab.caseNo,
                      caseTitle: tab.caseTitle,
                      decisionDate: tab.decisionDate,
                    });
                  } else {
                    toggleBookmark({
                      kind: 'article',
                      lawPath: tab.lawPath,
                      lawTitle: tab.lawTitle,
                      file: tab.file,
                      articleNum: tab.articleNum,
                      caption: tab.caption,
                    });
                  }
                }}
                showBlame={showBlame}
                onToggleBlame={() => setShowBlame((v) => !v)}
                parenMode={parenMode}
                onChangeParenMode={setParenMode}
                diffStyle={diffStyle}
                onChangeDiffStyle={setDiffStyle}
                notes={notes}
                readerPrefs={userPrefs.preferences}
                onOpenArticle={handleOpenArticle}
                onOpenMishikoSidebar={handleOpenMishikoSidebar}
                onOpenCaselawSidebar={handleOpenCaselawSidebar}
                onArticleLoaded={handleArticleLoaded}
                onCaseLoaded={handleCaseLoaded}
                bilingualSubMode={bilingualSubMode}
                bilingualSubModeSignal={bilingualSubModeSignal}
                onAskAiTranslate={handleAskAiTranslate}
                onCloseSplit={() => {
                  setSplitMode(false);
                  setFocusedPane('left');
                }}
              />
            )}

            {/* Resizable Right Dock: AI Legal RAG Assistant OR Right Inspector Panel */}
            {!zenMode && aiOpen && workbenchMode === 'editor' ? (
              <>
                <div
                  onMouseDown={aiResize.onMouseDown}
                  className={`resize-handle ${aiResize.isDragging ? 'dragging' : ''}`}
                />
                <AssistantPanel
                  width={aiResize.width}
                  activeEditorTab={activeEditorTab}
                  activeCaseDetail={matchingActiveCaseDetail}
                  activeProjectId={notes.activeProjectId}
                  activeProjectName={notes.activeProject?.name ?? null}
                  defaultThinkingMode={
                    (userPrefs.preferences.default_thinking_mode as ThinkingMode) || 'balanced'
                  }
                  onChangeDefaultThinkingMode={(mode) =>
                    userPrefs.updatePreferences({ default_thinking_mode: mode })
                  }
                  pendingTrigger={aiTrigger}
                  onClose={() => setAiOpen(false)}
                  onSwitchToInspector={() => {
                    setAiOpen(false);
                    setInspectorOpen(true);
                  }}
                  onOpenLocation={(loc, toSide) =>
                    handleOpenArticle(loc, focusedPane, toSide ? 'side' : 'current')
                  }
                  onChatCompleted={() => {
                    notes.refresh();
                    setHistoryRefreshSignal((n) => n + 1);
                  }}
                />
              </>
            ) : (
              !zenMode &&
              inspectorOpen &&
              workbenchMode === 'editor' && (
                <>
                  <div
                    onMouseDown={rightResize.onMouseDown}
                    className={`resize-handle ${rightResize.isDragging ? 'dragging' : ''}`}
                  />
                  <InspectorPanel
                    width={rightResize.width}
                    activeInspectorTab={inspectorTab}
                    onSelectInspectorTab={setInspectorTab}
                    activeCaseInspectorTab={caseInspectorTab}
                    onSelectCaseInspectorTab={setCaseInspectorTab}
                    activeEditorTab={activeEditorTab}
                    activeLawToc={activeLawToc}
                    activeCaseDetail={matchingActiveCaseDetail}
                    health={health}
                    onClose={() => setInspectorOpen(false)}
                    onOpenArticle={(loc, toSide) =>
                      handleOpenArticle(loc, focusedPane, toSide ? 'side' : 'current')
                    }
                    onOpenCaselawForLaw={handleOpenCaselawForLaw}
                    onOpenDiffInEditor={handleInspectorOpenDiff}
                    onTimeTravelToDate={handleInspectorTimeTravel}
                    onOpenMishikoDiffInEditor={handleInspectorOpenMishikoDiff}
                    onJumpToLine={handleInspectorJumpToLine}
                  />
                </>
              )
            )}
          </div>

          {/* Bottom Legal Linter / Problems Drawer (⌘J) */}
          {!zenMode && (
            <ProblemsDrawer
              open={problemsOpen}
              height={problemsHeight}
              onChangeHeight={setProblemsHeight}
              onClose={() => setProblemsOpen(false)}
              activeLawPath={activeArticleLawPath}
              activeFile={activeArticleFile}
              activeLawTitle={activeArticleLawTitle}
              articleDiagnostics={activeArticleDiagnostics}
              articleDiagnosticsLoading={articleDiagnosticsLoading}
              onJumpToLine={(lineNo) => {
                setWorkbenchMode('editor');
                handleInspectorJumpToLine(lineNo);
              }}
              onOpenArticle={(loc) => handleOpenArticle(loc, focusedPane, 'current')}
              onOpenLawByPath={handleOpenLawByPath}
            />
          )}
        </div>
      </div>

      {/* Bottom IDE Status Bar (hidden in Zen Mode) */}
      {!zenMode && (
        <StatusBar
          health={health}
          activeTab={activeEditorTab}
          revisionCount={activeMetrics.revisions}
          refsCount={activeMetrics.refs}
          defsCount={activeMetrics.defs}
          caseCitedCount={matchingActiveCaseDetail?.cited_statutes.length ?? null}
          caseLineCount={matchingActiveCaseDetail?.lines.length ?? null}
          problemsOpen={problemsOpen}
          articleProblemsCount={articleProblemsCount}
          articleErrorCount={articleErrorCount}
          onToggleProblems={handleToggleProblems}
          onOpenMishikoSidebar={handleOpenMishikoSidebar}
          onOpenCaselawSidebar={handleOpenCaselawSidebar}
          onOpenShortcuts={() => setShortcutsOpen(true)}
        />
      )}

      {/* Command Palette Modal (⌘K / ⌘P) */}
      <CommandPalette
        open={commandPaletteOpen}
        onClose={() => setCommandPaletteOpen(false)}
        theme={theme}
        showBlame={showBlame}
        splitMode={splitMode}
        inspectorOpen={inspectorOpen}
        aiOpen={aiOpen}
        problemsOpen={problemsOpen}
        zenMode={zenMode}
        onToggleTheme={onToggleTheme}
        onToggleBlame={() => setShowBlame((v) => !v)}
        onChangeParenMode={setParenMode}
        onToggleSplit={handleToggleSplit}
        onToggleInspector={handleToggleInspector}
        onToggleAi={handleToggleAi}
        onToggleProblems={handleToggleProblems}
        onToggleZenMode={handleToggleZenMode}
        onOpenBilingualJpen={() => handleOpenBilingualMode('jpen')}
        onOpenComparativeSplit={() => handleOpenBilingualMode('comparative')}
        onOpenMishikoSidebar={handleOpenMishikoSidebar}
        onOpenMishikoCalendar={() => handleOpenMishikoCalendar()}
        onOpenNotesSidebar={handleOpenNotesSidebar}
        onOpenHistorySidebar={handleOpenHistorySidebar}
        onOpenProjectManager={() => {
          setProjectManagerCreateOpen(false);
          setProjectManagerOpen(true);
        }}
        onOpenSecuritySettings={() => {
          setIsInitialSetupPrompt(false);
          setSecurityModalOpen(true);
        }}
        onOpenShortcuts={() => setShortcutsOpen(true)}
        onOpenComplianceWorkbench={() => handleSelectWorkbench('compliance')}
        onOpenAnalyticsWorkbench={() => handleSelectWorkbench('analytics')}
        onOpenCaselawSidebar={handleOpenCaselawSidebar}
        onOpenSearchSidebar={handleOpenGlobalSearch}
        onOpenArticle={(loc) => handleOpenArticle(loc, focusedPane, 'current')}
      />

      {/* Wave 5: Account, 2FA (TOTP) & YubiKey (WebAuthn) Security Settings Modal */}
      <SecuritySettingsModal
        open={securityModalOpen}
        user={authUser}
        authEnabled={authEnabled}
        isInitialSetupPrompt={isInitialSetupPrompt}
        onClose={() => {
          setSecurityModalOpen(false);
          setIsInitialSetupPrompt(false);
        }}
        onUserUpdated={onUserUpdated}
        onLogout={onLogout}
      />

      {/* Wave 5: Project Lifecycle Manager Modal */}
      <ProjectManagerModal
        open={projectManagerOpen}
        notes={notes}
        initialCreateOpen={projectManagerCreateOpen}
        onClose={() => setProjectManagerOpen(false)}
        onProjectSelected={handleSelectProject}
      />

      {/* Wave 5: Keyboard Shortcuts Help Modal (⌘/) */}
      <KeyboardShortcutsModal
        open={shortcutsOpen}
        onClose={() => setShortcutsOpen(false)}
      />
    </div>
  );
}

export function App() {
  const { theme, toggleTheme } = useTheme();
  const [setupStatus, setSetupStatus] = useState<AuthSetupStatusResponse | null>(null);
  const [authLoading, setAuthLoading] = useState(true);
  const [authLoadError, setAuthLoadError] = useState<string | null>(null);
  const [openInitialSetupModal, setOpenInitialSetupModal] = useState(false);

  const checkSetupStatus = useCallback(async () => {
    setAuthLoading(true);
    setAuthLoadError(null);
    try {
      const res = await api.getAuthSetupStatus();
      setSetupStatus(res);
    } catch (err) {
      // Backward compatibility if running against legacy backend without /api/auth
      if (err instanceof ApiError && err.status === 404) {
        setSetupStatus({
          needs_setup: false,
          has_issued_key: false,
          auth_enabled: false,
          authenticated: true,
          user: null,
        });
      } else {
        setAuthLoadError(
          err instanceof Error ? err.message : 'サーバーへの接続を確認できませんでした'
        );
      }
    } finally {
      setAuthLoading(false);
    }
  }, []);

  useEffect(() => {
    checkSetupStatus();
  }, [checkSetupStatus]);

  // Global 401 session expiry handler -> cleanly return to AuthScreen
  useEffect(() => {
    setUnauthorizedHandler(() => {
      clearApiCaches();
      setOpenInitialSetupModal(false);
      setSetupStatus((prev) =>
        prev
          ? {
              ...prev,
              authenticated: false,
              user: null,
            }
          : null
      );
    });
    return () => setUnauthorizedHandler(null);
  }, []);

  const handleAuthenticated = useCallback((user: AuthUserInfo, isFirstSetup: boolean) => {
    clearApiCaches();
    setOpenInitialSetupModal(isFirstSetup);
    setSetupStatus({
      needs_setup: false,
      has_issued_key: false,
      auth_enabled: true,
      authenticated: true,
      user,
    });
  }, []);

  const handleUserUpdated = useCallback((user: AuthUserInfo) => {
    setSetupStatus((prev) =>
      prev
        ? {
            ...prev,
            user,
          }
        : prev
    );
  }, []);

  const handleLogout = useCallback(async () => {
    try {
      await api.logout();
    } catch {
      // ignore logout error
    }
    clearApiCaches();
    setOpenInitialSetupModal(false);
    await checkSetupStatus();
  }, [checkSetupStatus]);

  if (authLoading && !setupStatus) {
    return (
      <div
        className="h-screen w-screen flex flex-col items-center justify-center gap-4 auth-architectural-grid"
        style={{ backgroundColor: 'var(--bg-canvas)', color: 'var(--text-primary)' }}
      >
        <div
          className="w-12 h-12 rounded-xl overflow-hidden border shadow-md"
          style={{ borderColor: 'var(--border-default)' }}
        >
          <LawIdeLogo className="w-full h-full block" />
        </div>
        <div className="flex items-center gap-2 text-xs" style={{ color: 'var(--text-muted)' }}>
          <Loader2 className="w-4 h-4 animate-spin" style={{ color: 'var(--accent-primary)' }} />
          <span>法令 IDE を初期化しています…</span>
        </div>
      </div>
    );
  }

  if (authLoadError && !setupStatus) {
    return (
      <div
        className="h-screen w-screen flex flex-col items-center justify-center gap-4 p-6 auth-architectural-grid"
        style={{ backgroundColor: 'var(--bg-canvas)', color: 'var(--text-primary)' }}
      >
        <div
          className="w-full max-w-sm p-6 rounded-xl border text-center space-y-4"
          style={{
            backgroundColor: 'var(--bg-surface)',
            borderColor: 'var(--border-default)',
            boxShadow: 'var(--shadow-modal)',
          }}
        >
          <div
            className="w-10 h-10 mx-auto rounded-lg overflow-hidden border"
            style={{ borderColor: 'var(--border-default)' }}
          >
            <LawIdeLogo className="w-full h-full block" />
          </div>
          <div className="space-y-1">
            <div className="text-sm font-bold">バックエンドに接続できません</div>
            <p className="text-xs" style={{ color: 'var(--text-muted)' }}>
              {authLoadError}
            </p>
          </div>
          <button
            type="button"
            onClick={checkSetupStatus}
            className="h-8 px-4 rounded-md text-xs font-semibold inline-flex items-center gap-1.5 cursor-pointer"
            style={{
              backgroundColor: 'var(--accent-primary)',
              color: '#0d1117',
            }}
          >
            <RefreshCw className="w-3.5 h-3.5" />
            <span>再試行</span>
          </button>
        </div>
      </div>
    );
  }

  if (setupStatus && setupStatus.auth_enabled && !setupStatus.authenticated) {
    return (
      <AuthScreen
        setupStatus={setupStatus}
        theme={theme}
        onToggleTheme={toggleTheme}
        onAuthenticated={handleAuthenticated}
      />
    );
  }

  return (
    <LawIdeWorkbench
      theme={theme}
      onToggleTheme={toggleTheme}
      authUser={setupStatus?.user ?? null}
      authEnabled={Boolean(setupStatus?.auth_enabled)}
      initialOpenSecuritySetup={openInitialSetupModal}
      onUserUpdated={handleUserUpdated}
      onLogout={handleLogout}
    />
  );
}

export default App;
