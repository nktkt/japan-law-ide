import { useEffect, useState } from 'react';
import {
  Check,
  ChevronRight,
  Clock,
  FileCode2,
  FileDiff,
  History,
  Landmark,
  Languages,
  Link2,
  Loader2,
  Network,
  RotateCcw,
  Scale,
  Sparkles,
} from 'lucide-react';
import { api } from '../../api/client';
import type { WorkspaceNotesController } from '../../hooks/useWorkspaceNotes';
import type {
  ArticleBlameResponse,
  ArticleResponse,
  BilingualSubMode,
  CaseDetailResponse,
  DefSpan,
  DiffSelection,
  EditorTab,
  EditorViewMode,
  LawTocResponse,
  NavLocation,
  ParenDisplayMode,
  RefSpan,
  RevisionEntry,
  UserPreferences,
} from '../../types/api';
import { buildArticlePermalink } from '../../utils/citationFormatter';
import { formatArticleLabel } from '../../utils/format';
import { ArticleCodeView } from './ArticleCodeView';
import { ArticleDiffView } from './ArticleDiffView';
import { ArticleMishikoView } from './ArticleMishikoView';
import { BilingualCompareView } from './BilingualCompareView';
import { CallGraphView } from './CallGraphView';
import { CaseViewer } from './CaseViewer';
import { TabBar } from './TabBar';

interface EditorPaneProps {
  paneId: 'left' | 'right';
  isFocused: boolean;
  onFocus: () => void;
  tabs: EditorTab[];
  activeTabId: string | null;
  canGoBack: boolean;
  canGoForward: boolean;
  onGoBack: () => void;
  onGoForward: () => void;
  onSelectTab: (tabId: string) => void;
  onCloseTab: (tabId: string) => void;
  onUpdateTab: (tabId: string, patch: Partial<EditorTab>) => void;
  isBookmarked: (tab: EditorTab) => boolean;
  onToggleBookmark: (tab: EditorTab) => void;
  showBlame: boolean;
  onToggleBlame: () => void;
  parenMode: ParenDisplayMode;
  onChangeParenMode: (mode: ParenDisplayMode) => void;
  diffStyle: 'split' | 'unified';
  onChangeDiffStyle: (style: 'split' | 'unified') => void;
  notes?: WorkspaceNotesController;
  readerPrefs?: UserPreferences;
  onOpenArticle: (loc: NavLocation, targetPane?: 'current' | 'side') => void;
  onOpenMishikoSidebar: () => void;
  onOpenCaselawSidebar?: () => void;
  onArticleLoaded?: (article: ArticleResponse, revisions: RevisionEntry[]) => void;
  onCaseLoaded?: (detail: CaseDetailResponse) => void;
  onCloseSplitPane?: () => void;
  bilingualSubMode?: BilingualSubMode;
  bilingualSubModeSignal?: number;
  onAskAiTranslate?: () => void;
}

const SHOWCASE_PRESETS: Array<{
  title: string;
  subtitle: string;
  badge: string;
  loc: NavLocation;
}> = [
  {
    title: '労働基準法 第三十九条',
    subtitle: '年次有給休暇 — 働き方改革を含む豊富な改正履歴・Blame・参照',
    badge: 'おすすめ',
    loc: { lawPath: 'act/1947/049', lawTitle: '労働基準法', file: 'art-039.md', articleNum: '第三十九条' },
  },
  {
    title: '個人情報保護法 第二条',
    subtitle: '定義の宝庫 — 「個人情報」「個人データ」等の静的定義ホバー',
    badge: '定義語',
    loc: { lawPath: 'act/2003/057', lawTitle: '個人情報の保護に関する法律', file: 'art-002.md', articleNum: '第二条' },
  },
  {
    title: '民法 第七百九条',
    subtitle: '不法行為による損害賠償 — 明治29年制定の古典条文',
    badge: '基本法',
    loc: { lawPath: 'act/1896/089', lawTitle: '民法', file: 'art-709.md', articleNum: '第七百九条' },
  },
  {
    title: '日本国憲法 第九条',
    subtitle: '戦争の放棄、戦力及び交戦権の否認',
    badge: '憲法',
    loc: { lawPath: 'constitution/1946', lawTitle: '日本国憲法', file: 'art-009.md', articleNum: '第九条' },
  },
];

