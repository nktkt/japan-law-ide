import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Info,
  Loader2,
  Search,
  ShieldCheck,
  X,
  XCircle,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  ArticleDiagnosticsResponse,
  DiagnosticSeverity,
  GlobalDiagnosticItem,
  GlobalDiagnosticsResponse,
  NavLocation,
} from '../../types/api';
import { formatArticleLabel, formatNumber } from '../../utils/format';

interface ProblemsDrawerProps {
  open: boolean;
  height: number;
  onChangeHeight: (height: number) => void;
  onClose: () => void;
  activeLawPath: string | null;
  activeFile: string | null;
  activeLawTitle: string | null;
  articleDiagnostics: ArticleDiagnosticsResponse | null;
  articleDiagnosticsLoading: boolean;
  onJumpToLine: (lineNo: number) => void;
  onOpenArticle: (loc: NavLocation) => void;
  onOpenLawByPath: (lawPath: string, lawTitle: string) => void;
}

function formatReviewVerdict(verdict?: string | null): string {
  if (!verdict) return '検証済';
  switch (verdict) {
    case 'drafting_error':
      return '起草ミス確認';
    case 'lawful':
      return '問題なし';
    case 'artefact':
      return '検出誤差';
    case 'rebutted':
      return '該当なし';
    default:
      return verdict;
  }
}

const GRADE_STYLES: Record<
  'A' | 'B' | 'C' | 'D',
  { color: string; bg: string; border: string; desc: string }
> = {
  A: {
    color: 'var(--note-emerald)',
    bg: 'var(--note-emerald-bg)',
    border: 'var(--note-emerald-border)',
    desc: '簡明',
  },
  B: {
    color: 'var(--note-sky)',
    bg: 'var(--note-sky-bg)',
    border: 'var(--note-sky-border)',
    desc: '標準',
  },
  C: {
    color: 'var(--note-amber)',
    bg: 'var(--note-amber-bg)',
    border: 'var(--note-amber-border)',
    desc: 'やや複雑',
  },
  D: {
    color: 'var(--note-rose)',
    bg: 'var(--note-rose-bg)',
    border: 'var(--note-rose-border)',
    desc: '高複雑度',
  },
};

function SeverityIcon({ severity }: { severity: DiagnosticSeverity }) {
  if (severity === 'error') {
    return <XCircle className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--note-rose)' }} />;
  }
  if (severity === 'warning') {
    return (
      <AlertTriangle className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--note-amber)' }} />
    );
  }
  return <Info className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--note-sky)' }} />;
}

