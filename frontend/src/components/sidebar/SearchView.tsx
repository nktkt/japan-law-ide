import { useEffect, useRef, useState } from 'react';
import { Columns2, FileText, Landmark, Loader2, Scale, Search, X } from 'lucide-react';
import { api } from '../../api/client';
import type { LawSummary, NavLocation, SearchResponse } from '../../types/api';
import {
  caseToNavLocation,
  getCaseDisplayTitle,
  getCourtBadgeStyle,
} from '../../utils/caselaw';
import { formatArticleLabel } from '../../utils/format';
import { parseMarkSnippet } from '../../utils/text';

interface SearchViewProps {
  activeLawPath: string | null;
  activeLawTitle: string | null;
  focusTrigger: number;
  externalQuery?: string | null;
  externalQuerySignal?: number;
  onSelectLaw: (law: LawSummary) => void;
  onOpenArticle: (loc: NavLocation, openToSide?: boolean) => void;
}

export function SearchView({
  activeLawPath,
  activeLawTitle,
  focusTrigger,
  externalQuery,
  externalQuerySignal = 0,
  onSelectLaw,
  onOpenArticle,
}: SearchViewProps) {
  const [query, setQuery] = useState(externalQuery || '');
  const [scope, setScope] = useState<'all' | 'laws' | 'articles' | 'cases'>('all');
  const [currentLawOnly, setCurrentLawOnly] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<SearchResponse | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (externalQuerySignal > 0 && externalQuery !== undefined && externalQuery !== null) {
      setQuery(externalQuery);
      setScope('all');
      setCurrentLawOnly(false);
    }
  }, [externalQuery, externalQuerySignal]);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, [focusTrigger]);

  useEffect(() => {
    const trimmed = query.trim();
    if (!trimmed) {
      setResult(null);
      setError(null);
      setLoading(false);
      return;
    }

    const controller = new AbortController();
    const timer = setTimeout(() => {
      setLoading(true);
      setError(null);
      api
        .search(
          {
            q: trimmed,
            scope,
            law: currentLawOnly && activeLawPath ? activeLawPath : undefined,
            limit: 50,
          },
          controller.signal
        )
        .then((res) => setResult(res))
        .catch((err) => {
          if (err?.name !== 'AbortError') {
            setError(err?.message || '検索に失敗しました');
          }
        })
        .finally(() => setLoading(false));
    }, 240);

    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [query, scope, currentLawOnly, activeLawPath]);

  const presets = ['年次有給休暇', '不法行為', '個人情報', '解雇', '表現の自由'];

  return (
    <div className="flex flex-col h-full min-h-0">
      <div
        className="p-2.5 border-b space-y-2 shrink-0"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="relative">
          <Search
            className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
            style={{ color: 'var(--text-muted)' }}
          />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="法令・条文・判例を横断検索…"
            className="w-full h-8 pl-8 pr-7 rounded-md border text-xs outline-none"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-primary)',
            }}
          />
          {query && (
            <button
              onClick={() => setQuery('')}
              className="absolute right-2 top-1/2 -translate-y-1/2 cursor-pointer"
              style={{ color: 'var(--text-muted)' }}
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        {/* Scope pills */}
        <div className="flex items-center gap-1">
          {(
            [
              ['all', 'すべて'],
              ['laws', '法令名'],
              ['articles', '条文本文'],
              ['cases', '判例'],
            ] as const
          ).map(([id, label]) => {
            const isCaseScope = id === 'cases';
            const isActive = scope === id;
            return (
              <button
                key={id}
                onClick={() => setScope(id)}
                className="flex-1 py-1 px-1 rounded text-[10.5px] whitespace-nowrap border transition-colors cursor-pointer"
                style={{
                  backgroundColor: isActive
                    ? isCaseScope
                      ? 'var(--accent-case-bg)'
                      : 'var(--accent-ref-bg)'
                    : 'var(--bg-canvas)',
                  borderColor: isActive
                    ? isCaseScope
                      ? 'var(--accent-case-border)'
                      : 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                    : 'var(--border-subtle)',
                  color: isActive
                    ? isCaseScope
                      ? 'var(--accent-case)'
                      : 'var(--accent-ref)'
                    : 'var(--text-secondary)',
                  fontWeight: isActive ? 600 : 400,
                }}
              >
                {label}
              </button>
            );
          })}
        </div>

        {activeLawPath && scope !== 'cases' && (
          <label
            className="flex items-center gap-2 text-[11px] cursor-pointer select-none"
            style={{ color: 'var(--text-secondary)' }}
          >
            <input
              type="checkbox"
              checked={currentLawOnly}
              onChange={(e) => setCurrentLawOnly(e.target.checked)}
              className="rounded accent-sky-500"
            />
            <span className="truncate">
              現在の法令のみ（{activeLawTitle || activeLawPath}）
            </span>
          </label>
        )}
      </div>

      {/* Results */}
      <div className="flex-1 overflow-y-auto p-2 space-y-3">
        {!query.trim() ? (
          <div className="p-2 space-y-2.5">
            <p className="text-xs leading-relaxed" style={{ color: 'var(--text-muted)' }}>
              全法令の条文本文・法令名・判例を横断検索できます。ショートカット{' '}
              <kbd className="font-mono-ide px-1 py-0.5 rounded border text-[10px]">⌘⇧F</kbd>
            </p>
            <div className="flex flex-wrap gap-1.5">
              {presets.map((p) => (
                <button
                  key={p}
                  onClick={() => setQuery(p)}
                  className="px-2 py-1 rounded-md border text-[11px] transition-colors cursor-pointer"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  {p}
                </button>
              ))}
            </div>
          </div>
        ) : loading ? (
          <div
            className="py-8 flex items-center justify-center gap-2 text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            <Loader2 className="w-4 h-4 animate-spin" />
            <span>全文検索中…</span>
          </div>
        ) : error ? (
          <div className="p-3 text-xs rounded-md border" style={{ color: 'var(--diff-del-text)' }}>
            {error}
          </div>
        ) : result ? (
          <>
            {result.laws.length === 0 &&
              result.articles.length === 0 &&
              (result.cases?.length ?? 0) === 0 && (
                <div className="py-8 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
                  「{result.query}」に一致する結果はありません
                </div>
              )}

            {result.laws.length > 0 && (
              <div className="space-y-1">
                <div
                  className="px-1 text-[11px] font-semibold flex items-center justify-between"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <span>法令名一致</span>
                  <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
                    {result.laws.length}件
                  </span>
                </div>
                {result.laws.map((law) => (
                  <button
                    key={law.law_path}
                    onClick={() => onSelectLaw(law)}
                    className="w-full text-left p-2 rounded-md border transition-colors cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-canvas)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    <div className="flex items-center gap-1.5">
                      <Scale className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-ref)' }} />
                      <span className="text-xs font-medium truncate" style={{ color: 'var(--text-primary)' }}>
                        {law.title}
                      </span>
                    </div>
                    <div
                      className="text-[10px] mt-0.5 flex items-center justify-between"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <span className="truncate">{law.law_num}</span>
                      <span>{law.kind_label}</span>
                    </div>
                  </button>
                ))}
              </div>
            )}

            {result.articles.length > 0 && (
              <div className="space-y-1.5">
                <div
                  className="px-1 text-[11px] font-semibold flex items-center justify-between"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <span>条文ヒット</span>
                  <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
                    {result.articles.length}件
                  </span>
                </div>
                {result.articles.map((hit, idx) => {
                  const snippetParts = parseMarkSnippet(hit.snippet || '');
                  return (
                    <button
                      key={`${hit.law_path}-${hit.file}-${idx}`}
                      onClick={() =>
                        onOpenArticle({
                          lawPath: hit.law_path,
                          lawTitle: hit.law_title,
                          file: hit.file,
                          articleNum: hit.article_num,
                          caption: hit.caption || null,
                          hasMishiko: hit.has_mishiko,
                        })
                      }
                      className="w-full text-left p-2 rounded-md border transition-colors cursor-pointer hover:border-sky-500/50"
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <div className="flex items-center justify-between gap-1.5">
                        <div className="flex items-center gap-1.5 min-w-0">
                          <FileText className="w-3 h-3 shrink-0" style={{ color: 'var(--accent-ref)' }} />
                          <span className="text-xs font-semibold truncate" style={{ color: 'var(--text-primary)' }}>
                            {hit.law_title}
                          </span>
                          <span
                            className="text-[11px] font-medium shrink-0"
                            style={{ color: 'var(--accent-ref)' }}
                          >
                            {formatArticleLabel(hit.article_num, hit.file)}
                          </span>
                        </div>
                        {hit.has_mishiko && (
                          <span
                            className="w-2 h-2 rounded-full shrink-0"
                            style={{ backgroundColor: 'var(--accent-mishiko)' }}
                          />
                        )}
                      </div>
                      {hit.caption && (
                        <div className="text-[10px] mt-0.5" style={{ color: 'var(--text-muted)' }}>
                          {hit.caption}
                        </div>
                      )}
                      {snippetParts.length > 0 && (
                        <p
                          className="text-[11px] leading-relaxed mt-1 line-clamp-3"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          {snippetParts.map((part, i) =>
                            part.highlighted ? (
                              <mark key={i} className="search-mark">
                                {part.text}
                              </mark>
                            ) : (
                              <span key={i}>{part.text}</span>
                            )
                          )}
                        </p>
                      )}
                    </button>
                  );
                })}
              </div>
            )}

            {result.cases && result.cases.length > 0 && (
              <div className="space-y-1.5">
                <div
                  className="px-1 text-[11px] font-semibold flex items-center justify-between"
                  style={{ color: 'var(--accent-case)' }}
                >
                  <span className="flex items-center gap-1">
                    <Landmark className="w-3 h-3" />
                    <span>判例ヒット</span>
                  </span>
                  <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
                    {result.cases.length}件
                  </span>
                </div>
                {result.cases.map((hit, idx) => {
                  const badge = getCourtBadgeStyle(
                    hit.court_group,
                    hit.court,
                    hit.court_group_label
                  );
                  const title = getCaseDisplayTitle(hit);
                  const snippetParts = parseMarkSnippet(hit.snippet || '');
                  return (
                    <div
                      key={`${hit.case_id}-${idx}`}
                      role="button"
                      tabIndex={0}
                      onClick={(e) =>
                        onOpenArticle(caseToNavLocation(hit), e.metaKey || e.ctrlKey)
                      }
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') {
                          onOpenArticle(caseToNavLocation(hit), e.metaKey || e.ctrlKey);
                        }
                      }}
                      className="group w-full text-left p-2 rounded-md border transition-colors cursor-pointer"
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <div className="flex items-center justify-between gap-1.5">
                        <div className="flex items-center gap-1.5 min-w-0 flex-wrap">
                          <span
                            className="px-1.5 py-0.2 rounded border text-[9.5px] font-semibold shrink-0"
                            style={{
                              backgroundColor: badge.bg,
                              borderColor: badge.border,
                              color: badge.color,
                            }}
                          >
                            {badge.label}
                          </span>
                          {hit.decision_date && (
                            <span
                              className="font-mono-ide text-[10px] shrink-0"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {hit.decision_date}
                            </span>
                          )}
                          {hit.case_type && (
                            <span
                              className="text-[9.5px] px-1 rounded shrink-0"
                              style={{
                                backgroundColor: 'var(--bg-hover)',
                                color: 'var(--text-muted)',
                              }}
                            >
                              {hit.case_type}
                            </span>
                          )}
                        </div>
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            onOpenArticle(caseToNavLocation(hit), true);
                          }}
                          title="右ペイン（分割表示）で開く"
                          className="p-0.5 rounded opacity-50 group-hover:opacity-100 hover:bg-white/10 shrink-0 cursor-pointer"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          <Columns2 className="w-3 h-3" />
                        </button>
                      </div>

                      <div
                        className="text-xs font-semibold leading-snug mt-1 line-clamp-2"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {title}
                      </div>

                      {hit.case_no && hit.case_no !== title && (
                        <div
                          className="font-mono-ide text-[10px] truncate mt-0.5"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {hit.case_no}
                        </div>
                      )}

                      {snippetParts.length > 0 && (
                        <p
                          className="text-[11px] leading-relaxed mt-1 line-clamp-3"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          {snippetParts.map((part, i) =>
                            part.highlighted ? (
                              <mark key={i} className="search-mark">
                                {part.text}
                              </mark>
                            ) : (
                              <span key={i}>{part.text}</span>
                            )
                          )}
                        </p>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </>
        ) : null}
      </div>
    </div>
  );
}
