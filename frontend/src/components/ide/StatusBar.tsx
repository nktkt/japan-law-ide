import {
  AlertTriangle,
  BookOpen,
  Clock,
  Database,
  GitBranch,
  History,
  Keyboard,
  Landmark,
  Languages,
  Link2,
  Loader2,
  Network,
  Sparkles,
} from 'lucide-react';
import type { EditorTab, HealthResponse } from '../../types/api';
import { formatCourtShort } from '../../utils/caselaw';
import { formatNumber } from '../../utils/format';

interface StatusBarProps {
  health: HealthResponse | null;
  activeTab: EditorTab | null;
  revisionCount: number | null;
  refsCount: number | null;
  defsCount: number | null;
  caseCitedCount?: number | null;
  caseLineCount?: number | null;
  problemsOpen: boolean;
  articleProblemsCount: number;
  articleErrorCount: number;
  onToggleProblems: () => void;
  onOpenMishikoSidebar: () => void;
  onOpenCaselawSidebar: () => void;
  onOpenShortcuts?: () => void;
}

export function StatusBar({
  health,
  activeTab,
  revisionCount,
  refsCount,
  defsCount,
  caseCitedCount,
  caseLineCount,
  problemsOpen,
  articleProblemsCount,
  articleErrorCount,
  onToggleProblems,
  onOpenMishikoSidebar,
  onOpenCaselawSidebar,
  onOpenShortcuts,
}: StatusBarProps) {
  const isCaseTab = activeTab?.kind === 'case';
  const isTimeTravel = !isCaseTab && Boolean(activeTab?.asOfDate);
  const isMishikoView = !isCaseTab && activeTab?.mode === 'mishiko';
  const isGraphView = !isCaseTab && activeTab?.mode === 'graph';
  const isBilingualView = !isCaseTab && activeTab?.mode === 'bilingual';

  return (
    <footer
      className="h-6 shrink-0 px-3 border-t flex items-center justify-between text-[11px] select-none font-mono-ide"
      style={{
        backgroundColor: 'var(--bg-surface)',
        borderColor: 'var(--border-default)',
        color: 'var(--text-secondary)',
      }}
    >
      {/* Left: Branch/Mode + Active file path */}
      <div className="flex items-center gap-3 min-w-0">
        <span
          className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-medium shrink-0"
          style={{
            backgroundColor: isCaseTab
              ? 'var(--accent-case-bg)'
              : isBilingualView
                ? 'var(--accent-bilingual-bg)'
                : isGraphView
                  ? 'var(--accent-junyo-bg)'
                  : isTimeTravel
                    ? 'var(--accent-timetravel-bg)'
                    : isMishikoView
                      ? 'var(--accent-mishiko-bg)'
                      : 'var(--bg-hover)',
            color: isCaseTab
              ? 'var(--accent-case)'
              : isBilingualView
                ? 'var(--accent-bilingual)'
                : isGraphView
                  ? 'var(--accent-junyo)'
                  : isTimeTravel
                    ? 'var(--accent-timetravel)'
                    : isMishikoView
                      ? 'var(--accent-mishiko)'
                      : 'var(--text-primary)',
          }}
        >
          {isCaseTab ? (
            <>
              <Landmark className="w-3 h-3" />
              <span>{formatCourtShort(activeTab?.court, activeTab?.courtGroupLabel)}</span>
            </>
          ) : isBilingualView ? (
            <>
              <Languages className="w-3 h-3" />
              <span>bilingual</span>
            </>
          ) : isGraphView ? (
            <>
              <Network className="w-3 h-3" />
              <span>graph</span>
            </>
          ) : isTimeTravel ? (
            <>
              <Clock className="w-3 h-3" />
              <span>{activeTab?.asOfDate}</span>
            </>
          ) : isMishikoView ? (
            <>
              <Sparkles className="w-3 h-3" />
              <span>mishiko</span>
            </>
          ) : (
            <>
              <GitBranch className="w-3 h-3" />
              <span>main</span>
            </>
          )}
        </span>

        {activeTab && (
          <span className="truncate" style={{ color: 'var(--text-muted)' }}>
            {isCaseTab
              ? activeTab.casePath || activeTab.caseId || ''
              : `${activeTab.lawPath}/${activeTab.file}`}
          </span>
        )}

        {/* Problems / Linter Toggle Badge */}
        <button
          type="button"
          onClick={onToggleProblems}
          aria-pressed={problemsOpen}
          title="法令 Linter / 問題パネル切替 (⌘J)"
          className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[10.5px] font-medium shrink-0 cursor-pointer transition-colors"
          style={{
            backgroundColor: problemsOpen
              ? 'var(--note-amber-bg)'
              : articleErrorCount > 0
                ? 'var(--note-rose-bg)'
                : 'transparent',
            color:
              articleErrorCount > 0
                ? 'var(--note-rose)'
                : articleProblemsCount > 0 || problemsOpen
                  ? 'var(--note-amber)'
                  : 'var(--text-secondary)',
          }}
        >
          <AlertTriangle className="w-3 h-3" />
          <span>問題</span>
          <span className="font-semibold">{articleProblemsCount}</span>
          {health && (health.total_diagnostics ?? 0) > 0 && (
            <span className="hidden xl:inline opacity-70">
              / 全{formatNumber(health.total_diagnostics ?? 0)}
            </span>
          )}
        </button>
      </div>

      {/* Right: Metrics & Index Status */}
      <div className="flex items-center gap-3.5 shrink-0">
        {isCaseTab ? (
          <>
            {caseCitedCount !== null && caseCitedCount !== undefined && (
              <span
                className="hidden md:inline-flex items-center gap-1"
                style={{ color: 'var(--accent-ref)' }}
                title="この判例で検出された参照条文数"
              >
                <Link2 className="w-3 h-3" />
                <span>{caseCitedCount} statutes</span>
              </span>
            )}
            {caseLineCount !== null && caseLineCount !== undefined && (
              <span
                className="hidden lg:inline-flex items-center gap-1"
                style={{ color: 'var(--text-muted)' }}
              >
                <span>{caseLineCount} lines</span>
              </span>
            )}
          </>
        ) : (
          <>
            {revisionCount !== null && (
              <span className="hidden sm:inline-flex items-center gap-1" title="この条文の改正履歴数">
                <History className="w-3 h-3 opacity-75" />
                <span>{revisionCount} rev</span>
              </span>
            )}

            {refsCount !== null && (
              <span
                className="hidden md:inline-flex items-center gap-1"
                style={{ color: 'var(--accent-ref)' }}
                title="他条参照の数"
              >
                <Link2 className="w-3 h-3" />
                <span>{refsCount} refs</span>
              </span>
            )}

            {defsCount !== null && (
              <span
                className="hidden md:inline-flex items-center gap-1"
                style={{ color: 'var(--accent-def)' }}
                title="定義語の数"
              >
                <BookOpen className="w-3 h-3" />
                <span>{defsCount} defs</span>
              </span>
            )}
          </>
        )}

        {health && (
          <>
            {health.caselaw_ready && (
              <button
                type="button"
                onClick={onOpenCaselawSidebar}
                className="inline-flex items-center gap-1 hover:underline cursor-pointer"
                style={{ color: 'var(--accent-case)' }}
                title="判例エクスプローラーを開く"
              >
                {health.caselaw_index_ready === false ? (
                  <>
                    <Loader2 className="w-3 h-3 animate-spin" />
                    <span>判例インデックス構築中…</span>
                  </>
                ) : (
                  <>
                    <Landmark className="w-3 h-3" />
                    <span>判例: {formatNumber(health.total_cases ?? 0)}件</span>
                  </>
                )}
              </button>
            )}

            <button
              type="button"
              onClick={onOpenMishikoSidebar}
              className="inline-flex items-center gap-1 hover:underline cursor-pointer"
              style={{ color: 'var(--accent-mishiko)' }}
              title="施行予定（mishikoブランチ）の未施行改正を見る"
            >
              <Sparkles className="w-3 h-3" />
              <span>
                mishiko: {formatNumber(health.mishiko_laws_count)}法令 /{' '}
                {formatNumber(health.mishiko_articles_count)}条
              </span>
            </button>

            <span
              className="inline-flex items-center gap-1"
              style={{
                color: health.index_ready ? 'var(--diff-add-text)' : 'var(--accent-def)',
              }}
              title={
                health.index_ready
                  ? 'PostgreSQL PGroonga 全文検索インデックス準備完了'
                  : '全文検索インデックスをバックグラウンド構築中'
              }
            >
              {health.index_ready ? (
                <Database className="w-3 h-3" />
              ) : (
                <Loader2 className="w-3 h-3 animate-spin" />
              )}
              <span className="hidden sm:inline">
                {health.index_ready ? 'PGroonga' : 'Indexing…'}
              </span>
            </span>

            {health.crossref_index_ready !== undefined && (
              <span
                className="inline-flex items-center gap-1"
                style={{
                  color: health.crossref_index_ready
                    ? 'var(--accent-junyo)'
                    : 'var(--accent-def)',
                }}
                title={
                  health.crossref_index_ready
                    ? `他法令被参照インデックス準備完了（${formatNumber(health.total_cross_refs ?? 0)}件）`
                    : '他法令被参照インデックスをバックグラウンド構築中'
                }
              >
                {health.crossref_index_ready ? (
                  <Network className="w-3 h-3" />
                ) : (
                  <Loader2 className="w-3 h-3 animate-spin" />
                )}
                <span className="hidden lg:inline">
                  {health.crossref_index_ready ? 'CrossRef' : 'CrossRef…'}
                </span>
              </span>
            )}
          </>
        )}

        {onOpenShortcuts && (
          <button
            type="button"
            onClick={onOpenShortcuts}
            title="キーボードショートカット一覧 (⌘/)"
            className="inline-flex items-center gap-1 hover:opacity-80 cursor-pointer"
            style={{ color: 'var(--text-muted)' }}
          >
            <Keyboard className="w-3 h-3" />
            <span className="hidden xl:inline">⌘/</span>
          </button>
        )}
      </div>
    </footer>
  );
}
