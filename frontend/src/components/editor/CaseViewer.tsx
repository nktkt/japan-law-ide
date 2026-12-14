import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Clock,
  ExternalLink,
  Highlighter,
  Landmark,
  Link2,
  List,
  Loader2,
  Search,
  X,
} from 'lucide-react';
import { api } from '../../api/client';
import type { WorkspaceNotesController } from '../../hooks/useWorkspaceNotes';
import type {
  AnnotationItem,
  CaseCitedStatute,
  CaseDetailResponse,
  CaseLine,
  EditorTab,
  NavLocation,
  RefSpan,
  TextSpan,
} from '../../types/api';
import { getCaseDisplayTitle, getCourtBadgeStyle } from '../../utils/caselaw';
import {
  buildCasePermalink,
  formatCaseMarkdown,
  formatCaseStandard,
} from '../../utils/citationFormatter';
import { formatArticleLabel, safeHttpUrl } from '../../utils/format';
import { getNoteColorStyle } from '../../utils/noteColors';
import { sliceCodePoints } from '../../utils/text';
import { CitationCopyMenu, type CitationCopyOption } from './CitationCopyMenu';
import { HoverPopover, type ActiveHoverState } from './HoverPopover';
import { InlineNoteEditor, InlineNotePillRow } from './InlineNoteEditor';

interface CaseViewerProps {
  tab: EditorTab;
  isFocused: boolean;
  notes?: WorkspaceNotesController;
  onUpdateTab: (tabId: string, patch: Partial<EditorTab>) => void;
  onOpenLocation: (loc: NavLocation, targetPane?: 'current' | 'side') => void;
  onCaseLoaded?: (detail: CaseDetailResponse) => void;
}

function citedStatuteToRefSpan(st: CaseCitedStatute): RefSpan {
  return {
    type: 'reference',
    start: 0,
    end: Array.from(st.text).length,
    text: st.text,
    target_law: st.target_law,
    target_law_title: st.target_law_title,
    target_file: st.target_file,
    target_para: st.target_para,
    target_item: null,
    resolved: st.resolved,
    ref_kind: 'cross_law',
  };
}

interface TextHighlightResult {
  nodes: React.ReactNode[];
  matchCount: number;
}

function renderHighlightedSubstring(
  text: string,
  queryLower: string,
  keyPrefix: string,
  baseMatchIdx: number,
  activeMatchIdx: number
): TextHighlightResult {
  if (!queryLower || !text) {
    return { nodes: [text], matchCount: 0 };
  }
  const lower = text.toLowerCase();
  const nodes: React.ReactNode[] = [];
  let cursor = 0;
  let localCount = 0;

  while (cursor < text.length) {
    const idx = lower.indexOf(queryLower, cursor);
    if (idx === -1) {
      nodes.push(<span key={`${keyPrefix}-t-${cursor}`}>{text.slice(cursor)}</span>);
      break;
    }
    if (idx > cursor) {
      nodes.push(<span key={`${keyPrefix}-t-${cursor}`}>{text.slice(cursor, idx)}</span>);
    }
    const globalIdx = baseMatchIdx + localCount;
    const isActive = globalIdx === activeMatchIdx;
    nodes.push(
      <mark
        key={`${keyPrefix}-m-${idx}`}
        className={isActive ? 'case-find-mark-active' : 'case-find-mark'}
      >
        {text.slice(idx, idx + queryLower.length)}
      </mark>
    );
    localCount++;
    cursor = idx + queryLower.length;
  }

  return { nodes, matchCount: localCount };
}

interface CaseLineTextProps {
  line: CaseLine;
  findQueryLower: string;
  lineMatchOffset: number;
  activeMatchIdx: number;
  onHoverSpan: (span: TextSpan, rect: DOMRect) => void;
  onLeaveSpan: () => void;
  onClickRef: (span: RefSpan, openToSide: boolean) => void;
}

