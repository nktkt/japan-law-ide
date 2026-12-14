import { useEffect, useRef } from 'react';
import type { PaneState } from '../components/editor/EditorWorkspace';
import type {
  ActivityTab,
  CaseInspectorTab,
  EditorTab,
  EditorViewMode,
  InspectorTab,
  NavLocation,
  ParenDisplayMode,
} from '../types/api';
import { buildWorkspaceQueryString } from '../utils/citationFormatter';

const WORKSPACE_STORAGE_KEY = 'lawide_workspace_v1';
const VALID_MODES: ReadonlySet<string> = new Set(['code', 'diff', 'mishiko', 'graph', 'bilingual']);
const VALID_ACTIVITY: ReadonlySet<string> = new Set([
  'explorer',
  'caselaw',
  'search',
  'mishiko',
  'notes',
  'history',
  'bookmarks',
]);
const VALID_INSPECTOR: ReadonlySet<string> = new Set([
  'symbols',
  'cases',
  'history',
  'mishiko',
  'blame',
]);
const VALID_CASE_INSPECTOR: ReadonlySet<string> = new Set(['statutes', 'outline', 'related']);
const VALID_PAREN: ReadonlySet<string> = new Set(['normal', 'rainbow', 'dim', 'collapse']);
const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;

export const DEFAULT_INITIAL_TAB: EditorTab = {
  id: 'act/1947/049::art-039.md',
  kind: 'article',
  lawPath: 'act/1947/049',
  lawTitle: '労働基準法',
  file: 'art-039.md',
  articleNum: '第三十九条',
  caption: '（年次有給休暇）',
  hasMishiko: false,
  mode: 'code',
  asOfDate: null,
  highlightPara: null,
  highlightLine: null,
};

export interface WorkspaceSnapshot {
  leftPane: PaneState;
  rightPane: PaneState;
  splitMode: boolean;
  focusedPane: 'left' | 'right';
  sidebarOpen: boolean;
  inspectorOpen: boolean;
  activityTab: ActivityTab;
  inspectorTab: InspectorTab;
  caseInspectorTab: CaseInspectorTab;
  showBlame?: boolean;
  parenMode?: ParenDisplayMode;
}

export interface ParsedUrlLocations {
  primary: NavLocation | null;
  split: NavLocation | null;
}

function parseMode(val: string | null): EditorViewMode {
  if (val && VALID_MODES.has(val)) return val as EditorViewMode;
  return 'code';
}

function parseDate(val: string | null): string | null {
  if (val && DATE_RE.test(val.trim())) return val.trim();
  return null;
}

/**
 * Parse URL query parameters into primary and optional split NavLocation.
 * Supported formats:
 * - ?law=act/1947/049&file=art-039.md(&mode=diff|mishiko|graph)(&date=2018-01-01)
 * - ?case=97313
 * - Optional split pane: &split_law=...&split_file=...(&split_mode=...)(&split_date=...) OR &split_case=...
 */
export function parseUrlWorkspaceParams(search: string): ParsedUrlLocations {
  try {
    const sp = new URLSearchParams(search);
    let primary: NavLocation | null = null;
    let split: NavLocation | null = null;

    const caseId = sp.get('case')?.trim();
    const law = sp.get('law')?.trim();
    const file = sp.get('file')?.trim();

    if (caseId) {
      primary = {
        kind: 'case',
        caseId,
      };
    } else if (law && file) {
      primary = {
        kind: 'article',
        lawPath: law,
        file,
        mode: parseMode(sp.get('mode')),
        asOfDate: parseDate(sp.get('date')),
      };
    }

    const splitCase = sp.get('split_case')?.trim();
    const splitLaw = sp.get('split_law')?.trim();
    const splitFile = sp.get('split_file')?.trim();

    if (splitCase) {
      split = {
        kind: 'case',
        caseId: splitCase,
      };
    } else if (splitLaw && splitFile) {
      split = {
        kind: 'article',
        lawPath: splitLaw,
        file: splitFile,
        mode: parseMode(sp.get('split_mode')),
        asOfDate: parseDate(sp.get('split_date')),
      };
    }

    return { primary, split };
  } catch {
    return { primary: null, split: null };
  }
}

