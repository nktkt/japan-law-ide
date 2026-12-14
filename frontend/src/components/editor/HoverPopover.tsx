import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  AlertTriangle,
  ArrowUpRight,
  BookOpen,
  Check,
  Clock,
  Columns2,
  Copy,
  FileDiff,
  Info,
  Link2,
  Loader2,
  Sparkles,
} from 'lucide-react';
import { api } from '../../api/client';
import type { DefSpan, HoverResponse, RefSpan, TextSpan } from '../../types/api';
import { formatArticleLabel } from '../../utils/format';

export interface ActiveHoverState {
  span: TextSpan;
  rect: DOMRect;
  asOfDate: string | null;
  compareCurrent?: boolean;
}

interface HoverPopoverProps {
  hover: ActiveHoverState | null;
  onMouseEnterPopover: () => void;
  onMouseLeavePopover: () => void;
  onJumpRef: (span: RefSpan, openToSide: boolean, asOfDate?: string | null) => void;
  onJumpDef: (span: DefSpan, openToSide: boolean) => void;
  onCompareWithCurrent?: (lawPath: string, file: string, fromDate: string) => void;
}

const POPOVER_WIDTH = 460;
const POPOVER_MAX_HEIGHT = 420;
const EDGE_MARGIN = 12;

interface AsOfMetaCache {
  resolved_in_force_date?: string | null;
  predates_history?: boolean;
  amended_since?: boolean;
  amendment_count_since?: number;
  latest_in_force_date?: string | null;
}