export function ProblemsDrawer({
  open,
  height,
  onChangeHeight,
  onClose,
  activeLawPath,
  activeFile,
  activeLawTitle,
  articleDiagnostics,
  articleDiagnosticsLoading,
  onJumpToLine,
  onOpenArticle,
  onOpenLawByPath,
}: ProblemsDrawerProps) {
  const [activeTab, setActiveTab] = useState<'article' | 'global'>('article');

  // Global diagnostics filters & pagination
  const [globalData, setGlobalData] = useState<GlobalDiagnosticsResponse | null>(null);
  const [globalLoading, setGlobalLoading] = useState(false);
  const [categoryFilter, setCategoryFilter] = useState<string>('');
  const [severityFilter, setSeverityFilter] = useState<string>('');
  const [reviewedOnly, setReviewedOnly] = useState(false);
  const [searchInput, setSearchInput] = useState('');
  const [debouncedQuery, setDebouncedQuery] = useState('');
  const [offset, setOffset] = useState(0);
  const limit = 50;

  // Vertical resize dragging
  const [dragging, setDragging] = useState(false);
  const dragStartRef = useRef<{ y: number; startHeight: number } | null>(null);

  const handleResizeStart = useCallback(
    (e: React.MouseEvent) => {
      e.preventDefault();
      setDragging(true);
      dragStartRef.current = { y: e.clientY, startHeight: height };

      const onMove = (ev: MouseEvent) => {
        if (!dragStartRef.current) return;
        const delta = dragStartRef.current.y - ev.clientY;
        const next = Math.max(160, Math.min(480, dragStartRef.current.startHeight + delta));
        onChangeHeight(next);
      };

      const onUp = () => {
        setDragging(false);
        dragStartRef.current = null;
        window.removeEventListener('mousemove', onMove);
        window.removeEventListener('mouseup', onUp);
      };

      window.addEventListener('mousemove', onMove);
      window.addEventListener('mouseup', onUp);
    },
    [height, onChangeHeight]
  );

  useEffect(() => {
    const t = setTimeout(() => {
      setDebouncedQuery(searchInput.trim());
      setOffset(0);
    }, 220);
    return () => clearTimeout(t);
  }, [searchInput]);

  // Fetch global diagnostics when drawer is open (especially on global tab, or once for badge count)
  useEffect(() => {
    if (!open) return;
    if (activeTab !== 'global' && globalData !== null) return;

    const controller = new AbortController();
    setGlobalLoading(true);
    api
      .getDiagnosticsOverview(
        {
          category: categoryFilter || undefined,
          severity: severityFilter || undefined,
          reviewed_only: reviewedOnly || undefined,
          q: debouncedQuery || undefined,
          limit,
          offset,
        },
        controller.signal
      )
      .then((res) => setGlobalData(res))
      .catch(() => {})
      .finally(() => setGlobalLoading(false));

    return () => controller.abort();
  }, [open, activeTab, categoryFilter, severityFilter, reviewedOnly, debouncedQuery, offset]);

  if (!open) return null;

  const articleTotal = articleDiagnostics
    ? articleDiagnostics.error_count +
      articleDiagnostics.warning_count +
      articleDiagnostics.info_count
    : 0;

  const handleOpenGlobalRow = (item: GlobalDiagnosticItem) => {
    if (!item.file) {
      onOpenLawByPath(item.law_path, item.law_title || item.law_path);
      return;
    }
    onOpenArticle({
      kind: 'article',
      lawPath: item.law_path,
      lawTitle: item.law_title || item.law_path,
      file: item.file,
      articleNum: item.article_num || undefined,
      highlightLine: item.line_no ?? null,
      mode: 'code',
    });
  };

  return (
    <section
      className="shrink-0 flex flex-col border-t select-none"
      style={{
        height: `${height}px`,
        backgroundColor: 'var(--bg-surface)',
        borderColor: 'var(--border-default)',
      }}
    >
      {/* Top Vertical Resize Handle */}
      <div
        onMouseDown={handleResizeStart}
        className={`resize-handle-v ${dragging ? 'dragging' : ''}`}
      />

      {/* Drawer Tab Header */}
      <div
        className="h-8 px-3 border-b flex items-center justify-between gap-2 shrink-0"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="flex items-center gap-1 min-w-0">
          <button
            type="button"
            onClick={() => setActiveTab('article')}
            className="h-7 px-2.5 rounded-t text-[11px] font-semibold inline-flex items-center gap-1.5 cursor-pointer border-b-2 transition-colors"
            style={{
              borderBottomColor:
                activeTab === 'article' ? 'var(--accent-primary)' : 'transparent',
              color: activeTab === 'article' ? 'var(--text-primary)' : 'var(--text-muted)',
            }}
          >
            <span>この条文の診断</span>
            <span
              className="font-mono-ide text-[10px] px-1.5 py-0 rounded-full"
              style={{
                backgroundColor:
                  articleTotal > 0 ? 'var(--note-amber-bg)' : 'var(--bg-hover)',
                color: articleTotal > 0 ? 'var(--note-amber)' : 'var(--text-muted)',
              }}
            >
              {articleTotal}
            </span>
          </button>

          <button
            type="button"
            onClick={() => setActiveTab('global')}
            className="h-7 px-2.5 rounded-t text-[11px] font-semibold inline-flex items-center gap-1.5 cursor-pointer border-b-2 transition-colors"
            style={{
              borderBottomColor:
                activeTab === 'global' ? 'var(--accent-primary)' : 'transparent',
              color: activeTab === 'global' ? 'var(--text-primary)' : 'var(--text-muted)',
            }}
          >
            <span>全法令の脆弱性フラグ</span>
            {globalData && (
              <span
                className="font-mono-ide text-[10px] px-1.5 py-0 rounded-full"
                style={{
                  backgroundColor: 'var(--bg-hover)',
                  color: 'var(--text-secondary)',
                }}
              >
                {formatNumber(globalData.total_flags)}件
              </span>
            )}
          </button>

          {activeTab === 'article' && activeLawTitle && activeFile && (
            <span
              className="hidden md:inline text-[10.5px] font-mono-ide truncate ml-2"
              style={{ color: 'var(--text-muted)' }}
            >
              {activeLawTitle} {formatArticleLabel(articleDiagnostics?.article_num, activeFile)}
            </span>
          )}
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <kbd
            className="hidden sm:inline font-mono-ide text-[10px] px-1.5 py-0.2 rounded border"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-muted)',
            }}
          >
            ⌘J
          </kbd>
          <button
            type="button"
            onClick={onClose}
            title="問題パネルを閉じる (⌘J)"
            className="p-1 rounded hover:bg-white/10 cursor-pointer"
            style={{ color: 'var(--text-muted)' }}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Tab Body */}
      {activeTab === 'article' ? (
        <div className="flex-1 flex flex-col min-h-0 overflow-hidden">
          {!activeLawPath || !activeFile ? (
            <div
              className="flex-1 flex items-center justify-center text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              法令の条文タブを開くと構造 Linter と脆弱性診断が表示されます
            </div>
          ) : articleDiagnosticsLoading && !articleDiagnostics ? (
            <div
              className="flex-1 flex items-center justify-center gap-2 text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              <Loader2 className="w-4 h-4 animate-spin" />
              <span>条文の複雑度・脆弱性フラグを解析中…</span>
            </div>
          ) : articleDiagnostics ? (
            <>
              {/* Metrics Strip */}
              <div
                className="px-3 py-1.5 border-b flex items-center gap-3 flex-wrap text-[11px] shrink-0"
                style={{
                  backgroundColor: 'var(--bg-gutter)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                {(() => {
                  const g = GRADE_STYLES[articleDiagnostics.metrics.complexity_grade] || GRADE_STYLES.B;
                  return (
                    <span
                      className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded border font-semibold"
                      style={{
                        backgroundColor: g.bg,
                        borderColor: g.border,
                        color: g.color,
                      }}
                    >
                      <span>可読性グレード</span>
                      <span className="font-mono-ide text-xs font-extrabold">
                        {articleDiagnostics.metrics.complexity_grade}
                      </span>
                      <span className="text-[10px] opacity-85">({g.desc})</span>
                    </span>
                  );
                })()}

                <div className="inline-flex items-center gap-1.5 font-mono-ide">
                  <span style={{ color: 'var(--text-muted)' }}>複雑度</span>
                  <span className="font-semibold" style={{ color: 'var(--text-primary)' }}>
                    {articleDiagnostics.metrics.complexity_score}/100
                  </span>
                  <span
                    className="w-16 h-1.5 rounded-full overflow-hidden inline-block"
                    style={{ backgroundColor: 'var(--bg-hover)' }}
                  >
                    <span
                      className="block h-full rounded-full"
                      style={{
                        width: `${Math.min(100, articleDiagnostics.metrics.complexity_score)}%`,
                        backgroundColor:
                          GRADE_STYLES[articleDiagnostics.metrics.complexity_grade].color,
                      }}
                    />
                  </span>
                </div>

                <span className="font-mono-ide" style={{ color: 'var(--text-secondary)' }}>
                  最大括弧深度:{' '}
                  <strong style={{ color: 'var(--text-primary)' }}>
                    {articleDiagnostics.metrics.max_paren_depth}
                  </strong>
                </span>

                <span className="font-mono-ide" style={{ color: 'var(--text-secondary)' }}>
                  未解決参照:{' '}
                  <strong
                    style={{
                      color:
                        articleDiagnostics.metrics.unresolved_ref_count > 0
                          ? 'var(--note-amber)'
                          : 'var(--text-primary)',
                    }}
                  >
                    {articleDiagnostics.metrics.unresolved_ref_count}
                  </strong>
                  /{articleDiagnostics.metrics.ref_count}
                </span>

                <span className="font-mono-ide" style={{ color: 'var(--text-secondary)' }}>
                  脆弱性フラグ:{' '}
                  <strong
                    style={{
                      color:
                        articleDiagnostics.vulnerability_count > 0
                          ? 'var(--note-rose)'
                          : 'var(--note-emerald)',
                    }}
                  >
                    {articleDiagnostics.vulnerability_count}件
                  </strong>
                </span>

                <span
                  className="font-mono-ide hidden xl:inline ml-auto"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {formatNumber(articleDiagnostics.metrics.char_count)}字 ·{' '}
                  {articleDiagnostics.metrics.paragraph_count}項
                </span>
              </div>

              {/* Diagnostic List */}
              <div className="flex-1 overflow-y-auto divide-y" style={{ borderColor: 'var(--border-subtle)' }}>
                {articleDiagnostics.items.length === 0 ? (
                  <div
                    className="py-8 flex items-center justify-center gap-2 text-xs"
                    style={{ color: 'var(--note-emerald)' }}
                  >
                    <CheckCircle2 className="w-4 h-4" />
                    <span>この条文では構造上の問題・脆弱性フラグは検出されませんでした</span>
                  </div>
                ) : (
                  articleDiagnostics.items.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => {
                        if (item.line_no) onJumpToLine(item.line_no);
                      }}
                      className="w-full text-left px-3 py-2 flex items-start gap-2.5 text-xs hover:bg-white/5 cursor-pointer transition-colors"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    >
                      <div className="mt-0.5">
                        <SeverityIcon severity={item.severity} />
                      </div>
                      <div className="flex-1 min-w-0 space-y-0.5">
                        <div className="flex items-center gap-1.5 flex-wrap">
                          <span
                            className="text-[10px] px-1.5 py-0.2 rounded font-semibold"
                            style={{
                              backgroundColor:
                                item.source === 'vulnerability'
                                  ? 'var(--note-rose-bg)'
                                  : 'var(--bg-hover)',
                              color:
                                item.source === 'vulnerability'
                                  ? 'var(--note-rose)'
                                  : 'var(--text-secondary)',
                            }}
                          >
                            {item.category_label || item.category}
                          </span>
                          {item.reviewed && (
                            <span
                              className="inline-flex items-center gap-0.5 text-[10px] px-1.5 py-0.2 rounded font-semibold border"
                              style={{
                                backgroundColor: 'var(--note-violet-bg)',
                                borderColor: 'var(--note-violet-border)',
                                color: 'var(--note-violet)',
                              }}
                              title={item.review_note || undefined}
                            >
                              <ShieldCheck className="w-2.5 h-2.5" />
                              <span>{formatReviewVerdict(item.review_verdict)}</span>
                            </span>
                          )}
                          <span style={{ color: 'var(--text-primary)' }}>{item.message}</span>
                        </div>
                        {(item.snippet || item.review_note) && (
                          <div
                            className="text-[11px] truncate"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {item.review_note || item.snippet}
                          </div>
                        )}
                      </div>
                      {item.line_no !== null && (
                        <span
                          className="font-mono-ide text-[10.5px] px-1.5 py-0.5 rounded shrink-0"
                          style={{
                            backgroundColor: 'var(--bg-canvas)',
                            color: 'var(--accent-ref)',
                          }}
                        >
                          L{item.line_no}
                        </span>
                      )}
                    </button>
                  ))
                )}
              </div>
            </>
          ) : null}
        </div>
      ) : (
        /* Tab 2: Global Vulnerability Flags Explorer */
        <div className="flex-1 flex flex-col min-h-0 overflow-hidden">
          {/* Filter Toolbar */}
          <div
            className="px-3 py-1.5 border-b space-y-1.5 shrink-0"
            style={{
              backgroundColor: 'var(--bg-gutter)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="flex items-center gap-2 flex-wrap">
              <div className="relative w-56">
                <Search
                  className="w-3.5 h-3.5 absolute left-2 top-1/2 -translate-y-1/2 pointer-events-none"
                  style={{ color: 'var(--text-muted)' }}
                />
                <input
                  type="text"
                  value={searchInput}
                  onChange={(e) => setSearchInput(e.target.value)}
                  placeholder="法令名・問題内容で検索…"
                  className="w-full h-6 pl-7 pr-6 rounded border text-[11px] outline-none"
                  style={{
                    backgroundColor: 'var(--bg-input)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-primary)',
                  }}
                />
                {searchInput && (
                  <button
                    type="button"
                    onClick={() => setSearchInput('')}
                    className="absolute right-1.5 top-1/2 -translate-y-1/2 cursor-pointer"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    <X className="w-3 h-3" />
                  </button>
                )}
              </div>

              {/* Reviewed Only Toggle */}
              <button
                type="button"
                onClick={() => {
                  setReviewedOnly((v) => !v);
                  setOffset(0);
                }}
                aria-pressed={reviewedOnly}
                className="h-6 px-2.5 rounded border text-[11px] font-medium inline-flex items-center gap-1 cursor-pointer transition-colors"
                style={{
                  backgroundColor: reviewedOnly ? 'var(--note-violet-bg)' : 'var(--bg-canvas)',
                  borderColor: reviewedOnly
                    ? 'var(--note-violet-border)'
                    : 'var(--border-default)',
                  color: reviewedOnly ? 'var(--note-violet)' : 'var(--text-secondary)',
                }}
              >
                <ShieldCheck className="w-3 h-3" />
                <span>
                  検証済み (reviewed) のみ
                  {globalData ? ` (${formatNumber(globalData.total_reviewed)})` : ''}
                </span>
              </button>

              {/* Severity quick pills */}
              <div className="flex items-center gap-1">
                {(
                  [
                    ['', '全重要度'],
                    ['error', 'Error'],
                    ['warning', 'Warn'],
                    ['info', 'Info'],
                  ] as const
                ).map(([val, label]) => (
                  <button
                    key={val || 'all'}
                    type="button"
                    onClick={() => {
                      setSeverityFilter(val);
                      setOffset(0);
                    }}
                    className="h-6 px-2 rounded border text-[10.5px] cursor-pointer"
                    style={{
                      backgroundColor:
                        severityFilter === val ? 'var(--bg-active)' : 'var(--bg-canvas)',
                      borderColor:
                        severityFilter === val ? 'var(--accent-primary)' : 'var(--border-subtle)',
                      color:
                        severityFilter === val ? 'var(--text-primary)' : 'var(--text-muted)',
                    }}
                  >
                    {label}
                  </button>
                ))}
              </div>

              {/* Pagination */}
              {globalData && (
                <div className="ml-auto flex items-center gap-1.5 font-mono-ide text-[10.5px]">
                  <span style={{ color: 'var(--text-muted)' }}>
                    {globalData.filtered_total === 0
                      ? '0件'
                      : `${formatNumber(offset + 1)}–${formatNumber(
                          Math.min(offset + limit, globalData.filtered_total)
                        )} / ${formatNumber(globalData.filtered_total)}件`}
                  </span>
                  <button
                    type="button"
                    disabled={offset === 0 || globalLoading}
                    onClick={() => setOffset((o) => Math.max(0, o - limit))}
                    className="p-0.5 rounded border disabled:opacity-30 cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-canvas)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    <ChevronLeft className="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    disabled={offset + limit >= globalData.filtered_total || globalLoading}
                    onClick={() => setOffset((o) => o + limit)}
                    className="p-0.5 rounded border disabled:opacity-30 cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-canvas)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    <ChevronRight className="w-3.5 h-3.5" />
                  </button>
                </div>
              )}
            </div>

            {/* Category Filter Pills */}
            {globalData && globalData.categories.length > 0 && (
              <div className="flex items-center gap-1 overflow-x-auto pb-0.5">
                <button
                  type="button"
                  onClick={() => {
                    setCategoryFilter('');
                    setOffset(0);
                  }}
                  className="px-2 py-0.5 rounded-full border text-[10px] whitespace-nowrap shrink-0 cursor-pointer"
                  style={{
                    backgroundColor: !categoryFilter ? 'var(--bg-active)' : 'var(--bg-canvas)',
                    borderColor: !categoryFilter ? 'var(--accent-primary)' : 'var(--border-subtle)',
                    color: !categoryFilter ? 'var(--text-primary)' : 'var(--text-muted)',
                  }}
                >
                  全カテゴリ ({formatNumber(globalData.total_flags)})
                </button>
                {globalData.categories.map((cat) => {
                  const active = categoryFilter === cat.category;
                  return (
                    <button
                      key={cat.category}
                      type="button"
                      onClick={() => {
                        setCategoryFilter(active ? '' : cat.category);
                        setOffset(0);
                      }}
                      className="px-2 py-0.5 rounded-full border text-[10px] whitespace-nowrap shrink-0 cursor-pointer"
                      style={{
                        backgroundColor: active ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
                        borderColor: active
                          ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                          : 'var(--border-subtle)',
                        color: active ? 'var(--accent-ref)' : 'var(--text-secondary)',
                      }}
                    >
                      {cat.label} ({formatNumber(cat.count)})
                    </button>
                  );
                })}
              </div>
            )}
          </div>

          {/* Global Flags Table */}
          <div className="flex-1 overflow-y-auto">
            {globalLoading && !globalData ? (
              <div
                className="py-8 flex items-center justify-center gap-2 text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                <Loader2 className="w-4 h-4 animate-spin" />
                <span>脆弱性フラグデータベースを読み込み中…</span>
              </div>
            ) : !globalData || globalData.items.length === 0 ? (
              <div className="py-8 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
                条件に一致する脆弱性フラグはありません
              </div>
            ) : (
              <table className="w-full text-left border-collapse text-[11.5px]">
                <thead
                  className="sticky top-0 z-10 text-[10px] uppercase tracking-wider border-b"
                  style={{
                    backgroundColor: 'var(--bg-surface)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-muted)',
                  }}
                >
                  <tr>
                    <th className="py-1.5 pl-3 pr-2 w-8">種別</th>
                    <th className="py-1.5 px-2 w-[260px]">法令・条文</th>
                    <th className="py-1.5 px-2 w-[150px]">カテゴリ</th>
                    <th className="py-1.5 px-2">内容・検証メモ</th>
                    <th className="py-1.5 pl-2 pr-3 w-[110px] text-right">検証状態</th>
                  </tr>
                </thead>
                <tbody className="divide-y" style={{ borderColor: 'var(--border-subtle)' }}>
                  {globalData.items.map((item) => (
                    <tr
                      key={item.id}
                      onClick={() => handleOpenGlobalRow(item)}
                      className="hover:bg-white/5 cursor-pointer transition-colors"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    >
                      <td className="py-1.5 pl-3 pr-2 align-middle">
                        <SeverityIcon severity={item.severity} />
                      </td>
                      <td className="py-1.5 px-2 align-middle max-w-[260px]">
                        <div
                          className="font-semibold truncate"
                          style={{ color: 'var(--text-primary)' }}
                        >
                          {item.law_title || item.law_path}
                        </div>
                        <div
                          className="font-mono-ide text-[10px] truncate"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {item.article_num || item.file || item.law_path}
                          {item.line_no ? ` · L${item.line_no}` : ''}
                        </div>
                      </td>
                      <td className="py-1.5 px-2 align-middle">
                        <span
                          className="inline-block px-1.5 py-0.5 rounded text-[10px] font-medium whitespace-nowrap"
                          style={{
                            backgroundColor: 'var(--bg-hover)',
                            color: 'var(--text-secondary)',
                          }}
                        >
                          {item.category_label || item.category}
                        </span>
                      </td>
                      <td className="py-1.5 px-2 align-middle max-w-0">
                        <div className="truncate" style={{ color: 'var(--text-primary)' }}>
                          {item.message}
                        </div>
                        {(item.review_note || item.snippet) && (
                          <div
                            className="text-[10.5px] truncate"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {item.review_note || item.snippet}
                          </div>
                        )}
                      </td>
                      <td className="py-1.5 pl-2 pr-3 align-middle text-right whitespace-nowrap">
                        {item.reviewed ? (
                          <span
                            className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded text-[10px] font-semibold border"
                            style={{
                              backgroundColor:
                                item.review_verdict?.includes('error') ||
                                item.review_verdict?.includes('drafting')
                                  ? 'var(--note-rose-bg)'
                                  : 'var(--note-violet-bg)',
                              borderColor:
                                item.review_verdict?.includes('error') ||
                                item.review_verdict?.includes('drafting')
                                  ? 'var(--note-rose-border)'
                                  : 'var(--note-violet-border)',
                              color:
                                item.review_verdict?.includes('error') ||
                                item.review_verdict?.includes('drafting')
                                  ? 'var(--note-rose)'
                                  : 'var(--note-violet)',
                            }}
                          >
                            <ShieldCheck className="w-2.5 h-2.5" />
                            <span>{formatReviewVerdict(item.review_verdict)}</span>
                          </span>
                        ) : (
                          <span className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
                            自動検出
                          </span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
