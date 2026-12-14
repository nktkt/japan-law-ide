import { useEffect, useState } from 'react';
import {
  ArrowUpDown,
  Columns2,
  Landmark,
  Loader2,
  Scale,
  Search,
  X,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  CaseCourtGroupCount,
  CaseSummary,
  CaseTypeCount,
  CaseYearCount,
  HealthResponse,
  NavLocation,
} from '../../types/api';
import {
  caseToNavLocation,
  getCaseDisplayTitle,
  getCourtBadgeStyle,
} from '../../utils/caselaw';
import { formatNumber } from '../../utils/format';

export interface CaselawLawFilter {
  lawPath: string;
  lawTitle: string;
}

interface CaselawViewProps {
  activeCaseId: string | null;
  health: HealthResponse | null;
  lawFilter: CaselawLawFilter | null;
  onClearLawFilter: () => void;
  onOpenLocation: (loc: NavLocation, openToSide?: boolean) => void;
}

export function CaselawView({
  activeCaseId,
  health,
  lawFilter,
  onClearLawFilter,
  onOpenLocation,
}: CaselawViewProps) {
  const [query, setQuery] = useState('');
  const [debouncedQuery, setDebouncedQuery] = useState('');
  const [selectedCourtGroup, setSelectedCourtGroup] = useState('');
  const [selectedCaseType, setSelectedCaseType] = useState('');
  const [selectedYear, setSelectedYear] = useState<string>('');
  const [sort, setSort] = useState<'date_desc' | 'date_asc'>('date_desc');

  const [cases, setCases] = useState<CaseSummary[]>([]);
  const [total, setTotal] = useState(0);
  const [courtGroups, setCourtGroups] = useState<CaseCourtGroupCount[]>([]);
  const [caseTypes, setCaseTypes] = useState<CaseTypeCount[]>([]);
  const [years, setYears] = useState<CaseYearCount[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const caselawIndexReady = health?.caselaw_index_ready;
  const caselawReady = health?.caselaw_ready;

  // Fetch global facets once (and refresh once caselaw index becomes ready) so filter options never disappear when filtered
  useEffect(() => {
    const controller = new AbortController();
    api
      .getCaselawStats(controller.signal)
      .then((stats) => {
        if (stats.court_groups.length > 0) setCourtGroups(stats.court_groups);
        if (stats.case_types.length > 0) setCaseTypes(stats.case_types);
        if (stats.years.length > 0) setYears(stats.years);
      })
      .catch(() => {});
    return () => controller.abort();
  }, [caselawIndexReady]);

  // Debounce search query
  useEffect(() => {
    const t = setTimeout(() => setDebouncedQuery(query.trim()), 220);
    return () => clearTimeout(t);
  }, [query]);

  // Fetch filtered cases (re-fetch when index transitions to ready too)
  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);

    api
      .getCases(
        {
          q: debouncedQuery || undefined,
          court_group: selectedCourtGroup || undefined,
          case_type: selectedCaseType || undefined,
          year: selectedYear ? parseInt(selectedYear, 10) : undefined,
          law: lawFilter?.lawPath || undefined,
          sort,
          limit: 40,
          offset: 0,
        },
        controller.signal
      )
      .then((res) => {
        setCases(res.items);
        setTotal(res.total);
        if (res.court_groups.length > 0) {
          setCourtGroups((prev) =>
            prev.length === 0 || !selectedCourtGroup ? res.court_groups : prev
          );
        }
        if (res.case_types.length > 0) {
          setCaseTypes((prev) =>
            prev.length === 0 || !selectedCaseType ? res.case_types : prev
          );
        }
        if (res.years.length > 0) {
          setYears((prev) =>
            prev.length === 0 || !selectedYear ? res.years : prev
          );
        }
      })
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err?.message || '判例一覧の取得に失敗しました');
          setCases([]);
        }
      })
      .finally(() => setLoading(false));

    return () => controller.abort();
  }, [
    debouncedQuery,
    selectedCourtGroup,
    selectedCaseType,
    selectedYear,
    lawFilter?.lawPath,
    sort,
    caselawIndexReady,
  ]);

  const loadMore = async () => {
    if (loadingMore || cases.length >= total) return;
    setLoadingMore(true);
    try {
      const res = await api.getCases({
        q: debouncedQuery || undefined,
        court_group: selectedCourtGroup || undefined,
        case_type: selectedCaseType || undefined,
        year: selectedYear ? parseInt(selectedYear, 10) : undefined,
        law: lawFilter?.lawPath || undefined,
        sort,
        limit: 40,
        offset: cases.length,
      });
      setCases((prev) => [...prev, ...res.items]);
      setTotal(res.total);
    } finally {
      setLoadingMore(false);
    }
  };

  const hasActiveFilters = Boolean(
    debouncedQuery || selectedCourtGroup || selectedCaseType || selectedYear || lawFilter
  );

  const resetFilters = () => {
    setQuery('');
    setDebouncedQuery('');
    setSelectedCourtGroup('');
    setSelectedCaseType('');
    setSelectedYear('');
    if (lawFilter) onClearLawFilter();
  };

  return (
    <div className="flex flex-col h-full min-h-0">
      {/* Indexing / Availability Banner */}
      {caselawReady === false && (
        <div
          className="px-2.5 py-2 border-b text-[11px] shrink-0"
          style={{
            backgroundColor: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          判例データリポジトリが未配置です。
        </div>
      )}
      {caselawReady === true && caselawIndexReady === false && (
        <div
          className="px-2.5 py-2 border-b flex items-center gap-2 text-[11px] shrink-0"
          style={{
            backgroundColor: 'var(--accent-case-bg)',
            borderColor: 'var(--accent-case-border)',
            color: 'var(--accent-case)',
          }}
        >
          <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
          <span>判例インデックスを構築中… 完了次第自動で更新されます</span>
        </div>
      )}

      {/* Active Law Filter Pill (when jumping from Inspector) */}
      {lawFilter && (
        <div
          className="px-2.5 py-1.5 border-b flex items-center justify-between gap-1.5 text-[11px] shrink-0"
          style={{
            backgroundColor: 'var(--accent-ref-bg)',
            borderColor: 'color-mix(in srgb, var(--accent-ref) 35%, transparent)',
            color: 'var(--accent-ref)',
          }}
        >
          <span className="flex items-center gap-1.5 min-w-0 font-medium">
            <Scale className="w-3 h-3 shrink-0" />
            <span className="truncate">参照法令: {lawFilter.lawTitle}</span>
          </span>
          <button
            type="button"
            onClick={onClearLawFilter}
            title="法令フィルタを解除"
            className="p-0.5 rounded hover:bg-white/10 shrink-0 cursor-pointer"
          >
            <X className="w-3 h-3" />
          </button>
        </div>
      )}

      {/* Search + Filter Controls */}
      <div
        className="px-2.5 py-2 border-b space-y-2 shrink-0"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        {/* Search Input */}
        <div className="relative">
          <Search
            className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
            style={{ color: 'var(--text-muted)' }}
          />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="事件名・事件番号・本文キーワードで検索…"
            className="w-full h-7 pl-8 pr-7 rounded-md border text-xs outline-none transition-colors"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-primary)',
            }}
          />
          {query && (
            <button
              type="button"
              onClick={() => setQuery('')}
              className="absolute right-2 top-1/2 -translate-y-1/2 cursor-pointer"
              style={{ color: 'var(--text-muted)' }}
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        {/* Court Group Pills */}
        {courtGroups.length > 0 && (
          <div className="flex flex-wrap gap-1">
            <button
              type="button"
              onClick={() => setSelectedCourtGroup('')}
              className="px-2 py-0.5 rounded text-[11px] border transition-colors cursor-pointer"
              style={{
                backgroundColor: !selectedCourtGroup ? 'var(--accent-case-bg)' : 'var(--bg-canvas)',
                borderColor: !selectedCourtGroup
                  ? 'var(--accent-case-border)'
                  : 'var(--border-subtle)',
                color: !selectedCourtGroup ? 'var(--accent-case)' : 'var(--text-secondary)',
                fontWeight: !selectedCourtGroup ? 600 : 400,
              }}
            >
              すべて
            </button>
            {courtGroups.map((cg) => {
              const active = selectedCourtGroup === cg.group;
              const isSupreme = cg.group === 'supreme';
              const isHigh = cg.group === 'high' || cg.group === 'ip_high';
              const activeBg = isSupreme
                ? 'var(--accent-case-bg)'
                : isHigh
                  ? 'var(--accent-highcourt-bg)'
                  : 'var(--bg-active)';
              const activeBorder = isSupreme
                ? 'var(--accent-case-border)'
                : isHigh
                  ? 'var(--accent-highcourt-border)'
                  : 'var(--border-strong)';
              const activeColor = isSupreme
                ? 'var(--accent-case)'
                : isHigh
                  ? 'var(--accent-highcourt)'
                  : 'var(--text-primary)';

              return (
                <button
                  key={cg.group}
                  type="button"
                  onClick={() => setSelectedCourtGroup(active ? '' : cg.group)}
                  title={`${cg.label} (${formatNumber(cg.count)}件)`}
                  className="px-2 py-0.5 rounded text-[11px] border transition-colors cursor-pointer"
                  style={{
                    backgroundColor: active ? activeBg : 'var(--bg-canvas)',
                    borderColor: active ? activeBorder : 'var(--border-subtle)',
                    color: active ? activeColor : 'var(--text-secondary)',
                    fontWeight: active ? 600 : 400,
                  }}
                >
                  {cg.label}
                </button>
              );
            })}
          </div>
        )}

        {/* Case Type Pills */}
        {caseTypes.length > 0 && (
          <div className="flex flex-wrap gap-1">
            <button
              type="button"
              onClick={() => setSelectedCaseType('')}
              className="px-1.5 py-0.5 rounded text-[10.5px] border transition-colors cursor-pointer"
              style={{
                backgroundColor: !selectedCaseType ? 'var(--bg-active)' : 'var(--bg-canvas)',
                borderColor: !selectedCaseType ? 'var(--border-strong)' : 'var(--border-subtle)',
                color: !selectedCaseType ? 'var(--text-primary)' : 'var(--text-muted)',
              }}
            >
              全種別
            </button>
            {caseTypes.slice(0, 6).map((ct) => {
              const active = selectedCaseType === ct.case_type;
              return (
                <button
                  key={ct.case_type}
                  type="button"
                  onClick={() => setSelectedCaseType(active ? '' : ct.case_type)}
                  title={`${ct.case_type} (${formatNumber(ct.count)}件)`}
                  className="px-1.5 py-0.5 rounded text-[10.5px] border transition-colors cursor-pointer"
                  style={{
                    backgroundColor: active ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
                    borderColor: active
                      ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                      : 'var(--border-subtle)',
                    color: active ? 'var(--accent-ref)' : 'var(--text-secondary)',
                    fontWeight: active ? 600 : 400,
                  }}
                >
                  {ct.case_type}
                </button>
              );
            })}
          </div>
        )}

        {/* Year Dropdown + Sort Toggle + Count */}
        <div className="flex items-center justify-between gap-1.5 pt-0.5">
          <div className="flex items-center gap-1.5 min-w-0">
            <select
              value={selectedYear}
              onChange={(e) => setSelectedYear(e.target.value)}
              aria-label="裁判年で絞り込み"
              className="h-6 px-1.5 rounded border text-[11px] font-mono-ide outline-none cursor-pointer"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: selectedYear ? 'var(--accent-case-border)' : 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            >
              <option value="">すべての年</option>
              {years.map((y) => (
                <option key={y.year} value={String(y.year)}>
                  {y.year}年 ({formatNumber(y.count)})
                </option>
              ))}
            </select>

            <button
              type="button"
              onClick={() => setSort((s) => (s === 'date_desc' ? 'date_asc' : 'date_desc'))}
              title="並び順を切り替え"
              className="h-6 px-2 rounded border text-[10.5px] inline-flex items-center gap-1 transition-colors cursor-pointer shrink-0"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-secondary)',
              }}
            >
              <ArrowUpDown className="w-3 h-3" />
              <span>{sort === 'date_desc' ? '新しい順' : '古い順'}</span>
            </button>
          </div>

          <span
            className="font-mono-ide text-[10.5px] shrink-0"
            style={{ color: 'var(--text-muted)' }}
          >
            {formatNumber(total)}件
          </span>
        </div>
      </div>

      {/* Scrollable Case Cards List */}
      <div className="flex-1 overflow-y-auto p-2 space-y-1.5">
        {loading ? (
          <div
            className="py-10 flex items-center justify-center gap-2 text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            <Loader2 className="w-4 h-4 animate-spin" />
            <span>判例を読み込み中…</span>
          </div>
        ) : error ? (
          <div
            className="p-3 rounded-md border text-xs"
            style={{
              borderColor: 'var(--border-default)',
              color: 'var(--diff-del-text)',
            }}
          >
            {error}
          </div>
        ) : cases.length === 0 ? (
          <div className="py-10 px-4 text-center space-y-2">
            <Landmark
              className="w-7 h-7 mx-auto opacity-30"
              style={{ color: 'var(--text-muted)' }}
            />
            <div className="text-xs" style={{ color: 'var(--text-muted)' }}>
              該当する判例が見つかりません
            </div>
            {hasActiveFilters && (
              <button
                type="button"
                onClick={resetFilters}
                className="px-2.5 py-1 rounded border text-[11px] cursor-pointer"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-default)',
                  color: 'var(--accent-ref)',
                }}
              >
                フィルタをリセット
              </button>
            )}
          </div>
        ) : (
          <>
            {cases.map((c) => {
              const isActive = activeCaseId === c.case_id;
              const badge = getCourtBadgeStyle(c.court_group, c.court, c.court_group_label);
              const title = getCaseDisplayTitle(c);
              const showCaseNoLine = Boolean(c.case_no && c.case_no.trim() !== title.trim());
              const visibleLaws = (c.cited_law_titles || []).slice(0, 3);
              const extraLaws = Math.max(0, (c.cited_law_titles || []).length - visibleLaws.length);

              return (
                <div
                  key={c.case_id}
                  onClick={(e) =>
                    onOpenLocation(caseToNavLocation(c), e.metaKey || e.ctrlKey)
                  }
                  role="button"
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      onOpenLocation(caseToNavLocation(c), e.metaKey || e.ctrlKey);
                    }
                  }}
                  className="group rounded-md border p-2 space-y-1.5 transition-colors cursor-pointer"
                  style={{
                    backgroundColor: isActive ? 'var(--bg-active)' : 'var(--bg-canvas)',
                    borderColor: isActive ? 'var(--accent-case-border)' : 'var(--border-subtle)',
                  }}
                >
                  {/* Top Meta Row: Court Badge + Date + Type + Split Open */}
                  <div className="flex items-center justify-between gap-1.5">
                    <div className="flex items-center gap-1.5 min-w-0 flex-wrap">
                      <span
                        className="px-1.5 py-0.2 rounded border text-[10px] font-semibold shrink-0"
                        style={{
                          backgroundColor: badge.bg,
                          borderColor: badge.border,
                          color: badge.color,
                        }}
                      >
                        {badge.label}
                      </span>
                      {c.decision_date && (
                        <span
                          className="font-mono-ide text-[10.5px] shrink-0"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          {c.decision_date}
                        </span>
                      )}
                      {c.case_type && (
                        <span
                          className="text-[10px] px-1 rounded shrink-0"
                          style={{
                            backgroundColor: 'var(--bg-hover)',
                            color: 'var(--text-muted)',
                          }}
                        >
                          {c.case_type}
                        </span>
                      )}
                    </div>

                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onOpenLocation(caseToNavLocation(c), true);
                      }}
                      title="右ペイン（分割表示）で開く"
                      className="p-1 rounded opacity-55 group-hover:opacity-100 hover:bg-white/10 transition-opacity shrink-0 cursor-pointer"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      <Columns2 className="w-3 h-3" />
                    </button>
                  </div>

                  {/* Case Name / Excerpt */}
                  <div
                    className="text-xs font-semibold leading-snug line-clamp-2"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    {title}
                  </div>

                  {/* Case Number */}
                  {showCaseNoLine && (
                    <div
                      className="font-mono-ide text-[10px] truncate"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {c.case_no}
                    </div>
                  )}

                  {/* Cited Law Chips */}
                  {visibleLaws.length > 0 && (
                    <div className="flex items-center flex-wrap gap-1 pt-0.5">
                      {visibleLaws.map((lawTitle, i) => (
                        <span
                          key={`${lawTitle}-${i}`}
                          className="px-1.5 py-0.2 rounded text-[9.5px] truncate max-w-[120px]"
                          style={{
                            backgroundColor: 'var(--accent-ref-bg)',
                            color: 'var(--accent-ref)',
                          }}
                        >
                          {lawTitle}
                        </span>
                      ))}
                      {extraLaws > 0 && (
                        <span
                          className="font-mono-ide text-[9.5px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          +{extraLaws}
                        </span>
                      )}
                    </div>
                  )}
                </div>
              );
            })}

            {cases.length < total && (
              <button
                type="button"
                onClick={loadMore}
                disabled={loadingMore}
                className="w-full mt-1 py-1.5 rounded-md border text-xs flex items-center justify-center gap-1.5 transition-colors cursor-pointer"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-default)',
                  color: 'var(--text-secondary)',
                }}
              >
                {loadingMore && <Loader2 className="w-3 h-3 animate-spin" />}
                <span>
                  さらに読み込む（{formatNumber(cases.length)} / {formatNumber(total)}）
                </span>
              </button>
            )}
          </>
        )}
      </div>
    </div>
  );
}