function CaseLineText({
  line,
  findQueryLower,
  lineMatchOffset,
  activeMatchIdx,
  onHoverSpan,
  onLeaveSpan,
  onClickRef,
}: CaseLineTextProps) {
  const segments = useMemo(() => {
    const chars = Array.from(line.text);
    const len = chars.length;
    if (len === 0) return [];

    const safeSpans = [...(line.spans || [])]
      .filter((s) => s.start >= 0 && s.end > s.start && s.end <= len)
      .sort((a, b) => a.start - b.start || b.end - a.end);

    const out: Array<
      | { kind: 'text'; start: number; text: string }
      | { kind: 'span'; start: number; text: string; span: RefSpan }
    > = [];

    let cursor = 0;
    for (const s of safeSpans) {
      if (s.start < cursor) continue;
      if (s.start > cursor) {
        out.push({ kind: 'text', start: cursor, text: sliceCodePoints(chars, cursor, s.start) });
      }
      out.push({
        kind: 'span',
        start: s.start,
        text: sliceCodePoints(chars, s.start, s.end),
        span: s,
      });
      cursor = s.end;
    }
    if (cursor < len) {
      out.push({ kind: 'text', start: cursor, text: sliceCodePoints(chars, cursor, len) });
    }
    return out;
  }, [line.text, line.spans]);

  let runningMatchIdx = lineMatchOffset;

  return (
    <>
      {segments.map((seg, idx) => {
        const key = `${line.line_no}-${seg.kind}-${seg.start}-${idx}`;
        if (seg.kind === 'text') {
          const res = renderHighlightedSubstring(
            seg.text,
            findQueryLower,
            key,
            runningMatchIdx,
            activeMatchIdx
          );
          runningMatchIdx += res.matchCount;
          return <span key={key}>{res.nodes}</span>;
        }

        const span = seg.span;
        const canJumpArticle = Boolean(span.resolved && span.target_law && span.target_file);
        const res = renderHighlightedSubstring(
          seg.text,
          findQueryLower,
          key,
          runningMatchIdx,
          activeMatchIdx
        );
        runningMatchIdx += res.matchCount;

        return (
          <span
            key={key}
            role="button"
            tabIndex={0}
            className={canJumpArticle ? 'span-ref' : 'span-ref-unresolved'}
            onMouseEnter={(e) => onHoverSpan(span, e.currentTarget.getBoundingClientRect())}
            onMouseLeave={onLeaveSpan}
            onClick={(e) => {
              e.stopPropagation();
              if (canJumpArticle) {
                onClickRef(span, e.metaKey || e.ctrlKey);
              } else {
                onHoverSpan(span, e.currentTarget.getBoundingClientRect());
              }
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && canJumpArticle) {
                onClickRef(span, e.metaKey || e.ctrlKey);
              }
            }}
          >
            {res.nodes}
          </span>
        );
      })}
    </>
  );
}