export function HoverPopover({
  hover,
  onMouseEnterPopover,
  onMouseLeavePopover,
  onJumpRef,
  onJumpDef,
  onCompareWithCurrent,
}: HoverPopoverProps) {
  const [hoverData, setHoverData] = useState<HoverResponse | null>(null);
  const [asOfMeta, setAsOfMeta] = useState<AsOfMetaCache | null>(null);
  const [versionMode, setVersionMode] = useState<'as_of' | 'current'>('as_of');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [pos, setPos] = useState<{ top: number; left: number }>({ top: -9999, left: -9999 });
  const containerRef = useRef<HTMLDivElement | null>(null);
  const highlightedParaRef = useRef<HTMLDivElement | null>(null);

  const isTimeTravelCompare = Boolean(hover?.asOfDate && hover?.compareCurrent);

  // Reset version toggle whenever the hovered target changes
  useEffect(() => {
    setVersionMode('as_of');
    setAsOfMeta(null);
    setCopied(false);
  }, [hover]);

  // Fetch /api/hover for resolved reference spans
  useEffect(() => {
    setCopied(false);
    if (!hover || hover.span.type !== 'reference') {
      setHoverData(null);
      setLoading(false);
      setError(null);
      return;
    }

    const span = hover.span;
    if (!span.resolved || !span.target_law || !span.target_file) {
      setHoverData(null);
      setLoading(false);
      setError(null);
      return;
    }

    const effectiveDate =
      isTimeTravelCompare && versionMode === 'current' ? null : hover.asOfDate;
    const shouldCompareCurrent = Boolean(isTimeTravelCompare && versionMode === 'as_of');

    const controller = new AbortController();
    setLoading(true);
    setError(null);

    api
      .getHover(
        {
          law: span.target_law,
          file: span.target_file,
          para: span.target_para,
          item: span.target_item,
          date: effectiveDate,
          compareCurrent: shouldCompareCurrent,
        },
        controller.signal
      )
      .then((res) => {
        setHoverData(res);
        if (shouldCompareCurrent) {
          setAsOfMeta({
            resolved_in_force_date: res.resolved_in_force_date,
            predates_history: res.predates_history,
            amended_since: res.amended_since,
            amendment_count_since: res.amendment_count_since,
            latest_in_force_date: res.latest_in_force_date,
          });
        }
      })
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err?.message || '参照条文の取得に失敗しました');
        }
      })
      .finally(() => setLoading(false));

    return () => controller.abort();
  }, [hover, versionMode, isTimeTravelCompare]);

  // Viewport collision-aware positioning
  useLayoutEffect(() => {
    if (!hover) return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const actualWidth = Math.min(POPOVER_WIDTH, vw - EDGE_MARGIN * 2);
    const measuredHeight = containerRef.current?.offsetHeight || 240;
    const estimatedHeight = Math.min(POPOVER_MAX_HEIGHT, Math.max(measuredHeight, 150));

    // Horizontal clamp
    let left = hover.rect.left;
    if (left + actualWidth > vw - EDGE_MARGIN) {
      left = vw - actualWidth - EDGE_MARGIN;
    }
    left = Math.max(EDGE_MARGIN, left);

    // Vertical: prefer below anchor; flip above if overflowing bottom
    const spaceBelow = vh - hover.rect.bottom - EDGE_MARGIN;
    const spaceAbove = hover.rect.top - EDGE_MARGIN;
    let top: number;
    if (spaceBelow >= estimatedHeight || spaceBelow >= spaceAbove) {
      top = Math.min(hover.rect.bottom + 6, vh - estimatedHeight - EDGE_MARGIN);
    } else {
      top = Math.max(EDGE_MARGIN, hover.rect.top - estimatedHeight - 6);
    }
    top = Math.max(EDGE_MARGIN, top);

    setPos({ top, left });
  }, [hover, hoverData, loading, versionMode, asOfMeta]);

  // Scroll highlighted paragraph into view inside popover
  useEffect(() => {
    if (highlightedParaRef.current) {
      highlightedParaRef.current.scrollIntoView({ block: 'nearest' });
    }
  }, [hoverData]);

  if (!hover) return null;

  const span = hover.span;

  const handleCopy = async (textToCopy: string) => {
    try {
      await navigator.clipboard.writeText(textToCopy);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  const defKindLabel = (kind: string) => {
    if (kind === 'abbreviation') return '略称';
    if (kind === 'inline') return '文脈定義';
    return '定義';
  };

  // Merge live response + cached as_of metadata so warnings remain visible when toggling to 現行
  const activeMeta: AsOfMetaCache | null =
    versionMode === 'as_of' && hoverData
      ? {
          resolved_in_force_date: hoverData.resolved_in_force_date,
          predates_history: hoverData.predates_history,
          amended_since: hoverData.amended_since,
          amendment_count_since: hoverData.amendment_count_since,
          latest_in_force_date: hoverData.latest_in_force_date,
        }
      : asOfMeta;

  const effectiveJumpDate =
    isTimeTravelCompare && versionMode === 'current' ? null : hover.asOfDate;

  const content = (
    <div
      ref={containerRef}
      onMouseEnter={onMouseEnterPopover}
      onMouseLeave={onMouseLeavePopover}
      style={{
        position: 'fixed',
        top: `${pos.top}px`,
        left: `${pos.left}px`,
        width: `min(${POPOVER_WIDTH}px, calc(100vw - 24px))`,
        maxHeight: `${POPOVER_MAX_HEIGHT}px`,
        backgroundColor: 'var(--bg-elevated)',
        boxShadow: 'var(--shadow-popover)',
        zIndex: 9999,
      }}
      className="rounded-lg flex flex-col overflow-hidden"
    >
      {span.type === 'definition' ? (
        <>
          {/* Definition Header */}
          <div
            className="px-3 py-2 border-b flex items-center justify-between gap-2 shrink-0"
            style={{
              borderColor: 'var(--border-subtle)',
              backgroundColor: 'var(--accent-def-bg)',
            }}
          >
            <div className="flex items-center gap-2 min-w-0">
              <span
                className="px-1.5 py-0.5 rounded text-[10px] font-semibold shrink-0"
                style={{
                  backgroundColor: 'var(--accent-def)',
                  color: '#0d1117',
                }}
              >
                {defKindLabel(span.def_kind)}
              </span>
              <span
                className="text-xs font-bold truncate"
                style={{ color: 'var(--text-primary)' }}
              >
                「{span.term}」
              </span>
            </div>
            <span
              className="font-mono-ide text-[10px] shrink-0"
              style={{ color: 'var(--text-secondary)' }}
            >
              {span.def_article_num || formatArticleLabel(null, span.def_file || '')}
              {span.def_para ? ` 第${span.def_para}項` : ''}
            </span>
          </div>

          {/* Definition Body */}
          <div className="p-3 overflow-y-auto flex-1">
            <p
              className="legal-prose text-[12.5px]"
              style={{ color: 'var(--text-primary)' }}
            >
              {span.def_text || '定義本文が登録されていません。'}
            </p>
          </div>

          {/* Definition Actions */}
          <div
            className="px-3 py-1.5 border-t flex items-center justify-between gap-2 shrink-0"
            style={{
              borderColor: 'var(--border-subtle)',
              backgroundColor: 'var(--bg-surface)',
            }}
          >
            <div className="flex items-center gap-1.5">
              {span.def_law && span.def_file && (
                <>
                  <button
                    onClick={() => onJumpDef(span, false)}
                    className="px-2 py-1 rounded text-[11px] font-medium flex items-center gap-1 transition-colors cursor-pointer"
                    style={{
                      backgroundColor: 'var(--accent-def-bg)',
                      color: 'var(--accent-def)',
                    }}
                  >
                    <BookOpen className="w-3 h-3" />
                    <span>定義へ移動</span>
                  </button>
                  <button
                    onClick={() => onJumpDef(span, true)}
                    className="px-2 py-1 rounded text-[11px] flex items-center gap-1 transition-colors cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-hover)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    <Columns2 className="w-3 h-3" />
                    <span>右ペインで開く</span>
                  </button>
                </>
              )}
            </div>
            <button
              onClick={() => handleCopy(`${span.term}: ${span.def_text}`)}
              className="px-2 py-1 rounded text-[11px] flex items-center gap-1 cursor-pointer"
              style={{ color: 'var(--text-secondary)' }}
            >
              {copied ? <Check className="w-3 h-3 text-emerald-400" /> : <Copy className="w-3 h-3" />}
              <span>{copied ? 'コピー済' : 'コピー'}</span>
            </button>
          </div>
        </>
      ) : (
        <>
          {/* Reference Header */}
          <div
            className="px-3 py-2 border-b flex items-center justify-between gap-2 shrink-0"
            style={{
              borderColor: 'var(--border-subtle)',
              backgroundColor: 'var(--accent-ref-bg)',
            }}
          >
            <div className="flex items-center gap-1.5 min-w-0">
              <Link2 className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-ref)' }} />
              <span
                className="text-xs font-semibold truncate"
                style={{ color: 'var(--text-primary)' }}
              >
                {hoverData?.law_title || span.target_law_title || '参照条文'}
              </span>
              <span
                className="text-xs font-bold shrink-0"
                style={{ color: 'var(--accent-ref)' }}
              >
                {hoverData
                  ? formatArticleLabel(hoverData.article_num, hoverData.file)
                  : span.target_file
                    ? formatArticleLabel(null, span.target_file)
                    : span.text}
              </span>
              {span.target_para && (
                <span
                  className="font-mono-ide text-[10px] px-1 rounded shrink-0"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    color: 'var(--accent-ref)',
                  }}
                >
                  第{span.target_para}項
                </span>
              )}
            </div>
            {hoverData?.has_mishiko && (
              <span
                className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded text-[10px] shrink-0"
                style={{
                  backgroundColor: 'var(--accent-mishiko-bg)',
                  color: 'var(--accent-mishiko)',
                }}
              >
                <Sparkles className="w-2.5 h-2.5" />
                未施行
              </span>
            )}
          </div>

          {/* Time-Travel Sync Sub-Header Bar (when invoked from Judgment with compareCurrent) */}
          {isTimeTravelCompare && span.resolved && hover.asOfDate && (
            <div
              className="px-3 py-1.5 border-b flex items-center justify-between gap-2 shrink-0 select-none"
              style={{
                borderColor: 'var(--border-subtle)',
                backgroundColor:
                  versionMode === 'as_of'
                    ? 'var(--accent-timetravel-bg)'
                    : 'var(--bg-surface)',
              }}
            >
              <span
                className="inline-flex items-center gap-1.5 text-[11px] font-medium min-w-0 truncate"
                style={{
                  color:
                    versionMode === 'as_of'
                      ? 'var(--accent-timetravel)'
                      : 'var(--text-secondary)',
                }}
              >
                <Clock className="w-3 h-3 shrink-0" />
                <span className="truncate">
                  {versionMode === 'as_of'
                    ? `判決当時 (${hover.asOfDate})`
                    : `現行本文を表示中（判決日: ${hover.asOfDate}）`}
                </span>
              </span>

              {/* Inline Segmented Toggle: 判決当時 | 現行 */}
              <div
                className="inline-flex items-center rounded border p-0.5 text-[10.5px] shrink-0"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <button
                  type="button"
                  onClick={() => setVersionMode('as_of')}
                  className="px-2 py-0.5 rounded transition-colors cursor-pointer"
                  style={{
                    backgroundColor:
                      versionMode === 'as_of' ? 'var(--accent-timetravel-bg)' : 'transparent',
                    color:
                      versionMode === 'as_of'
                        ? 'var(--accent-timetravel)'
                        : 'var(--text-muted)',
                    fontWeight: versionMode === 'as_of' ? 600 : 400,
                  }}
                >
                  判決当時
                </button>
                <button
                  type="button"
                  onClick={() => setVersionMode('current')}
                  className="px-2 py-0.5 rounded transition-colors cursor-pointer"
                  style={{
                    backgroundColor:
                      versionMode === 'current' ? 'var(--bg-active)' : 'transparent',
                    color:
                      versionMode === 'current'
                        ? 'var(--text-primary)'
                        : 'var(--text-muted)',
                    fontWeight: versionMode === 'current' ? 600 : 400,
                  }}
                >
                  現行
                </button>
              </div>
            </div>
          )}

          {/* Predates e-Gov History Note */}
          {isTimeTravelCompare &&
            versionMode === 'as_of' &&
            activeMeta?.predates_history &&
            hover.asOfDate && (
              <div
                className="px-3 py-1.5 border-b flex items-center gap-1.5 text-[10.5px] shrink-0"
                style={{
                  borderColor: 'var(--border-subtle)',
                  backgroundColor: 'var(--bg-gutter)',
                  color: 'var(--text-muted)',
                }}
              >
                <Info className="w-3 h-3 shrink-0" />
                <span>
                  ※ e-Gov履歴以前（{hover.asOfDate}）のため最古収録版（
                  {activeMeta.resolved_in_force_date ?? '現行'}）を表示
                </span>
              </div>
            )}

          {/* Amended Since Decision Date Amber Warning Strip */}
          {isTimeTravelCompare &&
            activeMeta?.amended_since &&
            span.target_law &&
            span.target_file &&
            hover.asOfDate && (
              <div
                className="px-3 py-1.5 border-b flex items-center justify-between gap-2 shrink-0"
                style={{
                  borderColor: 'var(--accent-timetravel-border)',
                  backgroundColor: 'var(--accent-timetravel-bg)',
                  color: 'var(--accent-timetravel)',
                }}
              >
                <span className="inline-flex items-center gap-1.5 text-[11px] font-semibold min-w-0">
                  <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                  <span className="truncate">
                    判決後に改正あり（{activeMeta.amendment_count_since ?? 1}回
                    {activeMeta.latest_in_force_date
                      ? `・最新 ${activeMeta.latest_in_force_date}`
                      : ''}
                    ）
                  </span>
                </span>
                {onCompareWithCurrent && (
                  <button
                    type="button"
                    onClick={() =>
                      onCompareWithCurrent(
                        span.target_law!,
                        span.target_file!,
                        hover.asOfDate!
                      )
                    }
                    className="px-2 py-0.5 rounded border text-[10.5px] font-semibold inline-flex items-center gap-1 shrink-0 transition-colors cursor-pointer hover:opacity-90"
                    style={{
                      backgroundColor: 'var(--bg-canvas)',
                      borderColor: 'var(--accent-timetravel-border)',
                      color: 'var(--accent-timetravel)',
                    }}
                  >
                    <FileDiff className="w-3 h-3" />
                    <span>現行との差分を見る</span>
                  </button>
                )}
              </div>
            )}

          {/* Reference Body */}
          <div className="p-3 overflow-y-auto flex-1 space-y-1.5">
            {!span.resolved ? (
              <div className="text-xs space-y-1" style={{ color: 'var(--text-secondary)' }}>
                <div className="font-medium">参照先「{span.text}」は自動解決できませんでした</div>
                <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                  廃止法令・政令委任・または収録外の条文である可能性があります。
                </div>
              </div>
            ) : loading ? (
              <div
                className="py-5 flex items-center justify-center gap-2 text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                <Loader2 className="w-4 h-4 animate-spin" />
                <span>条文を読み込み中…</span>
              </div>
            ) : error ? (
              <div className="text-xs" style={{ color: 'var(--diff-del-text)' }}>
                {error}
              </div>
            ) : hoverData ? (
              <>
                {hoverData.caption && (
                  <div
                    className="text-[11px] font-semibold pb-1"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    {hoverData.caption}
                  </div>
                )}
                {hoverData.paragraphs.map((p) => (
                  <div
                    key={p.line_no}
                    ref={p.highlighted ? highlightedParaRef : null}
                    className="legal-prose text-[12.5px] px-2 py-1 rounded"
                    style={{
                      backgroundColor: p.highlighted ? 'var(--line-highlight)' : 'transparent',
                      borderLeft: p.highlighted
                        ? '2px solid var(--line-highlight-border)'
                        : '2px solid transparent',
                      color: 'var(--text-primary)',
                    }}
                  >
                    {p.text}
                  </div>
                ))}
              </>
            ) : null}
          </div>

          {/* Reference Actions */}
          {span.resolved && (
            <div
              className="px-3 py-1.5 border-t flex items-center justify-between gap-2 shrink-0"
              style={{
                borderColor: 'var(--border-subtle)',
                backgroundColor: 'var(--bg-surface)',
              }}
            >
              <div className="flex items-center gap-1.5">
                <button
                  onClick={() => onJumpRef(span, false, effectiveJumpDate)}
                  className="px-2 py-1 rounded text-[11px] font-medium flex items-center gap-1 transition-colors cursor-pointer"
                  style={{
                    backgroundColor: 'var(--accent-ref-bg)',
                    color: 'var(--accent-ref)',
                  }}
                >
                  <ArrowUpRight className="w-3 h-3" />
                  <span>
                    {effectiveJumpDate ? `当時版を開く` : 'ジャンプ'}
                  </span>
                </button>
                <button
                  onClick={() => onJumpRef(span, true, effectiveJumpDate)}
                  className="px-2 py-1 rounded text-[11px] flex items-center gap-1 transition-colors cursor-pointer"
                  style={{
                    backgroundColor: 'var(--bg-hover)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  <Columns2 className="w-3 h-3" />
                  <span>右ペインで開く</span>
                </button>
              </div>
              {hoverData && (
                <button
                  onClick={() =>
                    handleCopy(
                      `${hoverData.law_title} ${hoverData.article_num}${
                        effectiveJumpDate ? `（${effectiveJumpDate}時点）` : ''
                      }\n` + hoverData.paragraphs.map((p) => p.text).join('\n')
                    )
                  }
                  className="px-2 py-1 rounded text-[11px] flex items-center gap-1 cursor-pointer"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  {copied ? (
                    <Check className="w-3 h-3 text-emerald-400" />
                  ) : (
                    <Copy className="w-3 h-3" />
                  )}
                  <span>{copied ? 'コピー済' : 'コピー'}</span>
                </button>
              )}
            </div>
          )}
        </>
      )}
    </div>
  );

  return createPortal(content, document.body);
}
