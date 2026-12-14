import { useEffect, useMemo, useState } from 'react';
import {
  Calendar,
  CalendarDays,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  GitBranch,
  List,
  Loader2,
  Search,
  Sparkles,
  X,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  MishikoCalendarDay,
  MishikoCalendarMonth,
  MishikoCalendarResponse,
  MishikoUpcomingItem,
  MishikoUpcomingResponse,
  NavLocation,
} from '../../types/api';
import { formatArticleLabel, formatNumber } from '../../utils/format';

export type MishikoViewMode = 'list' | 'calendar';

interface MishikoViewProps {
  initialMode?: MishikoViewMode;
  targetMonth?: string | null;
  modeSignal?: number;
  onOpenArticle: (loc: NavLocation) => void;
}

const WEEKDAYS_JA = ['日', '月', '火', '水', '木', '金', '土'] as const;

function buildCalendarCells(year: number, month: number): Array<number | null> {
  const firstDayOfWeek = new Date(year, month - 1, 1).getDay(); // 0=Sun..6=Sat
  const daysInMonth = new Date(year, month, 0).getDate();
  const cells: Array<number | null> = [];
  for (let i = 0; i < firstDayOfWeek; i++) cells.push(null);
  for (let d = 1; d <= daysInMonth; d++) cells.push(d);
  while (cells.length % 7 !== 0) cells.push(null);
  return cells;
}

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