export function CaseViewer({
  tab,
  isFocused,
  notes,
  onUpdateTab,
  onOpenLocation,
  onCaseLoaded,
}: CaseViewerProps) {
  const [detail, setDetail] = useState<CaseDetailResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [urlCopied, setUrlCopied] = useState(false);
  const [timeTravelSync, setTimeTravelSync] = useState(true);
  const [showAllStatutes, setShowAllStatutes] = useState(false);
  const [selectedLine, setSelectedLine] = useState<number | null>(tab.highlightLine);
  const [readProgress, setReadProgress] = useState(0);
  const [editingNote, setEditingNote] = useState<{
    lineNo: number;
    quoteText: string;
    existing: AnnotationItem | null;
  } | null>(null);

  // In-document quick search
  const [findQuery, setFindQuery] = useState('');
  const [activeMatchIdx, setActiveMatchIdx] = useState(0);

  // Debounced HoverPopover state
  const [activeHover, setActiveHover] = useState<ActiveHoverState | null>(null);
  const openTimerRef = useRef<number | null>(null);
  const closeTimerRef = useRef<number | null>(null);
  const lineRefs = useRef<Map<number, HTMLDivElement>>(new Map());

  const caseId = tab.caseId;
  const casePath = tab.casePath;

  // Fetch case detail
  useEffect(() => {
    if (!caseId && !casePath) {
      setDetail(null);
      setError('判例IDが指定されていません');
      setLoading(false);
      return;
    }

    const controller = new AbortController();
    setLoading(true);
    setError(null);
    setShowAllStatutes(false);
    setFindQuery('');
    setActiveMatchIdx(0);
    setActiveHover(null);
    setEditingNote(null);
    setSelectedLine(tab.highlightLine ?? null);

    api
      .getCase({ id: caseId, path: casePath }, controller.signal)
      .then((res) => {
        setDetail(res);
        const c = res.case;
        if (
          c.court !== tab.court ||
          c.case_no !== tab.caseNo ||
          (c.case_name || c.case_no) !== tab.caseTitle ||
          c.decision_date !== tab.decisionDate ||
          c.path !== tab.casePath
        ) {
          onUpdateTab(tab.id, {
            caseId: c.case_id,
            casePath: c.path,
            court: c.court,
            courtGroup: c.court_group,
            courtGroupLabel: c.court_group_label,
            caseNo: c.case_no,
            caseTitle: c.case_name || c.case_no || c.case_id,
            decisionDate: c.decision_date,
            caseType: c.case_type,
          });
        }
      })
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err?.message || '判例本文の取得に失敗しました');
          setDetail(null);
        }
      })
      .finally(() => setLoading(false));

    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [caseId, casePath]);

  // Notify parent when loaded and focused
  useEffect(() => {
    if (isFocused && detail && onCaseLoaded) {
      onCaseLoaded(detail);
    }
  }, [isFocused, detail, onCaseLoaded]);

  // Cleanup hover timers on unmount or switch
  useEffect(() => {
    return () => {
      if (openTimerRef.current) window.clearTimeout(openTimerRef.current);
      if (closeTimerRef.current) window.clearTimeout(closeTimerRef.current);
    };
  }, [caseId]);

  const scrollToLine = useCallback((lineNo: number) => {
    setSelectedLine(lineNo);
    const el = lineRefs.current.get(lineNo);
    if (el) {
      el.scrollIntoView({ block: 'center', behavior: 'smooth' });
    }
  }, []);

  // Scroll when tab.highlightLine or highlightNonce changes
  useEffect(() => {
    if (tab.highlightLine !== null && tab.highlightLine !== undefined && detail) {
      scrollToLine(tab.highlightLine);
    }
  }, [tab.highlightLine, tab.highlightNonce, detail, scrollToLine]);

  // In-document search index
  const findQueryLower = findQuery.trim().toLowerCase();
  const findIndex = useMemo(() => {
    const matches: Array<{ lineNo: number; matchIdx: number }> = [];
    const lineOffsets = new Map<number, number>();
    if (!detail || !findQueryLower) {
      return { total: 0, matches, lineOffsets };
    }
    let total = 0;
    for (const line of detail.lines) {
      lineOffsets.set(line.line_no, total);
      const lower = line.text.toLowerCase();
      let pos = 0;
      while (pos < lower.length) {
        const idx = lower.indexOf(findQueryLower, pos);
        if (idx === -1) break;
        matches.push({ lineNo: line.line_no, matchIdx: total });
        total++;
        pos = idx + findQueryLower.length;
      }
    }
    return { total, matches, lineOffsets };
  }, [detail, findQueryLower]);

  useEffect(() => {
    setActiveMatchIdx(0);
    if (findIndex.matches.length > 0) {
      const firstLine = findIndex.matches[0].lineNo;
      const el = lineRefs.current.get(firstLine);
      if (el) el.scrollIntoView({ block: 'center', behavior: 'smooth' });
    }
  }, [findQueryLower, findIndex.matches]);

  const stepFindMatch = (delta: number) => {
    if (findIndex.total === 0) return;
    const nextIdx = (activeMatchIdx + delta + findIndex.total) % findIndex.total;
    setActiveMatchIdx(nextIdx);
    const target = findIndex.matches[nextIdx];
    if (target) {
      const el = lineRefs.current.get(target.lineNo);
      if (el) el.scrollIntoView({ block: 'center', behavior: 'smooth' });
    }
  };

  const decisionDate = detail?.case.decision_date || null;
  const syncAsOfDate = timeTravelSync && decisionDate ? decisionDate : null;

  const activeCaseIdForNotes = detail?.case.case_id || caseId || null;
  const notesByLine = useMemo(() => {
    const map = new Map<number, AnnotationItem[]>();
    if (!notes || !activeCaseIdForNotes) return map;
    const items = notes.getAnnotationsForTarget('case', null, null, activeCaseIdForNotes);
    for (const item of items) {
      const arr = map.get(item.line_no) || [];
      arr.push(item);
      map.set(item.line_no, arr);
    }
    return map;
  }, [notes, activeCaseIdForNotes]);

  // Hover popover handlers
  const handleHoverSpan = useCallback(
    (span: TextSpan, rect: DOMRect) => {
      if (closeTimerRef.current) {
        window.clearTimeout(closeTimerRef.current);
        closeTimerRef.current = null;
      }
      if (openTimerRef.current) {
        window.clearTimeout(openTimerRef.current);
      }
      openTimerRef.current = window.setTimeout(() => {
        setActiveHover({
          span,
          rect,
          asOfDate: syncAsOfDate,
          compareCurrent: Boolean(syncAsOfDate),
        });
      }, 170);
    },
    [syncAsOfDate]
  );

  const handleLeaveSpan = useCallback(() => {
    if (openTimerRef.current) {
      window.clearTimeout(openTimerRef.current);
      openTimerRef.current = null;
    }
    closeTimerRef.current = window.setTimeout(() => {
      setActiveHover(null);
    }, 180);
  }, []);

  const handleEnterPopover = useCallback(() => {
    if (closeTimerRef.current) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
  }, []);

  const handleLeavePopover = useCallback(() => {
    closeTimerRef.current = window.setTimeout(() => {
      setActiveHover(null);
    }, 150);
  }, []);

  const handleJumpRef = useCallback(
    (span: RefSpan, openToSide: boolean, asOfDateOverride?: string | null) => {
      if (!span.resolved || !span.target_law || !span.target_file) return;
      setActiveHover(null);
      const targetAsOfDate =
        asOfDateOverride !== undefined ? asOfDateOverride : syncAsOfDate;
      onOpenLocation(
        {
          kind: 'article',
          lawPath: span.target_law,
          lawTitle: span.target_law_title || undefined,
          file: span.target_file,
          highlightPara: span.target_para ?? null,
          asOfDate: targetAsOfDate,
        },
        openToSide ? 'side' : 'current'
      );
    },
    [onOpenLocation, syncAsOfDate]
  );

  const handleCompareWithCurrent = useCallback(
    (lawPath: string, file: string, fromDate: string) => {
      setActiveHover(null);
      onOpenLocation(
        {
          kind: 'article',
          lawPath,
          file,
          mode: 'diff',
          diffSelection: { fromDate },
        },
        'current'
      );
    },
    [onOpenLocation]
  );

  const handleCopyPermalink = async () => {
    if (!detail) return;
    try {
      await navigator.clipboard.writeText(buildCasePermalink(detail.case.case_id));
      setUrlCopied(true);
      setTimeout(() => setUrlCopied(false), 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  const citationOptions = useMemo<CitationCopyOption[]>(() => {
    if (!detail) return [];
    const permalink = buildCasePermalink(detail.case.case_id);
    const std = formatCaseStandard(detail);
    return [
      {
        id: 'case-standard',
        label: '判例標準引用',
        description: '裁判所略称・和暦・事件番号・事件名',
        preview: std,
        getText: () => std,
      },
      {
        id: 'case-markdown',
        label: 'Markdown 引用',
        description: '要旨・公式PDF・パーマリンク付き',
        getText: () => formatCaseMarkdown(detail, permalink),
      },
      {
        id: 'case-permalink',
        label: 'URL パーマリンクのみ',
        preview: permalink,
        getText: () => permalink,
      },
      {
        id: 'case-raw',
        label: '全文テキスト',
        description: '判決本文のプレーンテキスト全文',
        getText: () => detail.raw_text,
      },
    ];
  }, [detail]);

  if (loading) {
    return (
      <div
        className="flex-1 flex items-center justify-center gap-2 text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>判例本文と参照条文を解析中…</span>
      </div>
    );
  }

  if (error || !detail) {
    return (
      <div className="flex-1 flex flex-col items-center justify-center p-8 text-center space-y-2">
        <div className="text-sm font-semibold" style={{ color: 'var(--diff-del-text)' }}>
          判例を読み込めませんでした
        </div>
        <p className="text-xs max-w-md" style={{ color: 'var(--text-muted)' }}>
          {error || '指定された裁判例が見つかりませんでした。'}
        </p>
      </div>
    );
  }

  const c = detail.case;
  const courtStyle = getCourtBadgeStyle(c.court_group, c.court, c.court_group_label);
  const displayTitle = getCaseDisplayTitle(c);
  const showSummaryBelow =
    Boolean(c.summary && c.summary.trim()) &&
    Boolean(c.case_name && c.case_name.trim()) &&
    c.summary.trim() !== c.case_name.trim();

  const sortedStatutes = [...detail.cited_statutes].sort((a, b) => {
    if (a.resolved !== b.resolved) return a.resolved ? -1 : 1;
    return b.occurrences - a.occurrences;
  });
  const visibleStatutes = showAllStatutes ? sortedStatutes : sortedStatutes.slice(0, 12);
  const hiddenStatutesCount = sortedStatutes.length - visibleStatutes.length;

  return (
    <div className="flex flex-col flex-1 min-h-0 min-w-0">
      {/* 1. Breadcrumb & Micro-Toolbar Bar */}
      <div
        className="px-3 py-1.5 border-b flex items-center justify-between gap-2 flex-wrap shrink-0 select-none"
        style={{
          backgroundColor: 'var(--bg-elevated)',
          borderColor: 'var(--border-default)',
        }}
      >
        {/* Breadcrumb */}
        <div className="flex items-center gap-1 text-xs min-w-0">
          <span
            className="inline-flex items-center gap-1 font-medium shrink-0"
            style={{ color: 'var(--accent-case)' }}
          >
            <Landmark className="w-3.5 h-3.5" />
            <span>判例</span>
          </span>
          <ChevronRight className="w-3 h-3 shrink-0" style={{ color: 'var(--text-muted)' }} />
          <span className="truncate font-medium" style={{ color: 'var(--text-secondary)' }}>
            {c.court || courtStyle.label}
          </span>
          {c.year && (
            <>
              <ChevronRight className="w-3 h-3 shrink-0" style={{ color: 'var(--text-muted)' }} />
              <span className="font-mono-ide shrink-0" style={{ color: 'var(--text-muted)' }}>
                {c.year}年
              </span>
            </>
          )}
          {c.case_no && (
            <>
              <ChevronRight className="w-3 h-3 shrink-0" style={{ color: 'var(--text-muted)' }} />
              <span
                className="font-mono-ide font-semibold truncate"
                style={{ color: 'var(--text-primary)' }}
              >
                {c.case_no}
              </span>
            </>
          )}
        </div>

        {/* Right Toolbar: Time-Travel Sync + In-Doc Search + Permalink + Citation Copy + Official PDF */}
        <div className="flex items-center gap-1.5 shrink-0 flex-wrap">
          {/* Time-Travel Sync Toggle */}
          <button
            type="button"
            onClick={() => setTimeTravelSync((v) => !v)}
            disabled={!c.decision_date}
            aria-pressed={timeTravelSync && Boolean(c.decision_date)}
            className="h-6 px-2 rounded border inline-flex items-center gap-1 text-[11px] font-medium transition-colors cursor-pointer disabled:opacity-40 disabled:cursor-default"
            style={{
              backgroundColor:
                timeTravelSync && c.decision_date
                  ? 'var(--accent-timetravel-bg)'
                  : 'var(--bg-canvas)',
              borderColor:
                timeTravelSync && c.decision_date
                  ? 'var(--accent-timetravel-border)'
                  : 'var(--border-default)',
              color:
                timeTravelSync && c.decision_date
                  ? 'var(--accent-timetravel)'
                  : 'var(--text-muted)',
            }}
            title={
              c.decision_date
                ? `参照条文を判決日（${c.decision_date}）時点の本文で表示`
                : '判決日が未収録のため時点同期は利用できません'
            }
          >
            <Clock className="w-3 h-3 shrink-0" />
            <span>時点同期</span>
          </button>

          {/* Inline Quick Search */}
          <div
            className="h-6 px-1.5 rounded-md border flex items-center gap-1"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: findQuery ? 'var(--accent-case-border)' : 'var(--border-default)',
            }}
          >
            <Search className="w-3 h-3 shrink-0" style={{ color: 'var(--text-muted)' }} />
            <input
              type="text"
              value={findQuery}
              onChange={(e) => setFindQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  stepFindMatch(e.shiftKey ? -1 : 1);
                } else if (e.key === 'Escape') {
                  setFindQuery('');
                }
              }}
              placeholder="本文内検索…"
              className="w-24 sm:w-32 bg-transparent text-[11px] outline-none"
              style={{ color: 'var(--text-primary)' }}
            />
            {findQuery && (
              <>
                <span
                  className="font-mono-ide text-[10px] shrink-0"
                  style={{
                    color:
                      findIndex.total > 0 ? 'var(--accent-case)' : 'var(--diff-del-text)',
                  }}
                >
                  {findIndex.total > 0 ? `${activeMatchIdx + 1}/${findIndex.total}` : '0件'}
                </span>
                <button
                  type="button"
                  onClick={() => stepFindMatch(-1)}
                  disabled={findIndex.total === 0}
                  title="前の一致 (Shift+Enter)"
                  className="p-0.5 rounded hover:bg-white/10 disabled:opacity-30 cursor-pointer"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <ChevronUp className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => stepFindMatch(1)}
                  disabled={findIndex.total === 0}
                  title="次の一致 (Enter)"
                  className="p-0.5 rounded hover:bg-white/10 disabled:opacity-30 cursor-pointer"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <ChevronDown className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => setFindQuery('')}
                  title="クリア"
                  className="p-0.5 rounded hover:bg-white/10 cursor-pointer"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <X className="w-3 h-3" />
                </button>
              </>
            )}
          </div>

          {/* URL Permalink Copy Button */}
          <button
            type="button"
            onClick={handleCopyPermalink}
            className="h-6 px-2 rounded border inline-flex items-center gap-1 text-[11px] cursor-pointer transition-colors"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: urlCopied
                ? 'color-mix(in srgb, var(--diff-add-text) 55%, transparent)'
                : 'var(--border-default)',
              color: urlCopied ? 'var(--diff-add-text)' : 'var(--text-secondary)',
            }}
            title={urlCopied ? 'URLをコピーしました' : 'この判例のパーマリンクURLをコピー'}
          >
            {urlCopied ? (
              <Check className="w-3 h-3" style={{ color: 'var(--diff-add-text)' }} />
            ) : (
              <Link2 className="w-3 h-3" />
            )}
            <span className="hidden md:inline">
              {urlCopied ? 'URLをコピーしました' : 'URLコピー'}
            </span>
          </button>

          {/* Citation Formatter Dropdown */}
          <CitationCopyMenu options={citationOptions} />

          {/* Official Courts PDF Link */}
          {safeHttpUrl(detail.source_url) && (
            <a
              href={safeHttpUrl(detail.source_url) ?? undefined}
              target="_blank"
              rel="noopener noreferrer"
              className="h-6 px-2 rounded border inline-flex items-center gap-1 text-[11px] transition-colors"
              style={{
                backgroundColor: 'var(--accent-case-bg)',
                borderColor: 'var(--accent-case-border)',
                color: 'var(--accent-case)',
              }}
              title="裁判所公式ページ / PDF を新しいタブで開く"
            >
              <ExternalLink className="w-3 h-3" />
              <span className="hidden sm:inline">公式PDF</span>
            </a>
          )}
        </div>
      </div>

      {/* Subtle Reading Progress Hairline */}
      <div
        className="h-[2px] w-full shrink-0 no-print"
        style={{ backgroundColor: 'var(--border-subtle)' }}
      >
        <div
          className="h-full transition-[width] duration-100"
          style={{
            width: `${readProgress}%`,
            backgroundColor: 'var(--accent-case)',
          }}
        />
      </div>

      {/* Main Scrollable Canvas */}
      <div
        className="flex-1 overflow-y-auto"
        style={{ backgroundColor: 'var(--bg-canvas)' }}
        onScroll={(e) => {
          const el = e.currentTarget;
          const maxScroll = el.scrollHeight - el.clientHeight;
          setReadProgress(maxScroll > 4 ? Math.min(100, (el.scrollTop / maxScroll) * 100) : 0);
        }}
      >
        {/* 2. Judgment Header Card */}
        <div
          className="px-5 py-4 border-b space-y-3"
          style={{
            backgroundColor: 'var(--bg-gutter)',
            borderColor: 'var(--border-default)',
          }}
        >
          {/* Badges + Date + Case No */}
          <div className="flex items-center flex-wrap gap-2">
            <span
              className="px-2 py-0.5 rounded border text-[11px] font-semibold inline-flex items-center gap-1"
              style={{
                backgroundColor: courtStyle.bg,
                borderColor: courtStyle.border,
                color: courtStyle.color,
              }}
            >
              <Landmark className="w-3 h-3" />
              <span>{c.court || courtStyle.label}</span>
            </span>

            {c.decision_date && (
              <span
                className="font-mono-ide text-xs font-medium px-2 py-0.5 rounded border"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                {c.decision_date}
              </span>
            )}

            {c.case_type && (
              <span
                className="px-2 py-0.5 rounded text-[11px] font-medium"
                style={{
                  backgroundColor: 'var(--bg-hover)',
                  color: 'var(--text-secondary)',
                }}
              >
                {c.case_type}
              </span>
            )}

            {c.decision_type && (
              <span
                className="px-2 py-0.5 rounded text-[11px]"
                style={{
                  backgroundColor: 'var(--bg-hover)',
                  color: 'var(--text-muted)',
                }}
              >
                {c.decision_type}
              </span>
            )}

            {c.case_no && (
              <span
                className="font-mono-ide text-[11.5px] ml-auto"
                style={{ color: 'var(--text-secondary)' }}
              >
                {c.case_no}
              </span>
            )}
          </div>

          {/* Case Name & Summary */}
          <div className="space-y-1">
            <h1
              className="text-[16px] font-bold leading-snug tracking-tight"
              style={{ color: 'var(--text-primary)' }}
            >
              {displayTitle}
            </h1>
            {showSummaryBelow && (
              <p
                className="text-xs leading-relaxed line-clamp-3"
                style={{ color: 'var(--text-secondary)' }}
              >
                {c.summary}
              </p>
            )}
          </div>

          {/* Cited Statutes Chip Bar */}
          {sortedStatutes.length > 0 && (
            <div className="space-y-1.5 pt-1">
              <div
                className="flex items-center gap-1.5 flex-wrap text-[10.5px] font-semibold"
                style={{ color: 'var(--text-muted)' }}
              >
                <Link2 className="w-3 h-3" style={{ color: 'var(--accent-ref)' }} />
                <span>参照条文（ホバーでプレビュー・クリックで移動・⌘クリックで分割表示）</span>
                <span className="font-mono-ide">({sortedStatutes.length})</span>
                {syncAsOfDate && (
                  <span
                    className="inline-flex items-center gap-1 px-1.5 py-0 rounded text-[10px] font-mono-ide"
                    style={{
                      backgroundColor: 'var(--accent-timetravel-bg)',
                      color: 'var(--accent-timetravel)',
                    }}
                  >
                    <Clock className="w-2.5 h-2.5" />
                    <span>{syncAsOfDate} 時点で同期中</span>
                  </span>
                )}
              </div>
              <div className="flex flex-wrap gap-1.5">
                {visibleStatutes.map((st, idx) => {
                  const refSpan = citedStatuteToRefSpan(st);
                  const canJumpArticle = Boolean(st.resolved && st.target_law && st.target_file);
                  const chipLabel =
                    st.resolved && st.target_law_title
                      ? `${st.target_law_title} ${
                          st.target_article_num ||
                          (st.target_file ? formatArticleLabel(null, st.target_file) : '')
                        }${st.target_para ? ` 第${st.target_para}項` : ''}`.trim()
                      : st.text;

                  return (
                    <button
                      key={`${st.text}-${st.target_law || ''}-${st.target_file || ''}-${idx}`}
                      type="button"
                      onMouseEnter={(e) => {
                        if (canJumpArticle) {
                          handleHoverSpan(refSpan, e.currentTarget.getBoundingClientRect());
                        }
                      }}
                      onMouseLeave={handleLeaveSpan}
                      onClick={(e) => {
                        if (canJumpArticle) {
                          handleJumpRef(refSpan, e.metaKey || e.ctrlKey);
                        } else {
                          scrollToLine(st.first_line_no);
                        }
                      }}
                      title={
                        st.amended_since
                          ? `判決日後に${st.amendment_count_since ?? 1}回改正（最新 ${
                              st.latest_in_force_date || '不明'
                            }）— クリックで${syncAsOfDate ? `${syncAsOfDate}時点を` : ''}開く`
                          : canJumpArticle
                            ? `${chipLabel} を開く（⌘/Ctrl+クリックで分割表示）`
                            : `本文中 L${st.first_line_no} へ移動`
                      }
                      className="px-2 py-0.5 rounded-md border text-[11px] inline-flex items-center gap-1 transition-colors cursor-pointer"
                      style={
                        canJumpArticle
                          ? {
                              backgroundColor: 'var(--accent-ref-bg)',
                              borderColor: st.amended_since
                                ? 'var(--accent-timetravel-border)'
                                : 'color-mix(in srgb, var(--accent-ref) 38%, transparent)',
                              color: 'var(--accent-ref)',
                            }
                          : {
                              backgroundColor: 'var(--bg-canvas)',
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-muted)',
                              borderStyle: 'dashed',
                            }
                      }
                    >
                      <span className="font-medium">{chipLabel}</span>
                      {st.amended_since && (
                        <span
                          className="inline-flex items-center gap-0.5 px-1 py-0 rounded text-[9.5px] font-semibold"
                          style={{
                            backgroundColor: 'var(--accent-timetravel-bg)',
                            color: 'var(--accent-timetravel)',
                          }}
                          title={`判決日後に${st.amendment_count_since ?? 1}回改正（最新 ${
                            st.latest_in_force_date || '不明'
                          }）`}
                        >
                          <span
                            className="w-1.5 h-1.5 rounded-full shrink-0"
                            style={{ backgroundColor: 'var(--accent-timetravel)' }}
                          />
                          <span>改正あり</span>
                        </span>
                      )}
                      {st.occurrences > 1 && (
                        <span className="font-mono-ide text-[9.5px] opacity-75">
                          ×{st.occurrences}
                        </span>
                      )}
                    </button>
                  );
                })}

                {hiddenStatutesCount > 0 && (
                  <button
                    type="button"
                    onClick={() => setShowAllStatutes(true)}
                    className="px-2 py-0.5 rounded-md border text-[11px] font-mono-ide cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-surface)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    +{hiddenStatutesCount}件すべて表示
                  </button>
                )}
                {showAllStatutes && sortedStatutes.length > 12 && (
                  <button
                    type="button"
                    onClick={() => setShowAllStatutes(false)}
                    className="px-2 py-0.5 rounded-md border text-[11px] cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-surface)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-muted)',
                    }}
                  >
                    折りたたむ
                  </button>
                )}
              </div>
            </div>
          )}
        </div>

        {/* 3. Section Outline Bar */}
        {detail.sections.length > 0 && (
          <div
            className="sticky top-0 z-10 px-4 py-1.5 border-b flex items-center gap-1.5 overflow-x-auto select-none backdrop-blur-sm"
            style={{
              backgroundColor: 'color-mix(in srgb, var(--bg-surface) 94%, transparent)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <span
              className="inline-flex items-center gap-1 text-[10.5px] font-semibold shrink-0 mr-1"
              style={{ color: 'var(--text-muted)' }}
            >
              <List className="w-3 h-3" />
              <span>構成</span>
            </span>
            {detail.sections.map((sec, idx) => {
              const isSelected = selectedLine === sec.line_no;
              return (
                <button
                  key={`${sec.line_no}-${sec.title}-${idx}`}
                  type="button"
                  onClick={() => scrollToLine(sec.line_no)}
                  className="px-2 py-0.5 rounded text-[11px] whitespace-nowrap border transition-colors shrink-0 cursor-pointer"
                  style={{
                    backgroundColor: isSelected ? 'var(--accent-case-bg)' : 'var(--bg-canvas)',
                    borderColor: isSelected
                      ? 'var(--accent-case-border)'
                      : 'var(--border-subtle)',
                    color: isSelected ? 'var(--accent-case)' : 'var(--text-secondary)',
                    fontWeight: isSelected ? 600 : 400,
                  }}
                >
                  {sec.title}
                </button>
              );
            })}
          </div>
        )}

        {/* 4. Judgment Text Reader */}
        <div className="py-3 pb-20">
          {detail.lines.map((line) => {
            const isBlank = line.kind === 'blank';
            const isHeading = line.kind === 'heading';
            const isSection = line.kind === 'section';
            const isMeta = line.kind === 'meta';
            const isHighlighted = selectedLine === line.line_no;
            const lineMatchOffset = findIndex.lineOffsets.get(line.line_no) ?? 0;
            const lineNotes = notesByLine.get(line.line_no) || [];
            const primaryNoteStyle = lineNotes.length > 0 ? getNoteColorStyle(lineNotes[0].color) : null;
            const isEditingThisLine = editingNote?.lineNo === line.line_no;
            const canAnnotate = Boolean(notes) && !isBlank;

            return (
              <div key={line.line_no}>
                <div
                  ref={(el) => {
                    if (el) lineRefs.current.set(line.line_no, el);
                    else lineRefs.current.delete(line.line_no);
                  }}
                  className="flex items-stretch group transition-colors"
                  style={{
                    backgroundColor: primaryNoteStyle
                      ? primaryNoteStyle.bg
                      : isHighlighted
                        ? 'var(--line-highlight)'
                        : 'transparent',
                    borderLeft: primaryNoteStyle
                      ? `3px solid ${primaryNoteStyle.color}`
                      : isHighlighted
                        ? '2.5px solid var(--accent-case)'
                        : '2.5px solid transparent',
                  }}
                >
                  {/* Line Number Gutter */}
                  <button
                    type="button"
                    onClick={() =>
                      setSelectedLine((prev) => (prev === line.line_no ? null : line.line_no))
                    }
                    className="w-11 shrink-0 pr-2.5 pl-1 py-1 text-right font-mono-ide text-[11px] select-none border-r cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-gutter)',
                      borderColor: 'var(--border-subtle)',
                      color: isHighlighted ? 'var(--accent-case)' : 'var(--text-muted)',
                    }}
                  >
                    {line.line_no}
                  </button>

                  {/* Judgment Text Column */}
                  <div
                    className={`relative flex-1 min-w-0 pl-5 pr-12 ${
                      isBlank
                        ? 'py-1'
                        : isHeading
                          ? 'pt-3 pb-1.5'
                          : isSection
                            ? 'pt-3.5 pb-1.5'
                            : isMeta
                              ? 'py-0.5'
                              : 'py-1'
                    }`}
                  >
                    {canAnnotate && (
                      <button
                        type="button"
                        onClick={() =>
                          setEditingNote((curr) =>
                            curr?.lineNo === line.line_no
                              ? null
                              : {
                                  lineNo: line.line_no,
                                  quoteText: line.text.slice(0, 240),
                                  existing: lineNotes[0] ?? null,
                                }
                          )
                        }
                        aria-label={
                          lineNotes.length > 0 ? 'メモ・マーカーを編集' : 'メモ・マーカーを追加'
                        }
                        title={
                          lineNotes.length > 0
                            ? 'この行のメモ・マーカーを編集'
                            : 'この行にハイライトマーカー・メモを追加'
                        }
                        className={`absolute right-2.5 top-1.5 p-1 rounded border transition-opacity cursor-pointer ${
                          lineNotes.length > 0 || isEditingThisLine
                            ? 'opacity-100'
                            : 'opacity-0 group-hover:opacity-100 focus:opacity-100'
                        }`}
                        style={{
                          backgroundColor: primaryNoteStyle
                            ? primaryNoteStyle.bg
                            : 'var(--bg-elevated)',
                          borderColor: primaryNoteStyle
                            ? primaryNoteStyle.border
                            : 'var(--border-default)',
                          color: primaryNoteStyle ? primaryNoteStyle.color : 'var(--text-muted)',
                        }}
                      >
                        <Highlighter className="w-3 h-3" />
                      </button>
                    )}
                    {isBlank ? (
                      <div className="h-2" />
                    ) : isSection ? (
                      <div
                        className="max-w-[84ch] pb-1 border-b flex items-center gap-2"
                        style={{ borderColor: 'var(--border-subtle)' }}
                      >
                        <span
                          className="w-1.5 h-3.5 rounded-sm shrink-0"
                          style={{ backgroundColor: 'var(--accent-case)' }}
                        />
                        <span
                          className="legal-prose text-[14.5px] font-bold tracking-wide"
                          style={{ color: 'var(--text-primary)' }}
                        >
                          <CaseLineText
                            line={line}
                            findQueryLower={findQueryLower}
                            lineMatchOffset={lineMatchOffset}
                            activeMatchIdx={activeMatchIdx}
                            onHoverSpan={handleHoverSpan}
                            onLeaveSpan={handleLeaveSpan}
                            onClickRef={handleJumpRef}
                          />
                        </span>
                      </div>
                    ) : isHeading ? (
                      <div
                        className="legal-prose max-w-[84ch] text-[15.5px] font-bold tracking-tight"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        <CaseLineText
                          line={line}
                          findQueryLower={findQueryLower}
                          lineMatchOffset={lineMatchOffset}
                          activeMatchIdx={activeMatchIdx}
                          onHoverSpan={handleHoverSpan}
                          onLeaveSpan={handleLeaveSpan}
                          onClickRef={handleJumpRef}
                        />
                      </div>
                    ) : isMeta ? (
                      <div
                        className="legal-prose max-w-[84ch] text-[12.5px]"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        <CaseLineText
                          line={line}
                          findQueryLower={findQueryLower}
                          lineMatchOffset={lineMatchOffset}
                          activeMatchIdx={activeMatchIdx}
                          onHoverSpan={handleHoverSpan}
                          onLeaveSpan={handleLeaveSpan}
                          onClickRef={handleJumpRef}
                        />
                      </div>
                    ) : (
                      <div
                        className="legal-prose-reader"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        <CaseLineText
                          line={line}
                          findQueryLower={findQueryLower}
                          lineMatchOffset={lineMatchOffset}
                          activeMatchIdx={activeMatchIdx}
                          onHoverSpan={handleHoverSpan}
                          onLeaveSpan={handleLeaveSpan}
                          onClickRef={handleJumpRef}
                        />
                      </div>
                    )}
                  </div>
                </div>

                {/* Inline Highlight Memo Pills & Editor for Judgment Line */}
                {notes && (lineNotes.length > 0 || isEditingThisLine) && (
                  <div className="flex items-stretch">
                    <div
                      className="w-11 shrink-0 border-r"
                      style={{
                        backgroundColor: 'var(--bg-gutter)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    />
                    <div className="flex-1 min-w-0 pl-5 pr-6">
                      {!isEditingThisLine && lineNotes.length > 0 && (
                        <InlineNotePillRow
                          notes={lineNotes}
                          onEdit={(note) =>
                            setEditingNote({
                              lineNo: line.line_no,
                              quoteText: line.text.slice(0, 240),
                              existing: note,
                            })
                          }
                        />
                      )}
                      {isEditingThisLine && editingNote && (
                        <InlineNoteEditor
                          existing={editingNote.existing}
                          projects={notes.projects}
                          defaultProjectId={notes.activeProjectId}
                          lineNo={line.line_no}
                          quoteText={editingNote.quoteText}
                          onSave={async (draft) => {
                            if (editingNote.existing) {
                              await notes.updateAnnotation(editingNote.existing.id, {
                                project_id: draft.projectId,
                                color: draft.color,
                                memo: draft.memo,
                                tags: draft.tags,
                              });
                            } else {
                              await notes.createAnnotation({
                                project_id: draft.projectId,
                                target_kind: 'case',
                                case_id: c.case_id,
                                target_title: `${c.court || courtStyle.label} ${displayTitle}`.trim(),
                                line_no: line.line_no,
                                quote_text: editingNote.quoteText,
                                memo: draft.memo,
                                color: draft.color,
                                tags: draft.tags,
                              });
                            }
                            setEditingNote(null);
                          }}
                          onDelete={
                            editingNote.existing
                              ? async (id) => {
                                  await notes.deleteAnnotation(id);
                                  setEditingNote(null);
                                }
                              : undefined
                          }
                          onCancel={() => setEditingNote(null)}
                        />
                      )}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {/* Floating Statute Reference Hover Popover (with Time-Travel Sync!) */}
      <HoverPopover
        hover={activeHover}
        onMouseEnterPopover={handleEnterPopover}
        onMouseLeavePopover={handleLeavePopover}
        onJumpRef={handleJumpRef}
        onJumpDef={() => {}}
        onCompareWithCurrent={handleCompareWithCurrent}
      />
    </div>
  );
}