export function EditorPane({
  isFocused,
  onFocus,
  tabs,
  activeTabId,
  canGoBack,
  canGoForward,
  onGoBack,
  onGoForward,
  onSelectTab,
  onCloseTab,
  onUpdateTab,
  isBookmarked,
  onToggleBookmark,
  showBlame,
  onToggleBlame,
  parenMode,
  onChangeParenMode,
  diffStyle,
  onChangeDiffStyle,
  notes,
  readerPrefs,
  onOpenArticle,
  onOpenMishikoSidebar,
  onOpenCaselawSidebar,
  onArticleLoaded,
  onCaseLoaded,
  onCloseSplitPane,
  bilingualSubMode = 'jpen',
  bilingualSubModeSignal = 0,
  onAskAiTranslate,
}: EditorPaneProps) {
  const activeTab = tabs.find((t) => t.id === activeTabId) || null;
  const isCaseTab = activeTab?.kind === 'case';

  const [article, setArticle] = useState<ArticleResponse | null>(null);
  const [articleLoading, setArticleLoading] = useState(false);
  const [articleError, setArticleError] = useState<string | null>(null);

  const [blame, setBlame] = useState<ArticleBlameResponse | null>(null);
  const [blameLoading, setBlameLoading] = useState(false);

  const [revisions, setRevisions] = useState<RevisionEntry[]>([]);
  const [historyLoading, setHistoryLoading] = useState(false);

  const [lawToc, setLawToc] = useState<LawTocResponse | null>(null);
  const [dateMenuOpen, setDateMenuOpen] = useState(false);
  const [urlCopied, setUrlCopied] = useState(false);

  // Fetch article data (only for statute tabs, when not in mishiko mode)
  useEffect(() => {
    if (!activeTab || activeTab.kind === 'case') {
      setArticle(null);
      setArticleError(null);
      setArticleLoading(false);
      return;
    }
    if (activeTab.mode === 'mishiko') {
      // Avoid spurious 404 for newly-added mishiko files that don't exist on main yet
      return;
    }

    const controller = new AbortController();
    setArticleLoading(true);
    setArticleError(null);

    api
      .getArticle(
        {
          law: activeTab.lawPath,
          file: activeTab.file,
          date: activeTab.asOfDate,
          branch: 'main',
        },
        controller.signal
      )
      .then((res) => {
        setArticle(res);
        // Backfill richer tab metadata if needed
        if (
          res.law.title !== activeTab.lawTitle ||
          (res.article_num && res.article_num !== activeTab.articleNum) ||
          res.has_mishiko !== activeTab.hasMishiko ||
          res.caption !== activeTab.caption
        ) {
          onUpdateTab(activeTab.id, {
            lawTitle: res.law.title,
            articleNum: res.article_num || activeTab.articleNum,
            caption: res.caption || null,
            hasMishiko: res.has_mishiko,
          });
        }
      })
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setArticleError(err?.message || '条文の取得に失敗しました');
          setArticle(null);
        }
      })
      .finally(() => setArticleLoading(false));

    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeTab?.kind, activeTab?.lawPath, activeTab?.file, activeTab?.asOfDate, activeTab?.mode]);

  // Fetch blame when visible and not time-traveling
  useEffect(() => {
    if (!activeTab || activeTab.kind === 'case' || !showBlame || activeTab.asOfDate || activeTab.mode !== 'code') {
      return;
    }
    const controller = new AbortController();
    setBlameLoading(true);
    api
      .getArticleBlame(activeTab.lawPath, activeTab.file, controller.signal)
      .then((res) => setBlame(res))
      .catch(() => {})
      .finally(() => setBlameLoading(false));
    return () => controller.abort();
  }, [activeTab?.kind, activeTab?.lawPath, activeTab?.file, activeTab?.asOfDate, activeTab?.mode, showBlame]);

  // Fetch revision history (for Time-Travel dropdown, Diff mode, and status bar)
  useEffect(() => {
    if (!activeTab || activeTab.kind === 'case') {
      setRevisions([]);
      return;
    }
    const controller = new AbortController();
    setHistoryLoading(true);
    api
      .getArticleHistory(activeTab.lawPath, activeTab.file, controller.signal)
      .then((res) => setRevisions(res.revisions))
      .catch(() => setRevisions([]))
      .finally(() => setHistoryLoading(false));
    return () => controller.abort();
  }, [activeTab?.kind, activeTab?.lawPath, activeTab?.file]);

  // Fetch Law TOC (for Mishiko empty state quick links)
  useEffect(() => {
    if (!activeTab || activeTab.kind === 'case') {
      setLawToc(null);
      return;
    }
    const controller = new AbortController();
    api
      .getLawToc(activeTab.lawPath, controller.signal)
      .then((res) => setLawToc(res))
      .catch(() => {});
    return () => controller.abort();
  }, [activeTab?.kind, activeTab?.lawPath]);

  // Report loaded article to parent (for StatusBar / Inspector syncing when focused)
  useEffect(() => {
    if (isFocused && !isCaseTab && article && onArticleLoaded) {
      onArticleLoaded(article, revisions);
    }
  }, [isFocused, isCaseTab, article, revisions, onArticleLoaded]);

  const handleJumpRef = (span: RefSpan, openToSide: boolean) => {
    if (!span.resolved || !span.target_law || !span.target_file) return;
    onOpenArticle(
      {
        lawPath: span.target_law,
        lawTitle: span.target_law_title || undefined,
        file: span.target_file,
        highlightPara: span.target_para ?? null,
        asOfDate: activeTab?.asOfDate ?? null,
      },
      openToSide ? 'side' : 'current'
    );
  };

  const handleJumpDef = (span: DefSpan, openToSide: boolean) => {
    if (!span.def_law || !span.def_file) return;
    onOpenArticle(
      {
        lawPath: span.def_law,
        file: span.def_file,
        articleNum: span.def_article_num || undefined,
        highlightPara: span.def_para ?? null,
        asOfDate: activeTab?.asOfDate ?? null,
      },
      openToSide ? 'side' : 'current'
    );
  };

  const handleInspectBlameCommit = (commitSha: string) => {
    if (!activeTab) return;
    const diffSelection: DiffSelection = { toSha: commitSha };
    onUpdateTab(activeTab.id, { mode: 'diff', diffSelection });
  };

  const setMode = (mode: EditorViewMode) => {
    if (!activeTab) return;
    onUpdateTab(activeTab.id, { mode });
  };

  const setAsOfDate = (date: string | null) => {
    if (!activeTab) return;
    onUpdateTab(activeTab.id, { asOfDate: date, mode: 'code' });
    setDateMenuOpen(false);
  };

  const handleCopyPermalink = async () => {
    if (!activeTab || activeTab.kind === 'case') return;
    try {
      const url = buildArticlePermalink({
        lawPath: activeTab.lawPath,
        file: activeTab.file,
        mode: activeTab.mode,
        asOfDate: activeTab.asOfDate,
      });
      await navigator.clipboard.writeText(url);
      setUrlCopied(true);
      setTimeout(() => setUrlCopied(false), 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  const uniqueRevisionDates = Array.from(
    new Set(revisions.map((r) => r.in_force).filter((d): d is string => Boolean(d)))
  );

  return (
    <div
      onMouseDown={onFocus}
      className="flex-1 flex flex-col h-full min-w-0 min-h-0"
      style={{ backgroundColor: 'var(--bg-canvas)' }}
    >
      <TabBar
        tabs={tabs}
        activeTabId={activeTabId}
        isFocusedPane={isFocused}
        canGoBack={canGoBack}
        canGoForward={canGoForward}
        onGoBack={onGoBack}
        onGoForward={onGoForward}
        onSelectTab={onSelectTab}
        onCloseTab={onCloseTab}
        isActiveBookmarked={activeTab ? isBookmarked(activeTab) : false}
        onToggleBookmark={() => {
          if (activeTab) onToggleBookmark(activeTab);
        }}
        onCloseSplitPane={onCloseSplitPane}
      />

      {!activeTab ? (
        /* Welcome / Empty State */
        <div className="flex-1 overflow-y-auto p-8 flex flex-col items-center justify-center">
          <div className="max-w-xl w-full space-y-6">
            <div className="text-center space-y-2">
              <div
                className="w-12 h-12 mx-auto rounded-xl border flex items-center justify-center"
                style={{
                  backgroundColor: 'var(--accent-ref-bg)',
                  borderColor: 'color-mix(in srgb, var(--accent-ref) 35%, transparent)',
                  color: 'var(--accent-ref)',
                }}
              >
                <Scale className="w-6 h-6" />
              </div>
              <h1 className="text-lg font-bold tracking-tight" style={{ color: 'var(--text-primary)' }}>
                法令 IDE — Japan Law Code Viewer
              </h1>
              <p className="text-xs leading-relaxed" style={{ color: 'var(--text-muted)' }}>
                日本の法令と判例をソースコードのように読む開発者向けリーガル IDE。
                参照ホバー・定義ジャンプ・行ごとの Git Blame・時点参照・未施行（mishiko）差分・判例クロスリファレンスを即座に探索できます。
              </p>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
              {SHOWCASE_PRESETS.map((preset) => (
                <button
                  key={
                    preset.loc.kind === 'case'
                      ? preset.loc.caseId
                      : `${preset.loc.lawPath}-${preset.loc.file}`
                  }
                  onClick={() => onOpenArticle(preset.loc, 'current')}
                  className="text-left p-3.5 rounded-lg border transition-all cursor-pointer hover:border-sky-500/60"
                  style={{
                    backgroundColor: 'var(--bg-surface)',
                    borderColor: 'var(--border-default)',
                  }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-semibold" style={{ color: 'var(--text-primary)' }}>
                      {preset.title}
                    </span>
                    <span
                      className="text-[10px] px-1.5 py-0.5 rounded font-medium shrink-0"
                      style={{
                        backgroundColor: 'var(--accent-ref-bg)',
                        color: 'var(--accent-ref)',
                      }}
                    >
                      {preset.badge}
                    </span>
                  </div>
                  <p className="text-[11px] mt-1 leading-relaxed" style={{ color: 'var(--text-muted)' }}>
                    {preset.subtitle}
                  </p>
                </button>
              ))}
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
              <button
                onClick={onOpenMishikoSidebar}
                className="p-3 rounded-lg border flex items-center justify-between text-xs cursor-pointer transition-colors"
                style={{
                  backgroundColor: 'var(--accent-mishiko-bg)',
                  borderColor: 'var(--accent-mishiko-border)',
                  color: 'var(--accent-mishiko)',
                }}
              >
                <span className="flex items-center gap-2 font-semibold truncate">
                  <Sparkles className="w-4 h-4 shrink-0" />
                  <span className="truncate">施行予定（mishiko）を見る</span>
                </span>
                <ChevronRight className="w-4 h-4 shrink-0" />
              </button>

              {onOpenCaselawSidebar && (
                <button
                  onClick={onOpenCaselawSidebar}
                  className="p-3 rounded-lg border flex items-center justify-between text-xs cursor-pointer transition-colors"
                  style={{
                    backgroundColor: 'var(--accent-case-bg)',
                    borderColor: 'var(--accent-case-border)',
                    color: 'var(--accent-case)',
                  }}
                >
                  <span className="flex items-center gap-2 font-semibold truncate">
                    <Landmark className="w-4 h-4 shrink-0" />
                    <span className="truncate">判例エクスプローラーを開く</span>
                  </span>
                  <ChevronRight className="w-4 h-4 shrink-0" />
                </button>
              )}
            </div>
          </div>
        </div>
      ) : isCaseTab ? (
        <CaseViewer
          tab={activeTab}
          isFocused={isFocused}
          notes={notes}
          onUpdateTab={onUpdateTab}
          onOpenLocation={onOpenArticle}
          onCaseLoaded={onCaseLoaded}
        />
      ) : (
        <>
          {/* Breadcrumb + Mode Switcher + Time-Travel Picker */}
          <div
            className="px-3 py-1.5 border-b flex items-center justify-between gap-2 flex-nowrap shrink-0 select-none overflow-x-auto"
            style={{
              backgroundColor: 'var(--bg-elevated)',
              borderColor: 'var(--border-default)',
            }}
          >
            {/* Breadcrumb */}
            <div className="flex items-center gap-1 text-xs min-w-0 flex-1">
              {article?.law.kind_label && (
                <>
                  <span className="shrink-0 hidden 2xl:inline" style={{ color: 'var(--text-muted)' }}>
                    {article.law.kind_label}
                  </span>
                  <ChevronRight className="w-3 h-3 shrink-0 hidden 2xl:inline" style={{ color: 'var(--text-muted)' }} />
                </>
              )}
              <span className="font-medium truncate" style={{ color: 'var(--text-secondary)' }}>
                {activeTab.lawTitle}
              </span>
              <span
                className="font-mono-ide text-[10.5px] hidden 2xl:inline shrink-0"
                style={{ color: 'var(--text-muted)' }}
              >
                ({activeTab.lawPath})
              </span>
              <ChevronRight className="w-3 h-3 shrink-0" style={{ color: 'var(--text-muted)' }} />
              <span className="font-semibold shrink-0 whitespace-nowrap" style={{ color: 'var(--text-primary)' }}>
                {formatArticleLabel(activeTab.articleNum, activeTab.file)}
              </span>
              {activeTab.caption && (
                <span
                  className="truncate hidden 2xl:inline text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {activeTab.caption}
                </span>
              )}
            </div>

            {/* Right Controls: Mode Switcher + Time-Travel Date Picker */}
            <div className="flex items-center gap-1.5 shrink-0">
              {/* Mode Tabs */}
              <div
                className="flex items-center rounded-md border p-0.5 text-[11px] shrink-0"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <button
                  onClick={() => setMode('code')}
                  className="px-2 py-0.5 rounded flex items-center gap-1 transition-colors cursor-pointer whitespace-nowrap"
                  style={{
                    backgroundColor: activeTab.mode === 'code' ? 'var(--bg-active)' : 'transparent',
                    color: activeTab.mode === 'code' ? 'var(--text-primary)' : 'var(--text-muted)',
                    fontWeight: activeTab.mode === 'code' ? 600 : 400,
                  }}
                >
                  <FileCode2 className="w-3 h-3 shrink-0" />
                  <span>本文</span>
                </button>

                <button
                  onClick={() => setMode('diff')}
                  className="px-2 py-0.5 rounded flex items-center gap-1 transition-colors cursor-pointer whitespace-nowrap"
                  style={{
                    backgroundColor: activeTab.mode === 'diff' ? 'var(--bg-active)' : 'transparent',
                    color: activeTab.mode === 'diff' ? 'var(--text-primary)' : 'var(--text-muted)',
                    fontWeight: activeTab.mode === 'diff' ? 600 : 400,
                  }}
                >
                  <FileDiff className="w-3 h-3 shrink-0" />
                  <span>改正Diff</span>
                </button>

                <button
                  onClick={() => setMode('mishiko')}
                  className="px-2 py-0.5 rounded flex items-center gap-1 transition-colors cursor-pointer whitespace-nowrap"
                  style={{
                    backgroundColor:
                      activeTab.mode === 'mishiko' ? 'var(--accent-mishiko-bg)' : 'transparent',
                    color:
                      activeTab.mode === 'mishiko'
                        ? 'var(--accent-mishiko)'
                        : activeTab.hasMishiko
                          ? 'var(--accent-mishiko)'
                          : 'var(--text-muted)',
                    fontWeight: activeTab.mode === 'mishiko' ? 600 : 400,
                  }}
                >
                  <Sparkles className="w-3 h-3 shrink-0" />
                  <span>施行予定</span>
                  {activeTab.hasMishiko && (
                    <span
                      className="w-1.5 h-1.5 rounded-full shrink-0"
                      style={{ backgroundColor: 'var(--accent-mishiko)' }}
                    />
                  )}
                </button>

                <button
                  onClick={() => setMode('graph')}
                  className="px-2 py-0.5 rounded flex items-center gap-1 transition-colors cursor-pointer whitespace-nowrap"
                  style={{
                    backgroundColor:
                      activeTab.mode === 'graph' ? 'var(--accent-junyo-bg)' : 'transparent',
                    color:
                      activeTab.mode === 'graph' ? 'var(--accent-junyo)' : 'var(--text-muted)',
                    fontWeight: activeTab.mode === 'graph' ? 600 : 400,
                  }}
                  title="他法令・政省令・判例を横断するインタラクティブ参照関係グラフ"
                >
                  <Network className="w-3 h-3 shrink-0" />
                  <span>参照グラフ</span>
                </button>

                <button
                  onClick={() => setMode('bilingual')}
                  data-testid="mode-bilingual-btn"
                  className="px-2 py-0.5 rounded flex items-center gap-1 transition-colors cursor-pointer whitespace-nowrap"
                  style={{
                    backgroundColor:
                      activeTab.mode === 'bilingual' ? 'var(--accent-bilingual-bg)' : 'transparent',
                    color:
                      activeTab.mode === 'bilingual'
                        ? 'var(--accent-bilingual)'
                        : 'var(--text-muted)',
                    fontWeight: activeTab.mode === 'bilingual' ? 600 : 400,
                  }}
                  title="日英対訳・MOJ 法令用語辞書 ＆ 比較法スプリット（Global Law）"
                >
                  <Languages className="w-3 h-3 shrink-0" />
                  <span>対訳・比較</span>
                </button>
              </div>

              {/* URL Permalink Copy Button */}
              <button
                type="button"
                onClick={handleCopyPermalink}
                className="h-6 px-1.5 rounded-md border text-[11px] flex items-center gap-1 cursor-pointer transition-colors whitespace-nowrap shrink-0"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: urlCopied
                    ? 'color-mix(in srgb, var(--diff-add-text) 55%, transparent)'
                    : 'var(--border-default)',
                  color: urlCopied ? 'var(--diff-add-text)' : 'var(--text-secondary)',
                }}
                title={urlCopied ? 'URLをコピーしました' : 'この条文のパーマリンクURLをコピー'}
              >
                {urlCopied ? (
                  <Check className="w-3 h-3 shrink-0" style={{ color: 'var(--diff-add-text)' }} />
                ) : (
                  <Link2 className="w-3 h-3 shrink-0" />
                )}
                <span className="hidden 2xl:inline">
                  {urlCopied ? 'URLコピー済' : 'URLコピー'}
                </span>
              </button>

              {/* Time-Travel Date Picker */}
              <div className="relative shrink-0">
                <button
                  onClick={() => setDateMenuOpen((v) => !v)}
                  className="h-6 px-2 rounded-md border text-[11px] font-mono-ide flex items-center gap-1 cursor-pointer whitespace-nowrap"
                  style={{
                    backgroundColor: activeTab.asOfDate
                      ? 'var(--accent-timetravel-bg)'
                      : 'var(--bg-canvas)',
                    borderColor: activeTab.asOfDate
                      ? 'var(--accent-timetravel-border)'
                      : 'var(--border-default)',
                    color: activeTab.asOfDate
                      ? 'var(--accent-timetravel)'
                      : 'var(--text-secondary)',
                  }}
                  title="指定日時点の条文をタイムトラベル表示（時点参照）"
                >
                  <Clock className="w-3 h-3 shrink-0" />
                  <span>{activeTab.asOfDate || '時点参照'}</span>
                </button>

                {dateMenuOpen && (
                  <>
                    <div
                      className="fixed inset-0 z-40"
                      onClick={() => setDateMenuOpen(false)}
                    />
                    <div
                      className="absolute right-0 mt-1.5 w-64 rounded-lg border p-2.5 z-50 space-y-2"
                      style={{
                        backgroundColor: 'var(--bg-elevated)',
                        borderColor: 'var(--border-default)',
                        boxShadow: 'var(--shadow-popover)',
                      }}
                    >
                      <div
                        className="flex items-center justify-between text-[11px] font-semibold"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        <span className="flex items-center gap-1">
                          <History className="w-3.5 h-3.5" style={{ color: 'var(--accent-timetravel)' }} />
                          時点参照（タイムトラベル）
                        </span>
                        {activeTab.asOfDate && (
                          <button
                            onClick={() => setAsOfDate(null)}
                            className="text-[10px] underline cursor-pointer"
                            style={{ color: 'var(--accent-ref)' }}
                          >
                            現行へ戻す
                          </button>
                        )}
                      </div>

                      <input
                        type="date"
                        value={activeTab.asOfDate || ''}
                        onChange={(e) => setAsOfDate(e.target.value || null)}
                        className="w-full h-7 px-2 rounded border text-xs font-mono-ide outline-none"
                        style={{
                          backgroundColor: 'var(--bg-input)',
                          borderColor: 'var(--border-default)',
                          color: 'var(--text-primary)',
                        }}
                      />

                      {uniqueRevisionDates.length > 0 && (
                        <div className="space-y-1">
                          <div
                            className="text-[10px] font-medium"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            この条文の施行日履歴（クリックで切替）
                          </div>
                          <div className="max-h-40 overflow-y-auto space-y-0.5">
                            <button
                              onClick={() => setAsOfDate(null)}
                              className="w-full text-left px-2 py-1 rounded text-[11px] flex items-center justify-between cursor-pointer hover:bg-white/5"
                              style={{
                                backgroundColor: !activeTab.asOfDate
                                  ? 'var(--accent-ref-bg)'
                                  : 'transparent',
                                color: !activeTab.asOfDate
                                  ? 'var(--accent-ref)'
                                  : 'var(--text-secondary)',
                              }}
                            >
                              <span>現行法（最新）</span>
                              <span className="font-mono-ide text-[10px]">HEAD</span>
                            </button>
                            {uniqueRevisionDates.map((d) => (
                              <button
                                key={d}
                                onClick={() => setAsOfDate(d)}
                                className="w-full text-left px-2 py-1 rounded text-[11px] font-mono-ide flex items-center justify-between cursor-pointer hover:bg-white/5"
                                style={{
                                  backgroundColor:
                                    activeTab.asOfDate === d
                                      ? 'var(--accent-timetravel-bg)'
                                      : 'transparent',
                                  color:
                                    activeTab.asOfDate === d
                                      ? 'var(--accent-timetravel)'
                                      : 'var(--text-secondary)',
                                }}
                              >
                                <span>{d}</span>
                                <span className="text-[10px] opacity-60">施行</span>
                              </button>
                            ))}
                          </div>
                        </div>
                      )}
                    </div>
                  </>
                )}
              </div>
            </div>
          </div>

          {/* Time-Travel Amber Banner */}
          {activeTab.asOfDate && activeTab.mode === 'code' && (
            <div
              className="px-4 py-2 border-b flex items-center justify-between gap-2 flex-wrap text-xs shrink-0"
              style={{
                backgroundColor: 'var(--accent-timetravel-bg)',
                borderColor: 'var(--accent-timetravel-border)',
                color: 'var(--accent-timetravel)',
              }}
            >
              <span className="flex items-center gap-2 font-medium">
                <Clock className="w-3.5 h-3.5 shrink-0" />
                <span>
                  <strong className="font-mono-ide">{activeTab.asOfDate}</strong>{' '}
                  時点の条文を表示中（タイムトラベル）
                </span>
              </span>
              <div className="flex items-center gap-2">
                <button
                  onClick={() =>
                    onUpdateTab(activeTab.id, {
                      mode: 'diff',
                      diffSelection: { fromDate: activeTab.asOfDate || undefined },
                    })
                  }
                  className="px-2 py-0.5 rounded border text-[11px] font-medium cursor-pointer"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--accent-timetravel-border)',
                    color: 'var(--accent-timetravel)',
                  }}
                >
                  現行との差分を見る
                </button>
                <button
                  onClick={() => setAsOfDate(null)}
                  className="px-2 py-0.5 rounded text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer"
                  style={{
                    backgroundColor: 'var(--accent-timetravel)',
                    color: '#0d1117',
                  }}
                >
                  <RotateCcw className="w-3 h-3" />
                  <span>現行へ戻る</span>
                </button>
              </div>
            </div>
          )}

          {/* Active Editor Mode Content */}
          <div className="flex-1 min-h-0 flex flex-col">
            {activeTab.mode === 'code' ? (
              articleLoading ? (
                <div
                  className="flex-1 flex items-center justify-center gap-2 text-xs"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <Loader2 className="w-4 h-4 animate-spin" />
                  <span>条文を解析中…</span>
                </div>
              ) : articleError ? (
                <div className="flex-1 flex flex-col items-center justify-center p-8 text-center space-y-3">
                  <div className="text-sm font-semibold" style={{ color: 'var(--diff-del-text)' }}>
                    条文を読み込めませんでした
                  </div>
                  <p className="text-xs max-w-md" style={{ color: 'var(--text-muted)' }}>
                    {articleError}
                  </p>
                  {activeTab.asOfDate && (
                    <button
                      onClick={() => setAsOfDate(null)}
                      className="px-3 py-1.5 rounded-md text-xs font-medium cursor-pointer"
                      style={{
                        backgroundColor: 'var(--accent-ref-bg)',
                        color: 'var(--accent-ref)',
                      }}
                    >
                      現行の条文を表示する
                    </button>
                  )}
                  {activeTab.hasMishiko && (
                    <button
                      onClick={() => setMode('mishiko')}
                      className="px-3 py-1.5 rounded-md text-xs font-medium cursor-pointer"
                      style={{
                        backgroundColor: 'var(--accent-mishiko-bg)',
                        color: 'var(--accent-mishiko)',
                      }}
                    >
                      施行予定（mishiko）の差分を見る
                    </button>
                  )}
                </div>
              ) : article ? (
                <ArticleCodeView
                  article={article}
                  blame={blame}
                  blameLoading={blameLoading}
                  showBlame={showBlame}
                  onToggleBlame={onToggleBlame}
                  parenMode={parenMode}
                  onChangeParenMode={onChangeParenMode}
                  highlightPara={activeTab.highlightPara}
                  highlightLine={activeTab.highlightLine}
                  highlightNonce={activeTab.highlightNonce}
                  notes={notes}
                  readerPrefs={readerPrefs}
                  onJumpRef={handleJumpRef}
                  onJumpDef={handleJumpDef}
                  onInspectBlameCommit={handleInspectBlameCommit}
                  onSwitchToMishiko={() => setMode('mishiko')}
                />
              ) : null
            ) : activeTab.mode === 'diff' ? (
              <ArticleDiffView
                lawPath={activeTab.lawPath}
                file={activeTab.file}
                revisions={revisions}
                historyLoading={historyLoading}
                initialSelection={activeTab.diffSelection}
                diffStyle={diffStyle}
                onChangeDiffStyle={onChangeDiffStyle}
              />
            ) : activeTab.mode === 'graph' ? (
              <CallGraphView
                lawPath={activeTab.lawPath}
                file={activeTab.file}
                onOpenArticle={onOpenArticle}
              />
            ) : activeTab.mode === 'bilingual' ? (
              <BilingualCompareView
                lawPath={activeTab.lawPath}
                lawTitle={activeTab.lawTitle}
                file={activeTab.file}
                article={article}
                initialSubMode={bilingualSubMode}
                subModeSignal={bilingualSubModeSignal}
                onOpenArticle={onOpenArticle}
                onSwitchToCode={() => setMode('code')}
                onAskAiTranslate={onAskAiTranslate}
              />
            ) : (
              <ArticleMishikoView
                lawPath={activeTab.lawPath}
                lawTitle={activeTab.lawTitle}
                file={activeTab.file}
                lawToc={lawToc}
                diffStyle={diffStyle}
                onChangeDiffStyle={onChangeDiffStyle}
                onOpenArticle={(loc) => onOpenArticle(loc, 'current')}
              />
            )}
          </div>
        </>
      )}
    </div>
  );
}