export function MishikoView({
  initialMode = 'list',
  targetMonth = null,
  modeSignal = 0,
  onOpenArticle,
}: MishikoViewProps) {
  const [viewMode, setViewMode] = useState<MishikoViewMode>(initialMode);
  const [query, setQuery] = useState('');
  const [debouncedQuery, setDebouncedQuery] = useState('');
  const [data, setData] = useState<MishikoUpcomingResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [expandedLaws, setExpandedLaws] = useState<Record<string, boolean>>({});

  // Calendar state
  const [calendarData, setCalendarData] = useState<MishikoCalendarResponse | null>(null);
  const [calendarLoading, setCalendarLoading] = useState(false);
  const [selectedYm, setSelectedYm] = useState<string | null>(targetMonth);
  const [selectedDate, setSelectedDate] = useState<string | null>(null);

  // Sync external mode / targetMonth navigation signals (e.g. from Command Palette or Analytics)
  useEffect(() => {
    if (modeSignal > 0) {
      setViewMode(initialMode);
      if (targetMonth) {
        setSelectedYm(targetMonth);
        setSelectedDate(null);
      }
    }
  }, [modeSignal, initialMode, targetMonth]);

  useEffect(() => {
    const t = setTimeout(() => setDebouncedQuery(query.trim()), 200);
    return () => clearTimeout(t);
  }, [query]);

  // Fetch list view data
  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    api
      .getMishikoUpcoming({ q: debouncedQuery || undefined, limit: 100 }, controller.signal)
      .then((res) => {
        setData(res);
        if (res.items.length > 0) {
          setExpandedLaws((prev) => {
            if (Object.keys(prev).length > 0) return prev;
            const initial: Record<string, boolean> = {};
            res.items.slice(0, 2).forEach((item) => {
              initial[item.law_path] = true;
            });
            return initial;
          });
        }
      })
      .catch(() => {})
      .finally(() => setLoading(false));
    return () => controller.abort();
  }, [debouncedQuery]);

  // Fetch calendar data when entering calendar mode
  useEffect(() => {
    if (viewMode !== 'calendar' || calendarData) return;
    const controller = new AbortController();
    setCalendarLoading(true);
    api
      .getMishikoCalendar({}, controller.signal)
      .then((res) => {
        setCalendarData(res);
        if (res.months.length > 0) {
          setSelectedYm((curr) => {
            if (curr && res.months.some((m) => m.ym === curr)) return curr;
            // Default to earliest upcoming month (or first available)
            return res.months[0].ym;
          });
        }
      })
      .catch(() => {})
      .finally(() => setCalendarLoading(false));
    return () => controller.abort();
  }, [viewMode, calendarData]);

  // Quick-jump hotspot months (top 4 months by law_count, ordered chronologically)
  const hotMonths = useMemo<MishikoCalendarMonth[]>(() => {
    if (!calendarData) return [];
    return [...calendarData.months]
      .sort((a, b) => b.law_count - a.law_count || a.ym.localeCompare(b.ym))
      .slice(0, 5)
      .sort((a, b) => a.ym.localeCompare(b.ym));
  }, [calendarData]);

  const activeMonthObj = useMemo<MishikoCalendarMonth | null>(() => {
    if (!calendarData || calendarData.months.length === 0) return null;
    if (selectedYm) {
      const found = calendarData.months.find((m) => m.ym === selectedYm);
      if (found) return found;
    }
    return calendarData.months[0];
  }, [calendarData, selectedYm]);

  // Keep selectedDate defaulted to first highlighted date in active month
  useEffect(() => {
    if (!activeMonthObj) {
      setSelectedDate(null);
      return;
    }
    if (
      !selectedDate ||
      !activeMonthObj.days.some((d) => d.date === selectedDate)
    ) {
      setSelectedDate(activeMonthObj.days[0]?.date ?? null);
    }
  }, [activeMonthObj, selectedDate]);

  const activeMonthIdx = useMemo(() => {
    if (!calendarData || !activeMonthObj) return -1;
    return calendarData.months.findIndex((m) => m.ym === activeMonthObj.ym);
  }, [calendarData, activeMonthObj]);

  const dayMap = useMemo(() => {
    const map = new Map<string, MishikoCalendarDay>();
    if (activeMonthObj) {
      for (const d of activeMonthObj.days) {
        map.set(d.date, d);
      }
    }
    return map;
  }, [activeMonthObj]);

  const selectedDayObj = selectedDate ? dayMap.get(selectedDate) ?? null : null;

  const calendarCells = useMemo(() => {
    if (!activeMonthObj) return [];
    return buildCalendarCells(activeMonthObj.year, activeMonthObj.month);
  }, [activeMonthObj]);

  // Group list items by scheduled in_force_date
  const grouped = useMemo(() => {
    if (!data) return [];
    const map = new Map<string, MishikoUpcomingItem[]>();
    for (const item of data.items) {
      const key = item.in_force_date || '施行日未定 / 政令委任';
      const arr = map.get(key) || [];
      arr.push(item);
      map.set(key, arr);
    }
    return Array.from(map.entries()).sort(([a], [b]) => {
      const aIso = /^\d{4}-\d{2}-\d{2}/.test(a);
      const bIso = /^\d{4}-\d{2}-\d{2}/.test(b);
      if (aIso && bIso) return a.localeCompare(b);
      if (aIso) return -1;
      if (bIso) return 1;
      return a.localeCompare(b);
    });
  }, [data]);

  const statusColor = (st: string) => {
    const s = st.toUpperCase();
    if (s.startsWith('A')) return 'var(--diff-add-text)';
    if (s.startsWith('D')) return 'var(--diff-del-text)';
    return 'var(--accent-mishiko)';
  };

  const stepMonth = (delta: number) => {
    if (!calendarData || activeMonthIdx === -1) return;
    const nextIdx = activeMonthIdx + delta;
    if (nextIdx >= 0 && nextIdx < calendarData.months.length) {
      setSelectedYm(calendarData.months[nextIdx].ym);
      setSelectedDate(null);
    }
  };

  const getIntensityAlpha = (lawCount: number): number => {
    if (lawCount >= 30) return 0.42;
    if (lawCount >= 10) return 0.3;
    if (lawCount >= 3) return 0.2;
    return 0.13;
  };

  return (
    <div className="flex flex-col h-full min-h-0">
      {/* Header banner + Segmented List / Calendar Toggle */}
      <div
        className="p-2.5 border-b space-y-2 shrink-0"
        style={{
          borderColor: 'var(--border-subtle)',
          backgroundColor: 'var(--accent-mishiko-bg)',
        }}
      >
        <div className="flex items-center justify-between gap-1">
          <div
            className="flex items-center gap-1.5 text-xs font-semibold truncate"
            style={{ color: 'var(--accent-mishiko)' }}
          >
            <GitBranch className="w-3.5 h-3.5 shrink-0" />
            <span className="truncate">mishiko（未施行改正）</span>
          </div>
          {(calendarData || data) && (
            <span
              className="font-mono-ide text-[10px] shrink-0"
              style={{ color: 'var(--text-secondary)' }}
            >
              {formatNumber(calendarData?.total_laws ?? data?.total_laws ?? 0)}法令
            </span>
          )}
        </div>

        {/* Segmented Toggle: リスト | カレンダー */}
        <div
          className="grid grid-cols-2 rounded-md border p-0.5 text-[11px]"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            borderColor: 'var(--accent-mishiko-border)',
          }}
        >
          <button
            type="button"
            onClick={() => setViewMode('list')}
            className="h-6 rounded flex items-center justify-center gap-1.5 cursor-pointer transition-colors"
            style={{
              backgroundColor: viewMode === 'list' ? 'var(--accent-mishiko-bg)' : 'transparent',
              color: viewMode === 'list' ? 'var(--accent-mishiko)' : 'var(--text-muted)',
              fontWeight: viewMode === 'list' ? 600 : 400,
            }}
          >
            <List className="w-3.5 h-3.5" />
            <span>リスト</span>
          </button>
          <button
            type="button"
            onClick={() => setViewMode('calendar')}
            className="h-6 rounded flex items-center justify-center gap-1.5 cursor-pointer transition-colors"
            style={{
              backgroundColor:
                viewMode === 'calendar' ? 'var(--accent-mishiko-bg)' : 'transparent',
              color: viewMode === 'calendar' ? 'var(--accent-mishiko)' : 'var(--text-muted)',
              fontWeight: viewMode === 'calendar' ? 600 : 400,
            }}
          >
            <CalendarDays className="w-3.5 h-3.5" />
            <span>カレンダー</span>
          </button>
        </div>

        {/* Search input (shown in List view) */}
        {viewMode === 'list' && (
          <div className="relative">
            <Search
              className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
              style={{ color: 'var(--text-muted)' }}
            />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="施行予定の法令を検索…"
              className="w-full h-7 pl-8 pr-7 rounded-md border text-xs outline-none"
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
        )}
      </div>

      {/* Mode Content */}
      {viewMode === 'calendar' ? (
        <div className="flex-1 overflow-y-auto p-2.5 space-y-3">
          {calendarLoading ? (
            <div
              className="py-10 flex items-center justify-center gap-2 text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              <Loader2 className="w-4 h-4 animate-spin" />
              <span>施行予定カレンダーを構築中…</span>
            </div>
          ) : !activeMonthObj || !calendarData ? (
            <div className="py-8 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
              施行日が確定している未施行改正はありません
            </div>
          ) : (
            <>
              {/* Quick-jump hotspot months */}
              {hotMonths.length > 0 && (
                <div className="space-y-1">
                  <div
                    className="text-[10px] font-semibold"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    改正集中月（クイック移動）
                  </div>
                  <div className="flex flex-wrap gap-1">
                    {hotMonths.map((m) => {
                      const active = m.ym === activeMonthObj.ym;
                      return (
                        <button
                          key={m.ym}
                          type="button"
                          onClick={() => {
                            setSelectedYm(m.ym);
                            setSelectedDate(null);
                          }}
                          className="px-1.5 py-0.5 rounded border font-mono-ide text-[10px] inline-flex items-center gap-1 cursor-pointer transition-colors"
                          style={{
                            backgroundColor: active
                              ? 'var(--accent-mishiko)'
                              : 'var(--bg-canvas)',
                            borderColor: active
                              ? 'var(--accent-mishiko)'
                              : 'var(--accent-mishiko-border)',
                            color: active ? '#0d1117' : 'var(--accent-mishiko)',
                            fontWeight: active ? 700 : 500,
                          }}
                        >
                          <span>{m.ym}</span>
                          <span className="opacity-80">({m.law_count})</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              {/* Month Switcher */}
              <div
                className="flex items-center justify-between px-2 py-1.5 rounded-md border"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <button
                  type="button"
                  onClick={() => stepMonth(-1)}
                  disabled={activeMonthIdx <= 0}
                  aria-label="前の施行予定月"
                  className="p-1 rounded hover:bg-white/10 disabled:opacity-30 cursor-pointer disabled:cursor-default"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <ChevronLeft className="w-4 h-4" />
                </button>
                <div className="text-center">
                  <div
                    className="text-xs font-bold font-mono-ide"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    {activeMonthObj.year}年{activeMonthObj.month}月
                  </div>
                  <div
                    className="text-[10px] font-mono-ide"
                    style={{ color: 'var(--accent-mishiko)' }}
                  >
                    {activeMonthObj.law_count}法令 / {activeMonthObj.article_count}条
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => stepMonth(1)}
                  disabled={activeMonthIdx >= calendarData.months.length - 1}
                  aria-label="次の施行予定月"
                  className="p-1 rounded hover:bg-white/10 disabled:opacity-30 cursor-pointer disabled:cursor-default"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <ChevronRight className="w-4 h-4" />
                </button>
              </div>

              {/* 7-Column Japanese Calendar Grid */}
              <div
                className="rounded-md border p-1.5"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div className="grid grid-cols-7 gap-0.5 mb-1">
                  {WEEKDAYS_JA.map((wd, idx) => (
                    <div
                      key={wd}
                      className="text-center text-[10px] font-semibold py-0.5 select-none"
                      style={{
                        color:
                          idx === 0
                            ? 'var(--diff-del-text)'
                            : idx === 6
                              ? 'var(--accent-ref)'
                              : 'var(--text-muted)',
                      }}
                    >
                      {wd}
                    </div>
                  ))}
                </div>

                <div className="grid grid-cols-7 gap-0.5">
                  {calendarCells.map((dayNum, cellIdx) => {
                    if (dayNum === null) {
                      return <div key={`empty-${cellIdx}`} className="h-10" />;
                    }
                    const dateStr = `${activeMonthObj.year}-${pad2(activeMonthObj.month)}-${pad2(dayNum)}`;
                    const dayInfo = dayMap.get(dateStr);
                    const hasChanges = Boolean(dayInfo && dayInfo.law_count > 0);
                    const isSelected = selectedDate === dateStr;

                    return (
                      <button
                        key={dateStr}
                        type="button"
                        disabled={!hasChanges}
                        onClick={() => setSelectedDate(dateStr)}
                        title={
                          dayInfo
                            ? `${dateStr}: ${dayInfo.law_count}法令 / ${dayInfo.article_count}条が施行予定`
                            : `${dateStr}: 施行予定なし`
                        }
                        className={`h-10 rounded flex flex-col items-center justify-center gap-0.5 transition-all ${
                          hasChanges ? 'cursor-pointer' : 'cursor-default opacity-50'
                        }`}
                        style={{
                          backgroundColor: isSelected
                            ? 'var(--accent-mishiko)'
                            : hasChanges
                              ? `color-mix(in srgb, var(--accent-mishiko) ${Math.round(
                                  getIntensityAlpha(dayInfo!.law_count) * 100
                                )}%, transparent)`
                              : 'transparent',
                          border: isSelected
                            ? '1px solid var(--accent-mishiko)'
                            : hasChanges
                              ? '1px solid var(--accent-mishiko-border)'
                              : '1px solid transparent',
                          color: isSelected
                            ? '#0d1117'
                            : hasChanges
                              ? 'var(--text-primary)'
                              : 'var(--text-muted)',
                        }}
                      >
                        <span className="font-mono-ide text-[11px] font-semibold leading-none">
                          {dayNum}
                        </span>
                        {hasChanges && (
                          <span
                            className="font-mono-ide text-[8.5px] leading-none font-bold px-1 rounded"
                            style={{
                              color: isSelected ? '#0d1117' : 'var(--accent-mishiko)',
                            }}
                          >
                            {dayInfo!.law_count}件
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Selected Date Law List */}
              {selectedDayObj ? (
                <div className="space-y-1.5">
                  <div
                    className="flex items-center justify-between text-[11px] font-semibold px-1"
                    style={{ color: 'var(--accent-mishiko)' }}
                  >
                    <span className="flex items-center gap-1 font-mono-ide">
                      <Calendar className="w-3 h-3" />
                      <span>{selectedDayObj.date} 施行</span>
                    </span>
                    <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
                      {selectedDayObj.law_count}法令 / {selectedDayObj.article_count}条
                    </span>
                  </div>

                  <div className="space-y-1.5">
                    {selectedDayObj.laws.map((law) => (
                      <button
                        key={law.law_path}
                        type="button"
                        onClick={() =>
                          onOpenArticle({
                            kind: 'article',
                            lawPath: law.law_path,
                            lawTitle: law.law_title,
                            file: law.sample_file || 'art-001.md',
                            hasMishiko: true,
                            mode: 'mishiko',
                          })
                        }
                        className="w-full text-left p-2 rounded-md border space-y-1 cursor-pointer transition-colors hover:border-purple-400/60"
                        style={{
                          backgroundColor: 'var(--bg-canvas)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      >
                        <div className="flex items-center justify-between gap-1.5">
                          <span
                            className="text-xs font-semibold truncate"
                            style={{ color: 'var(--text-primary)' }}
                          >
                            {law.law_title}
                          </span>
                          <span
                            className="font-mono-ide text-[10px] px-1.5 py-0.2 rounded shrink-0"
                            style={{
                              backgroundColor: 'var(--accent-mishiko-bg)',
                              color: 'var(--accent-mishiko)',
                            }}
                          >
                            {law.article_count}条 Diff →
                          </span>
                        </div>
                        <div
                          className="text-[10px] flex items-center gap-1.5 truncate"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {law.kind_label && (
                            <span
                              className="px-1 rounded shrink-0"
                              style={{ backgroundColor: 'var(--bg-hover)' }}
                            >
                              {law.kind_label}
                            </span>
                          )}
                          <span className="truncate">
                            {law.amending_law || law.law_num || law.law_path}
                          </span>
                        </div>
                        {law.date_note && (
                          <div
                            className="text-[10px] truncate"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            {law.date_note}
                          </div>
                        )}
                      </button>
                    ))}
                  </div>
                </div>
              ) : (
                <div className="py-4 text-center text-[11px]" style={{ color: 'var(--text-muted)' }}>
                  紫色のバッジが付いた日付をクリックすると施行予定法令を表示します
                </div>
              )}

              {calendarData.undated_count > 0 && (
                <div
                  className="text-[10px] px-2 py-1.5 rounded border text-center"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-muted)',
                  }}
                >
                  ※ ほか施行日未定・政令委任の法令が {calendarData.undated_count} 件あります（リスト表示で確認可能）
                </div>
              )}
            </>
          )}
        </div>
      ) : (
        /* Timeline list */
        <div className="flex-1 overflow-y-auto p-2 space-y-3">
          {loading ? (
            <div
              className="py-8 flex items-center justify-center gap-2 text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              <Loader2 className="w-4 h-4 animate-spin" />
              <span>施行予定データを取得中…</span>
            </div>
          ) : grouped.length === 0 ? (
            <div className="py-8 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
              該当する施行予定の改正はありません
            </div>
          ) : (
            grouped.map(([dateKey, items]) => (
              <div key={dateKey} className="space-y-1.5">
                <div
                  className="sticky top-0 z-10 py-1 px-2 rounded flex items-center justify-between text-[11px] font-semibold font-mono-ide backdrop-blur-sm"
                  style={{
                    backgroundColor: 'color-mix(in srgb, var(--bg-surface) 92%, transparent)',
                    color: 'var(--accent-mishiko)',
                    borderLeft: '2px solid var(--accent-mishiko)',
                  }}
                >
                  <span className="flex items-center gap-1.5">
                    <Calendar className="w-3 h-3" />
                    <span>{dateKey}</span>
                  </span>
                  <span className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
                    {items.length}法令
                  </span>
                </div>

                {items.map((item) => {
                  const isOpen = Boolean(expandedLaws[item.law_path]);
                  return (
                    <div
                      key={item.law_path}
                      className="rounded-md border overflow-hidden"
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <button
                        type="button"
                        onClick={() =>
                          setExpandedLaws((prev) => ({
                            ...prev,
                            [item.law_path]: !prev[item.law_path],
                          }))
                        }
                        className="w-full text-left p-2 flex items-start gap-1.5 cursor-pointer"
                      >
                        {isOpen ? (
                          <ChevronDown
                            className="w-3.5 h-3.5 mt-0.5 shrink-0"
                            style={{ color: 'var(--text-muted)' }}
                          />
                        ) : (
                          <ChevronRight
                            className="w-3.5 h-3.5 mt-0.5 shrink-0"
                            style={{ color: 'var(--text-muted)' }}
                          />
                        )}
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center justify-between gap-1">
                            <span
                              className="text-xs font-semibold truncate"
                              style={{ color: 'var(--text-primary)' }}
                            >
                              {item.law_title}
                            </span>
                            <span
                              className="font-mono-ide text-[10px] px-1.5 py-0.2 rounded shrink-0"
                              style={{
                                backgroundColor: 'var(--accent-mishiko-bg)',
                                color: 'var(--accent-mishiko)',
                              }}
                            >
                              {item.changed_files.length}条
                            </span>
                          </div>
                          {item.amending_law && (
                            <div
                              className="text-[10px] mt-0.5 truncate"
                              style={{ color: 'var(--text-secondary)' }}
                            >
                              改正: {item.amending_law}
                            </div>
                          )}
                          {item.date_note && (
                            <div
                              className="inline-flex items-center gap-1 mt-1 px-1.5 py-0.5 rounded text-[10px]"
                              style={{
                                backgroundColor: 'var(--bg-hover)',
                                color: 'var(--text-muted)',
                              }}
                            >
                              <Sparkles className="w-2.5 h-2.5" />
                              <span className="truncate">{item.date_note}</span>
                            </div>
                          )}
                        </div>
                      </button>

                      {isOpen && (
                        <div
                          className="border-t px-1.5 py-1 space-y-0.5"
                          style={{ borderColor: 'var(--border-subtle)' }}
                        >
                          {item.changed_files.map((cf) => (
                            <button
                              key={cf.file}
                              type="button"
                              onClick={() =>
                                onOpenArticle({
                                  lawPath: item.law_path,
                                  lawTitle: item.law_title,
                                  file: cf.file,
                                  articleNum: cf.article_num,
                                  caption: cf.caption || null,
                                  hasMishiko: true,
                                  mode: 'mishiko',
                                })
                              }
                              className="w-full text-left px-2 py-1 rounded flex items-center justify-between gap-2 text-xs transition-colors cursor-pointer hover:bg-purple-500/10"
                            >
                              <div className="min-w-0 flex items-center gap-1.5">
                                <span
                                  className="font-mono-ide text-[10px] font-bold w-3.5 text-center shrink-0"
                                  style={{ color: statusColor(cf.status) }}
                                >
                                  {cf.status.slice(0, 1).toUpperCase()}
                                </span>
                                <span
                                  className="font-medium shrink-0"
                                  style={{ color: 'var(--text-primary)' }}
                                >
                                  {formatArticleLabel(cf.article_num, cf.file)}
                                </span>
                                {cf.caption && (
                                  <span
                                    className="text-[11px] truncate"
                                    style={{ color: 'var(--text-muted)' }}
                                  >
                                    {cf.caption}
                                  </span>
                                )}
                              </div>
                              <span
                                className="font-mono-ide text-[10px] shrink-0"
                                style={{ color: 'var(--accent-mishiko)' }}
                              >
                                Diff →
                              </span>
                            </button>
                          ))}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            ))
          )}
        </div>
      )}
    </div>
  );
}
