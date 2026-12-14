import { useEffect, useMemo, useState } from 'react';
import {
  ArrowDownLeft,
  ArrowUpRight,
  BookOpen,
  Columns2,
  Globe,
  Link2,
  Loader2,
  Zap,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  ArticleReferencesResponse,
  IncomingReference,
  NavLocation,
  ReferenceSummary,
} from '../../types/api';
import { formatArticleLabel, formatNumber } from '../../utils/format';

interface SymbolsRefsTabProps {
  lawPath: string;
  file: string;
  onOpenArticle: (loc: NavLocation, openToSide?: boolean) => void;
}

function getKindBadgeStyle(kindLabel?: string | null): {
  bg: string;
  color: string;
  border: string;
} {
  const k = (kindLabel || '').trim();
  if (k === '法律' || k === '憲法') {
    return {
      bg: 'var(--accent-ref-bg)',
      color: 'var(--accent-ref)',
      border: 'color-mix(in srgb, var(--accent-ref) 32%, transparent)',
    };
  }
  if (k === '政令' || k === '勅令') {
    return {
      bg: 'var(--accent-junyo-bg)',
      color: 'var(--accent-junyo)',
      border: 'var(--accent-junyo-border)',
    };
  }
  if (k.includes('省令') || k.includes('府令') || k.includes('規則')) {
    return {
      bg: 'var(--accent-mishiko-bg)',
      color: 'var(--accent-mishiko)',
      border: 'var(--accent-mishiko-border)',
    };
  }
  return {
    bg: 'var(--bg-hover)',
    color: 'var(--text-secondary)',
    border: 'var(--border-default)',
  };
}