export function navLocationToEditorTab(loc: NavLocation): EditorTab {
  if (loc.kind === 'case') {
    return {
      id: `case::${loc.caseId}`,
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
  }
  return {
    id: `${loc.lawPath}::${loc.file}`,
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
    diffSelection: loc.diffSelection,
  };
}

function tabToNavLocation(tab: EditorTab): NavLocation {
  if (tab.kind === 'case' && tab.caseId) {
    return {
      kind: 'case',
      caseId: tab.caseId,
      casePath: tab.casePath,
      court: tab.court,
      courtGroup: tab.courtGroup,
      courtGroupLabel: tab.courtGroupLabel,
      caseNo: tab.caseNo,
      caseTitle: tab.caseTitle,
      decisionDate: tab.decisionDate,
      caseType: tab.caseType,
    };
  }
  return {
    kind: 'article',
    lawPath: tab.lawPath,
    lawTitle: tab.lawTitle,
    file: tab.file,
    articleNum: tab.articleNum,
    caption: tab.caption,
    hasMishiko: tab.hasMishiko,
    mode: tab.mode,
    asOfDate: tab.asOfDate,
  };
}

function makePaneFromTab(tab: EditorTab): PaneState {
  return {
    tabs: [tab],
    activeTabId: tab.id,
    history: [tabToNavLocation(tab)],
    historyIndex: 0,
  };
}

export function makeEmptyPane(): PaneState {
  return {
    tabs: [],
    activeTabId: null,
    history: [],
    historyIndex: -1,
  };
}

function sanitizeTab(raw: unknown): EditorTab | null {
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as Record<string, unknown>;
  if (obj.kind === 'case') {
    const caseId = typeof obj.caseId === 'string' ? obj.caseId.trim() : '';
    if (!caseId) return null;
    return {
      id: `case::${caseId}`,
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
      highlightLine: null,
      caseId,
      casePath: typeof obj.casePath === 'string' ? obj.casePath : undefined,
      court: typeof obj.court === 'string' ? obj.court : undefined,
      courtGroup: typeof obj.courtGroup === 'string' ? obj.courtGroup : undefined,
      courtGroupLabel: typeof obj.courtGroupLabel === 'string' ? obj.courtGroupLabel : undefined,
      caseNo: typeof obj.caseNo === 'string' ? obj.caseNo : undefined,
      caseTitle: typeof obj.caseTitle === 'string' ? obj.caseTitle : undefined,
      decisionDate: typeof obj.decisionDate === 'string' ? obj.decisionDate : null,
      caseType: typeof obj.caseType === 'string' ? obj.caseType : undefined,
    };
  }

  const lawPath = typeof obj.lawPath === 'string' ? obj.lawPath.trim() : '';
  const file = typeof obj.file === 'string' ? obj.file.trim() : '';
  if (!lawPath || !file) return null;

  const mode = typeof obj.mode === 'string' && VALID_MODES.has(obj.mode)
    ? (obj.mode as EditorViewMode)
    : 'code';
  const asOfDate =
    typeof obj.asOfDate === 'string' && DATE_RE.test(obj.asOfDate) ? obj.asOfDate : null;

  return {
    id: `${lawPath}::${file}`,
    kind: 'article',
    lawPath,
    lawTitle: typeof obj.lawTitle === 'string' && obj.lawTitle ? obj.lawTitle : lawPath,
    file,
    articleNum: typeof obj.articleNum === 'string' ? obj.articleNum : '',
    caption: typeof obj.caption === 'string' ? obj.caption : null,
    hasMishiko: Boolean(obj.hasMishiko),
    mode,
    asOfDate,
    highlightPara: null,
    highlightLine: null,
  };
}

function sanitizePane(raw: unknown): PaneState | null {
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as Record<string, unknown>;
  if (!Array.isArray(obj.tabs)) return null;

  const seen = new Set<string>();
  const tabs: EditorTab[] = [];
  for (const item of obj.tabs.slice(0, 20)) {
    const clean = sanitizeTab(item);
    if (clean && !seen.has(clean.id)) {
      seen.add(clean.id);
      tabs.push(clean);
    }
  }

  if (tabs.length === 0) return makeEmptyPane();
  const activeTabId =
    typeof obj.activeTabId === 'string' && seen.has(obj.activeTabId)
      ? obj.activeTabId
      : tabs[0].id;
  const activeTab = tabs.find((t) => t.id === activeTabId) || tabs[0];

  return {
    tabs,
    activeTabId: activeTab.id,
    history: [tabToNavLocation(activeTab)],
    historyIndex: 0,
  };
}

function loadStoredWorkspace(): Partial<WorkspaceSnapshot> | null {
  try {
    const raw = localStorage.getItem(WORKSPACE_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return null;

    const obj = parsed as Record<string, unknown>;
    const leftPane = sanitizePane(obj.leftPane);
    const rightPane = sanitizePane(obj.rightPane) ?? makeEmptyPane();
    const splitMode = Boolean(obj.splitMode) && rightPane.tabs.length > 0;
    const focusedPane: 'left' | 'right' =
      obj.focusedPane === 'right' && splitMode ? 'right' : 'left';

    return {
      leftPane: leftPane && leftPane.tabs.length > 0 ? leftPane : undefined,
      rightPane,
      splitMode,
      focusedPane,
      sidebarOpen: typeof obj.sidebarOpen === 'boolean' ? obj.sidebarOpen : true,
      inspectorOpen: typeof obj.inspectorOpen === 'boolean' ? obj.inspectorOpen : true,
      activityTab:
        typeof obj.activityTab === 'string' && VALID_ACTIVITY.has(obj.activityTab)
          ? (obj.activityTab as ActivityTab)
          : 'explorer',
      inspectorTab:
        typeof obj.inspectorTab === 'string' && VALID_INSPECTOR.has(obj.inspectorTab)
          ? (obj.inspectorTab as InspectorTab)
          : 'symbols',
      caseInspectorTab:
        typeof obj.caseInspectorTab === 'string' && VALID_CASE_INSPECTOR.has(obj.caseInspectorTab)
          ? (obj.caseInspectorTab as CaseInspectorTab)
          : 'statutes',
      showBlame: typeof obj.showBlame === 'boolean' ? obj.showBlame : undefined,
      parenMode:
        typeof obj.parenMode === 'string' && VALID_PAREN.has(obj.parenMode)
          ? (obj.parenMode as ParenDisplayMode)
          : undefined,
    };
  } catch {
    return null;
  }
}

/**
 * Resolve initial workspace state with strict precedence:
 * 1. URL query parameters (?law=&file= or ?case=, + optional &split_*)
 * 2. localStorage (`lawide_workspace_v1`)
 * 3. Default `労働基準法 第三十九条` (`act/1947/049/art-039.md`)
 */
export function resolveInitialWorkspace(): WorkspaceSnapshot {
  const stored = loadStoredWorkspace();
  const basePrefs = {
    sidebarOpen: stored?.sidebarOpen ?? true,
    inspectorOpen: stored?.inspectorOpen ?? true,
    activityTab: stored?.activityTab ?? ('explorer' as ActivityTab),
    inspectorTab: stored?.inspectorTab ?? ('symbols' as InspectorTab),
    caseInspectorTab: stored?.caseInspectorTab ?? ('statutes' as CaseInspectorTab),
    showBlame: stored?.showBlame,
    parenMode: stored?.parenMode,
  };

  const urlLocs =
    typeof window !== 'undefined'
      ? parseUrlWorkspaceParams(window.location.search)
      : { primary: null, split: null };

  // Precedence 1: Explicit URL permalink
  if (urlLocs.primary) {
    const primaryTab = navLocationToEditorTab(urlLocs.primary);
    const leftPane = makePaneFromTab(primaryTab);
    if (urlLocs.split) {
      const splitTab = navLocationToEditorTab(urlLocs.split);
      return {
        ...basePrefs,
        leftPane,
        rightPane: makePaneFromTab(splitTab),
        splitMode: true,
        focusedPane: 'left',
      };
    }
    return {
      ...basePrefs,
      leftPane,
      rightPane: makeEmptyPane(),
      splitMode: false,
      focusedPane: 'left',
    };
  }

  // Precedence 2: Persisted localStorage workspace
  if (stored?.leftPane && stored.leftPane.tabs.length > 0) {
    return {
      ...basePrefs,
      leftPane: stored.leftPane,
      rightPane: stored.rightPane ?? makeEmptyPane(),
      splitMode: stored.splitMode ?? false,
      focusedPane: stored.focusedPane ?? 'left',
    };
  }

  // Precedence 3: Default showcase article
  return {
    ...basePrefs,
    leftPane: makePaneFromTab(DEFAULT_INITIAL_TAB),
    rightPane: makeEmptyPane(),
    splitMode: false,
    focusedPane: 'left',
  };
}

interface UseWorkspacePersistenceOptions {
  leftPane: PaneState;
  rightPane: PaneState;
  splitMode: boolean;
  focusedPane: 'left' | 'right';
  sidebarOpen: boolean;
  inspectorOpen: boolean;
  activityTab: ActivityTab;
  inspectorTab: InspectorTab;
  caseInspectorTab: CaseInspectorTab;
  showBlame: boolean;
  parenMode: ParenDisplayMode;
  onApplyUrlLocations: (locs: ParsedUrlLocations) => void;
}

/**
 * Synchronizes active workspace state with:
 * - Browser URL (replaceState on initial mount / passive updates, pushState on navigation, popstate Back/Forward)
 * - localStorage (`lawide_workspace_v1`)
 */
export function useWorkspacePersistence({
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
  onApplyUrlLocations,
}: UseWorkspacePersistenceOptions): void {
  const isHandlingPopStateRef = useRef(false);
  const lastQueryRef = useRef<string | null>(null);
  const hasMountedRef = useRef(false);
  const applyRef = useRef(onApplyUrlLocations);
  applyRef.current = onApplyUrlLocations;

  const leftActive = leftPane.tabs.find((t) => t.id === leftPane.activeTabId) || null;
  const rightActive = rightPane.tabs.find((t) => t.id === rightPane.activeTabId) || null;

  // 1. Sync URL query string with active tabs
  useEffect(() => {
    if (typeof window === 'undefined') return;

    const nextQuery = buildWorkspaceQueryString(leftActive, rightActive, splitMode);
    const currentQuery = window.location.search || '';

    if (!hasMountedRef.current) {
      hasMountedRef.current = true;
      lastQueryRef.current = nextQuery;
      // Normalize initial URL via replaceState only if URL already had params or stays clean
      if (nextQuery && currentQuery !== nextQuery) {
        const nextUrl = `${window.location.pathname}${nextQuery}${window.location.hash}`;
        window.history.replaceState(null, '', nextUrl);
      }
      return;
    }

    if (isHandlingPopStateRef.current) {
      isHandlingPopStateRef.current = false;
      lastQueryRef.current = nextQuery;
      return;
    }

    if (nextQuery !== lastQueryRef.current) {
      lastQueryRef.current = nextQuery;
      const nextUrl = `${window.location.pathname}${nextQuery}${window.location.hash}`;
      if (nextQuery !== currentQuery) {
        window.history.pushState(null, '', nextUrl);
      }
    }
  }, [
    leftActive?.id,
    leftActive?.mode,
    leftActive?.asOfDate,
    rightActive?.id,
    rightActive?.mode,
    rightActive?.asOfDate,
    splitMode,
  ]);

  // 2. Listen to browser Back / Forward (popstate)
  useEffect(() => {
    if (typeof window === 'undefined') return;

    const handlePopState = () => {
      const locs = parseUrlWorkspaceParams(window.location.search);
      if (locs.primary) {
        isHandlingPopStateRef.current = true;
        lastQueryRef.current = window.location.search || '';
        applyRef.current(locs);
      }
    };

    window.addEventListener('popstate', handlePopState);
    return () => window.removeEventListener('popstate', handlePopState);
  }, []);

  // 3. Persist workspace state to localStorage (`lawide_workspace_v1`)
  useEffect(() => {
    const timer = window.setTimeout(() => {
      try {
        const stripTransient = (tabs: EditorTab[]) =>
          tabs.slice(0, 20).map((t) => ({
            ...t,
            highlightPara: null,
            highlightLine: null,
            highlightNonce: undefined,
            diffSelection: undefined,
          }));

        const payload = {
          version: 1,
          leftPane: {
            tabs: stripTransient(leftPane.tabs),
            activeTabId: leftPane.activeTabId,
          },
          rightPane: {
            tabs: stripTransient(rightPane.tabs),
            activeTabId: rightPane.activeTabId,
          },
          splitMode,
          focusedPane,
          sidebarOpen,
          inspectorOpen,
          activityTab,
          inspectorTab,
          caseInspectorTab,
          showBlame,
          parenMode,
        };
        localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(payload));
      } catch {
        // ignore storage quota errors
      }
    }, 220);

    return () => window.clearTimeout(timer);
  }, [
    leftPane.tabs,
    leftPane.activeTabId,
    rightPane.tabs,
    rightPane.activeTabId,
    splitMode,
    focusedPane,
    sidebarOpen,
    inspectorOpen,
    activityTab,
    inspectorTab,
    caseInspectorTab,
    showBlame,
    parenMode,
  ]);
}