export function SymbolsRefsTab({
  lawPath,
  file,
  onOpenArticle,
}: SymbolsRefsTabProps) {
  const [data, setData] = useState<ArticleReferencesResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [pollTick, setPollTick] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    if (pollTick === 0) setLoading(true);
    setError(null);
    let retryTimer: number | null = null;

    api
      .getArticleReferences(lawPath, file, controller.signal)
      .then((res) => {
        setData(res);
        if (res.crossref_index_ready === false) {
          retryTimer = window.setTimeout(() => {
            setPollTick((n) => n + 1);
          }, 3000);
        }
      })
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err?.message || '参照情報の取得に失敗しました');
        }
      })
      .finally(() => setLoading(false));

    return () => {
      controller.abort();
      if (retryTimer) window.clearTimeout(retryTimer);
    };
  }, [lawPath, file, pollTick]);

  // Reset pollTick when target article changes
  useEffect(() => {
    setPollTick(0);
  }, [lawPath, file]);

  const groupedOutgoing = useMemo(() => {
    const groups: {
      cross_law: ReferenceSummary[];
      same_law: ReferenceSummary[];
      relative: ReferenceSummary[];
    } = {
      cross_law: [],
      same_law: [],
      relative: [],
    };
    if (!data) return groups;
    for (const ref of data.outgoing) {
      if (ref.ref_kind === 'cross_law') groups.cross_law.push(ref);
      else if (ref.ref_kind === 'relative') groups.relative.push(ref);
      else groups.same_law.push(ref);
    }
    return groups;
  }, [data]);

  if (loading) {
    return (
      <div
        className="py-10 flex items-center justify-center gap-2 text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>参照・定義を解析中…</span>
      </div>
    );
  }

  if (error) {
    return (
      <div className="p-3 text-xs" style={{ color: 'var(--diff-del-text)' }}>
        {error}
      </div>
    );
  }

  if (!data) return null;

  const crossIncoming: IncomingReference[] = data.cross_law_incoming ?? [];
  const crossIncomingTotal = data.cross_law_incoming_total ?? crossIncoming.length;
  const crossLawLevelTotal = data.cross_law_law_level_total ?? 0;
  const crossRefReady = data.crossref_index_ready !== false;

  const renderRefGroup = (title: string, items: ReferenceSummary[]) => {
    if (items.length === 0) return null;
    return (
      <div className="space-y-1">
        <div
          className="text-[10.5px] font-medium px-1 flex items-center justify-between"
          style={{ color: 'var(--text-muted)' }}
        >
          <span>{title}</span>
          <span className="font-mono-ide">{items.length}</span>
        </div>
        {items.map((ref, idx) => (
          <div
            key={`${ref.text}-${ref.line_no}-${idx}`}
            className="rounded-md border px-2 py-1.5 flex items-center justify-between gap-1.5"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <button
              disabled={!ref.resolved || !ref.target_law || !ref.target_file}
              onClick={() => {
                if (ref.resolved && ref.target_law && ref.target_file) {
                  onOpenArticle({
                    lawPath: ref.target_law,
                    lawTitle: ref.target_law_title || undefined,
                    file: ref.target_file,
                    highlightPara: ref.target_para ?? null,
                  });
                }
              }}
              className="flex-1 min-w-0 text-left cursor-pointer disabled:cursor-default"
            >
              <div className="flex items-center gap-1.5">
                <span
                  className="text-xs font-medium truncate"
                  style={{
                    color: ref.resolved ? 'var(--accent-ref)' : 'var(--text-muted)',
                  }}
                >
                  {ref.text}
                </span>
                {ref.line_no && (
                  <span
                    className="font-mono-ide text-[10px] shrink-0"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    L{ref.line_no}
                  </span>
                )}
              </div>
              {ref.target_law_title && (
                <div className="text-[10.5px] truncate" style={{ color: 'var(--text-muted)' }}>
                  → {ref.target_law_title}{' '}
                  {ref.target_file ? formatArticleLabel(null, ref.target_file) : ''}
                  {ref.target_para ? ` 第${ref.target_para}項` : ''}
                </div>
              )}
            </button>

            {ref.resolved && ref.target_law && ref.target_file && (
              <button
                onClick={() =>
                  onOpenArticle(
                    {
                      lawPath: ref.target_law!,
                      lawTitle: ref.target_law_title || undefined,
                      file: ref.target_file!,
                      highlightPara: ref.target_para ?? null,
                    },
                    true
                  )
                }
                title="右ペインで開く"
                className="p-1 rounded hover:bg-white/10 shrink-0 cursor-pointer"
                style={{ color: 'var(--text-muted)' }}
              >
                <Columns2 className="w-3 h-3" />
              </button>
            )}
          </div>
        ))}
      </div>
    );
  };

  return (
    <div className="p-2.5 space-y-4 overflow-y-auto h-full">
      {/* 1. Definitions */}
      <section className="space-y-1.5">
        <div
          className="flex items-center justify-between text-[11px] font-semibold"
          style={{ color: 'var(--accent-def)' }}
        >
          <span className="flex items-center gap-1.5">
            <BookOpen className="w-3.5 h-3.5" />
            <span>定義語（Symbols）</span>
          </span>
          <span className="font-mono-ide text-[10px]">{data.definitions.length}</span>
        </div>

        {data.definitions.length === 0 ? (
          <div className="text-[11px] px-1" style={{ color: 'var(--text-muted)' }}>
            検出された定義語はありません
          </div>
        ) : (
          <div className="space-y-1.5">
            {data.definitions.map((def, idx) => (
              <div
                key={`${def.term}-${idx}`}
                className="rounded-md border p-2 space-y-1"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div className="flex items-center justify-between gap-1.5">
                  <span className="text-xs font-semibold" style={{ color: 'var(--accent-def)' }}>
                    「{def.term}」
                  </span>
                  {def.def_law && def.def_file && (
                    <button
                      onClick={() =>
                        onOpenArticle({
                          lawPath: def.def_law!,
                          file: def.def_file!,
                          articleNum: def.def_article_num || undefined,
                          highlightPara: def.def_para ?? null,
                        })
                      }
                      className="text-[10px] font-mono-ide inline-flex items-center gap-0.5 hover:underline cursor-pointer shrink-0"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      <span>{def.def_article_num || formatArticleLabel(null, def.def_file)}</span>
                      <ArrowUpRight className="w-2.5 h-2.5" />
                    </button>
                  )}
                </div>
                {def.def_text && (
                  <p
                    className="text-[11px] leading-relaxed line-clamp-3"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {def.def_text}
                  </p>
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* 2. Outgoing References */}
      <section className="space-y-2">
        <div
          className="flex items-center justify-between text-[11px] font-semibold"
          style={{ color: 'var(--accent-ref)' }}
        >
          <span className="flex items-center gap-1.5">
            <Link2 className="w-3.5 h-3.5" />
            <span>他条参照（Outgoing）</span>
          </span>
          <span className="font-mono-ide text-[10px]">{data.outgoing.length}</span>
        </div>

        {data.outgoing.length === 0 ? (
          <div className="text-[11px] px-1" style={{ color: 'var(--text-muted)' }}>
            この条文からの参照はありません
          </div>
        ) : (
          <div className="space-y-2.5">
            {renderRefGroup('他法令への参照', groupedOutgoing.cross_law)}
            {renderRefGroup('同一法令内の参照', groupedOutgoing.same_law)}
            {renderRefGroup('相対参照（前項・前条など）', groupedOutgoing.relative)}
          </div>
        )}
      </section>

      {/* 3. Same-Law Incoming References */}
      <section className="space-y-1.5">
        <div
          className="flex items-center justify-between text-[11px] font-semibold"
          style={{ color: 'var(--text-primary)' }}
        >
          <span className="flex items-center gap-1.5">
            <ArrowDownLeft className="w-3.5 h-3.5" style={{ color: 'var(--diff-add-text)' }} />
            <span>被参照（同一法令内）</span>
          </span>
          <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
            {data.incoming.length}
          </span>
        </div>

        {data.incoming.length === 0 ? (
          <div className="text-[11px] px-1" style={{ color: 'var(--text-muted)' }}>
            同一法令内からこの条文を参照している他条文はありません
          </div>
        ) : (
          <div className="space-y-1.5">
            {data.incoming.map((inc, idx) => (
              <div
                key={`${inc.source_law}-${inc.source_file}-${inc.line_no}-${idx}`}
                className="group rounded-md border p-2 space-y-1 transition-colors hover:border-sky-500/50"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div className="flex items-center justify-between gap-1.5">
                  <button
                    type="button"
                    onClick={() =>
                      onOpenArticle({
                        lawPath: inc.source_law,
                        lawTitle: inc.source_law_title,
                        file: inc.source_file,
                        articleNum: inc.source_article_num,
                        caption: inc.source_caption || null,
                        highlightLine: inc.line_no,
                      })
                    }
                    className="flex items-center gap-1.5 min-w-0 flex-1 text-left cursor-pointer"
                  >
                    <span
                      className="text-xs font-semibold truncate"
                      style={{ color: 'var(--accent-ref)' }}
                    >
                      {formatArticleLabel(inc.source_article_num, inc.source_file)}
                    </span>
                    {inc.is_junyo && (
                      <span
                        className="inline-flex items-center gap-0.5 px-1 py-0 rounded text-[9.5px] font-semibold shrink-0"
                        style={{
                          backgroundColor: 'var(--accent-mishiko-bg)',
                          color: 'var(--accent-mishiko)',
                        }}
                      >
                        <Zap className="w-2.5 h-2.5" />
                        準用
                      </span>
                    )}
                    {inc.source_caption && (
                      <span
                        className="text-[10.5px] truncate"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {inc.source_caption}
                      </span>
                    )}
                  </button>
                  <div className="flex items-center gap-1 shrink-0">
                    <span
                      className="font-mono-ide text-[10px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      L{inc.line_no}
                    </span>
                    <button
                      type="button"
                      onClick={() =>
                        onOpenArticle(
                          {
                            lawPath: inc.source_law,
                            lawTitle: inc.source_law_title,
                            file: inc.source_file,
                            articleNum: inc.source_article_num,
                            caption: inc.source_caption || null,
                            highlightLine: inc.line_no,
                          },
                          true
                        )
                      }
                      title="分割で開く"
                      className="p-0.5 rounded opacity-65 group-hover:opacity-100 hover:bg-white/10 cursor-pointer"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <Columns2 className="w-3 h-3" />
                    </button>
                  </div>
                </div>
                <p
                  onClick={() =>
                    onOpenArticle({
                      lawPath: inc.source_law,
                      lawTitle: inc.source_law_title,
                      file: inc.source_file,
                      articleNum: inc.source_article_num,
                      caption: inc.source_caption || null,
                      highlightLine: inc.line_no,
                    })
                  }
                  className="text-[11px] leading-relaxed line-clamp-2 cursor-pointer"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  {inc.snippet}
                </p>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* 4. Cross-Law Incoming References (他法令・政省令からの被参照) */}
      <section className="space-y-1.5 pt-1 border-t" style={{ borderColor: 'var(--border-subtle)' }}>
        <div className="flex items-center justify-between gap-1.5">
          <div
            className="flex items-center gap-1.5 text-[11px] font-semibold min-w-0"
            style={{ color: 'var(--accent-junyo)' }}
          >
            <Globe className="w-3.5 h-3.5 shrink-0" />
            <span className="truncate">他法令からの被参照（政省令・他法）</span>
          </div>
          <span
            className="font-mono-ide text-[10px] px-1.5 py-0.2 rounded shrink-0"
            style={{
              backgroundColor: 'var(--accent-junyo-bg)',
              color: 'var(--accent-junyo)',
            }}
          >
            {formatNumber(crossIncomingTotal)}
          </span>
        </div>

        {crossLawLevelTotal > 0 && (
          <div className="px-0.5 text-[10px] font-mono-ide" style={{ color: 'var(--text-muted)' }}>
            法令全体からの被参照: {formatNumber(crossLawLevelTotal)}件
          </div>
        )}

        {!crossRefReady ? (
          <div
            className="rounded-md border px-2.5 py-3 flex items-center gap-2 text-[11px]"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" style={{ color: 'var(--accent-junyo)' }} />
            <span>他法令被参照インデックスを構築中…</span>
          </div>
        ) : crossIncoming.length === 0 ? (
          <div className="text-[11px] px-1" style={{ color: 'var(--text-muted)' }}>
            他法令・政省令からこの条文を直接参照している条文はありません
          </div>
        ) : (
          <div className="space-y-1.5">
            {crossIncoming.map((inc, idx) => {
              const kindStyle = getKindBadgeStyle(inc.source_kind_label);
              const artLabel = formatArticleLabel(inc.source_article_num, inc.source_file);
              return (
                <div
                  key={`cross-${inc.source_law}-${inc.source_file}-${inc.line_no}-${idx}`}
                  role="button"
                  tabIndex={0}
                  onClick={(e) =>
                    onOpenArticle(
                      {
                        lawPath: inc.source_law,
                        lawTitle: inc.source_law_title,
                        file: inc.source_file,
                        articleNum: inc.source_article_num,
                        caption: inc.source_caption || null,
                        highlightLine: inc.line_no,
                      },
                      e.metaKey || e.ctrlKey
                    )
                  }
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      onOpenArticle(
                        {
                          lawPath: inc.source_law,
                          lawTitle: inc.source_law_title,
                          file: inc.source_file,
                          articleNum: inc.source_article_num,
                          caption: inc.source_caption || null,
                          highlightLine: inc.line_no,
                        },
                        e.metaKey || e.ctrlKey
                      );
                    }
                  }}
                  className="group rounded-md border p-2 space-y-1 transition-colors cursor-pointer hover:border-teal-500/50"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="flex items-center justify-between gap-1.5">
                    <div className="flex items-center gap-1 min-w-0 flex-wrap">
                      {inc.source_kind_label && (
                        <span
                          className="px-1 py-0 rounded border text-[9.5px] font-semibold shrink-0"
                          style={{
                            backgroundColor: kindStyle.bg,
                            color: kindStyle.color,
                            borderColor: kindStyle.border,
                          }}
                        >
                          {inc.source_kind_label}
                        </span>
                      )}
                      {inc.is_junyo && (
                        <span
                          className="inline-flex items-center gap-0.5 px-1 py-0 rounded text-[9.5px] font-semibold shrink-0"
                          style={{
                            backgroundColor: 'var(--accent-mishiko-bg)',
                            color: 'var(--accent-mishiko)',
                          }}
                        >
                          <Zap className="w-2.5 h-2.5" />
                          準用
                        </span>
                      )}
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      <span
                        className="font-mono-ide text-[10px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        L{inc.line_no}
                      </span>
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          onOpenArticle(
                            {
                              lawPath: inc.source_law,
                              lawTitle: inc.source_law_title,
                              file: inc.source_file,
                              articleNum: inc.source_article_num,
                              caption: inc.source_caption || null,
                              highlightLine: inc.line_no,
                            },
                            true
                          );
                        }}
                        title="分割で開く"
                        className="p-0.5 rounded opacity-65 group-hover:opacity-100 hover:bg-white/10 cursor-pointer"
                        style={{ color: 'var(--accent-junyo)' }}
                      >
                        <Columns2 className="w-3 h-3" />
                      </button>
                    </div>
                  </div>

                  <div className="flex items-baseline gap-1.5 min-w-0">
                    <span
                      className="text-xs font-semibold truncate"
                      style={{ color: 'var(--text-primary)' }}
                    >
                      {inc.source_law_title}
                    </span>
                    <span
                      className="text-[11px] font-semibold shrink-0"
                      style={{ color: 'var(--accent-junyo)' }}
                    >
                      {artLabel}
                    </span>
                  </div>

                  {inc.snippet && (
                    <p
                      className="text-[11px] leading-relaxed line-clamp-2"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      {inc.snippet}
                    </p>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
