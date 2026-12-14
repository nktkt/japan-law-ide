import { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  BarChart3,
  Calendar,
  ExternalLink,
  GitBranch,
  History,
  Landmark,
  Loader2,
  Network,
  RefreshCw,
  Scale,
  Sparkles,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  AnalyticsOverviewResponse,
  MonthlyMishikoMetric,
  NavLocation,
  RankedArticleMetric,
  RankedLawMetric,
  YearlyCaseCount,
} from '../../types/api';
import { formatArticleLabel, formatNumber } from '../../utils/format';

interface AnalyticsViewProps {
  onOpenArticle: (loc: NavLocation, openToSide?: boolean) => void;
  onOpenLawByPath: (lawPath: string, lawTitle: string) => void;
  onOpenMishikoCalendarMonth: (ym: string) => void;
  onReturnToEditor: () => void;
}

function niceMax(value: number): number {
  if (value <= 0) return 10;
  const exp = Math.pow(10, Math.floor(Math.log10(value)));
  const norm = value / exp;
  if (norm <= 1.2) return Math.ceil(value / (exp * 0.2)) * (exp * 0.2);
  if (norm <= 2) return 2 * exp;
  if (norm <= 5) return 5 * exp;
  return 10 * exp;
}

function CasesByYearChart({ data }: { data: YearlyCaseCount[] }) {
  const [hovered, setHovered] = useState<YearlyCaseCount | null>(null);

  const sorted = useMemo(
    () => [...data].filter((d) => d.year >= 1945 && d.year <= 2035).sort((a, b) => a.year - b.year),
    [data]
  );

  const maxVal = useMemo(
    () => niceMax(Math.max(1, ...sorted.map((d) => d.total))),
    [sorted]
  );

  const width = 620;
  const height = 210;
  const pad = { top: 14, right: 12, bottom: 26, left: 44 };
  const plotW = width - pad.left - pad.right;
  const plotH = height - pad.top - pad.bottom;

  if (sorted.length === 0) {
    return (
      <div className="h-[210px] flex items-center justify-center text-xs" style={{ color: 'var(--text-muted)' }}>
        判例の年別データがありません
      </div>
    );
  }

  const minYear = sorted[0].year;
  const maxYear = sorted[sorted.length - 1].year;
  const span = Math.max(1, maxYear - minYear + 1);
  const slotW = plotW / span;
  const barW = Math.max(2, slotW - (span > 45 ? 1.2 : 2.5));

  const ticks = [0, 0.25, 0.5, 0.75, 1];
  const decadeLabels: number[] = [];
  const startDecade = Math.ceil(minYear / 10) * 10;
  for (let y = startDecade; y <= maxYear; y += 10) {
    decadeLabels.push(y);
  }

  return (
    <div className="space-y-2">
      {/* Legend + Dynamic Hover Readout */}
      <div className="flex items-center justify-between gap-2 flex-wrap min-h-[22px] text-[11px]">
        <div className="flex items-center gap-3">
          <span className="inline-flex items-center gap-1.5" style={{ color: 'var(--text-secondary)' }}>
            <span
              className="w-2.5 h-2.5 rounded-xs inline-block"
              style={{ backgroundColor: 'var(--accent-case)' }}
            />
            <span>最高裁</span>
          </span>
          <span className="inline-flex items-center gap-1.5" style={{ color: 'var(--text-secondary)' }}>
            <span
              className="w-2.5 h-2.5 rounded-xs inline-block"
              style={{ backgroundColor: 'var(--accent-ref)' }}
            />
            <span>高裁・地裁等</span>
          </span>
        </div>

        <div className="font-mono-ide text-[11px]" style={{ color: 'var(--text-primary)' }}>
          {hovered ? (
            <span
              className="px-2 py-0.5 rounded border inline-flex items-center gap-2"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-default)',
              }}
            >
              <strong>{hovered.year}年</strong>
              <span>計 {formatNumber(hovered.total)}件</span>
              <span style={{ color: 'var(--accent-case)' }}>
                最高裁 {formatNumber(hovered.supreme)}
              </span>
              <span style={{ color: 'var(--accent-ref)' }}>
                その他 {formatNumber(Math.max(0, hovered.total - hovered.supreme))}
              </span>
            </span>
          ) : (
            <span style={{ color: 'var(--text-muted)' }}>
              {minYear}年〜{maxYear}年 · バーにカーソルを合わせて詳細を表示
            </span>
          )}
        </div>
      </div>

      {/* Responsive SVG */}
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="w-full h-auto block select-none"
        role="img"
        aria-label="判例件数の年別推移グラフ"
      >
        {/* Y-axis Gridlines */}
        {ticks.map((ratio) => {
          const val = Math.round(maxVal * ratio);
          const y = pad.top + plotH * (1 - ratio);
          return (
            <g key={ratio}>
              <line
                x1={pad.left}
                x2={width - pad.right}
                y1={y}
                y2={y}
                stroke="var(--border-subtle)"
                strokeDasharray={ratio === 0 ? undefined : '2 3'}
                strokeWidth={1}
              />
              <text
                x={pad.left - 6}
                y={y + 3.5}
                textAnchor="end"
                fontSize={9.5}
                fill="var(--text-muted)"
                className="font-mono-ide"
              >
                {val >= 1000 ? `${(val / 1000).toFixed(val % 1000 === 0 ? 0 : 1)}k` : val}
              </text>
            </g>
          );
        })}

        {/* Stacked Bars */}
        {sorted.map((d) => {
          const x = pad.left + (d.year - minYear) * slotW + (slotW - barW) / 2;
          const totalH = (d.total / maxVal) * plotH;
          const supremeH = (Math.min(d.supreme, d.total) / maxVal) * plotH;
          const otherH = Math.max(0, totalH - supremeH);
          const yOther = pad.top + plotH - totalH;
          const ySupreme = pad.top + plotH - supremeH;
          const isHov = hovered?.year === d.year;

          return (
            <g
              key={d.year}
              onMouseEnter={() => setHovered(d)}
              onMouseLeave={() => setHovered(null)}
              className="cursor-pointer"
            >
              {/* Hover highlight column */}
              {isHov && (
                <rect
                  x={pad.left + (d.year - minYear) * slotW}
                  y={pad.top}
                  width={slotW}
                  height={plotH}
                  fill="var(--bg-hover)"
                  opacity={0.7}
                />
              )}
              {otherH > 0 && (
                <rect
                  x={x}
                  y={yOther}
                  width={barW}
                  height={otherH}
                  rx={1}
                  fill="var(--accent-ref)"
                  opacity={hovered && !isHov ? 0.55 : 0.9}
                />
              )}
              {supremeH > 0 && (
                <rect
                  x={x}
                  y={ySupreme}
                  width={barW}
                  height={supremeH}
                  rx={1}
                  fill="var(--accent-case)"
                  opacity={hovered && !isHov ? 0.55 : 0.95}
                />
              )}
              {/* Invisible full-height hover target */}
              <rect
                x={pad.left + (d.year - minYear) * slotW}
                y={pad.top}
                width={slotW}
                height={plotH}
                fill="transparent"
              />
            </g>
          );
        })}

        {/* X-axis Decade Labels */}
        {decadeLabels.map((y) => {
          const x = pad.left + (y - minYear) * slotW + slotW / 2;
          return (
            <text
              key={y}
              x={x}
              y={height - 7}
              textAnchor="middle"
              fontSize={9.5}
              fill="var(--text-muted)"
              className="font-mono-ide"
            >
              {y}
            </text>
          );
        })}
      </svg>
    </div>
  );
}

function MishikoByMonthChart({
  data,
  onSelectMonth,
}: {
  data: MonthlyMishikoMetric[];
  onSelectMonth: (ym: string) => void;
}) {
  const [hovered, setHovered] = useState<MonthlyMishikoMetric | null>(null);

  const items = useMemo(() => [...data].slice(0, 18), [data]);
  const maxLaws = useMemo(
    () => niceMax(Math.max(1, ...items.map((d) => d.law_count))),
    [items]
  );

  const width = 520;
  const height = 210;
  const pad = { top: 18, right: 12, bottom: 32, left: 38 };
  const plotW = width - pad.left - pad.right;
  const plotH = height - pad.top - pad.bottom;

  if (items.length === 0) {
    return (
      <div className="h-[210px] flex items-center justify-center text-xs" style={{ color: 'var(--text-muted)' }}>
        月別の施行予定データがありません
      </div>
    );
  }

  const slotW = plotW / items.length;
  const barW = Math.max(8, Math.min(26, slotW * 0.65));
  const ticks = [0, 0.5, 1];

  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-2 flex-wrap min-h-[22px] text-[11px]">
        <span className="inline-flex items-center gap-1.5" style={{ color: 'var(--accent-mishiko)' }}>
          <Calendar className="w-3.5 h-3.5" />
          <span>施行予定法令数（クリックでカレンダーへ）</span>
        </span>

        <div className="font-mono-ide text-[11px]">
          {hovered ? (
            <span
              className="px-2 py-0.5 rounded border inline-flex items-center gap-2"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--accent-mishiko-border)',
                color: 'var(--accent-mishiko)',
              }}
            >
              <strong>
                {hovered.year}年{hovered.month}月
              </strong>
              <span>{formatNumber(hovered.law_count)}法令</span>
              <span style={{ color: 'var(--text-secondary)' }}>
                ({formatNumber(hovered.article_count)}条)
              </span>
            </span>
          ) : (
            <span style={{ color: 'var(--text-muted)' }}>
              全 {data.length} ヶ月分を集計
            </span>
          )}
        </div>
      </div>

      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="w-full h-auto block select-none"
        role="img"
        aria-label="施行予定月別タイムライングラフ"
      >
        {ticks.map((ratio) => {
          const val = Math.round(maxLaws * ratio);
          const y = pad.top + plotH * (1 - ratio);
          return (
            <g key={ratio}>
              <line
                x1={pad.left}
                x2={width - pad.right}
                y1={y}
                y2={y}
                stroke="var(--border-subtle)"
                strokeDasharray={ratio === 0 ? undefined : '2 3'}
                strokeWidth={1}
              />
              <text
                x={pad.left - 6}
                y={y + 3.5}
                textAnchor="end"
                fontSize={9.5}
                fill="var(--text-muted)"
                className="font-mono-ide"
              >
                {val}
              </text>
            </g>
          );
        })}

        {items.map((m, idx) => {
          const cx = pad.left + idx * slotW + slotW / 2;
          const x = cx - barW / 2;
          const h = Math.max(2, (m.law_count / maxLaws) * plotH);
          const y = pad.top + plotH - h;
          const isHov = hovered?.ym === m.ym;
          const showLabel = items.length <= 12 || idx % 2 === 0 || isHov;

          return (
            <g
              key={m.ym}
              onMouseEnter={() => setHovered(m)}
              onMouseLeave={() => setHovered(null)}
              onClick={() => onSelectMonth(m.ym)}
              className="cursor-pointer"
            >
              <rect
                x={x}
                y={y}
                width={barW}
                height={h}
                rx={2.5}
                fill="var(--accent-mishiko)"
                opacity={hovered && !isHov ? 0.45 : isHov ? 1 : 0.85}
              />
              {(isHov || m.law_count >= maxLaws * 0.4) && (
                <text
                  x={cx}
                  y={Math.max(11, y - 4)}
                  textAnchor="middle"
                  fontSize={9}
                  fontWeight={600}
                  fill="var(--accent-mishiko)"
                  className="font-mono-ide"
                >
                  {m.law_count}
                </text>
              )}
              {showLabel && (
                <text
                  x={cx}
                  y={height - 10}
                  textAnchor="middle"
                  fontSize={8.5}
                  fill={isHov ? 'var(--text-primary)' : 'var(--text-muted)'}
                  className="font-mono-ide"
                >
                  {`${String(m.year).slice(-2)}/${String(m.month).padStart(2, '0')}`}
                </text>
              )}
              <rect
                x={pad.left + idx * slotW}
                y={pad.top}
                width={slotW}
                height={plotH + 20}
                fill="transparent"
              />
            </g>
          );
        })}
      </svg>
    </div>
  );
}

export function AnalyticsView({
  onOpenArticle,
  onOpenLawByPath,
  onOpenMishikoCalendarMonth,
  onReturnToEditor,
}: AnalyticsViewProps) {
  const [data, setData] = useState<AnalyticsOverviewResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [refreshNonce, setRefreshNonce] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    api
      .getAnalyticsOverview(controller.signal)
      .then((res) => setData(res))
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err instanceof Error ? err.message : '分析データの取得に失敗しました');
        }
      })
      .finally(() => setLoading(false));
    return () => controller.abort();
  }, [refreshNonce]);

  const topCitedArticles = useMemo(() => data?.top_cited_articles.slice(0, 15) ?? [], [data]);
  const topCrossrefLaws = useMemo(() => data?.top_crossref_laws.slice(0, 15) ?? [], [data]);
  const topAmendedLaws = useMemo(() => data?.top_amended_laws.slice(0, 15) ?? [], [data]);

  const maxCitedArt = Math.max(1, ...topCitedArticles.map((x) => x.count));
  const maxCrossrefLaw = Math.max(1, ...topCrossrefLaws.map((x) => x.count));
  const maxAmendedLaw = Math.max(1, ...topAmendedLaws.map((x) => x.count));

  const renderArticleRankRow = (item: RankedArticleMetric, idx: number) => {
    const pct = Math.max(4, Math.round((item.count / maxCitedArt) * 100));
    return (
      <button
        key={`${item.law_path}::${item.file}`}
        type="button"
        onClick={() =>
          onOpenArticle({
            kind: 'article',
            lawPath: item.law_path,
            lawTitle: item.law_title,
            file: item.file,
            articleNum: item.article_num,
            caption: item.caption,
            mode: 'code',
          })
        }
        className="w-full text-left px-2.5 py-1.5 rounded-md hover:bg-white/5 transition-colors cursor-pointer group space-y-1"
      >
        <div className="flex items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-2 min-w-0">
            <span
              className="font-mono-ide text-[10px] w-4 text-right shrink-0"
              style={{ color: idx < 3 ? 'var(--accent-case)' : 'var(--text-muted)' }}
            >
              {idx + 1}
            </span>
            <span
              className="font-semibold truncate group-hover:underline"
              style={{ color: 'var(--text-primary)' }}
            >
              {item.law_title} {formatArticleLabel(item.article_num, item.file)}
            </span>
            {item.caption && (
              <span
                className="text-[10.5px] truncate hidden sm:inline"
                style={{ color: 'var(--text-muted)' }}
              >
                {item.caption}
              </span>
            )}
          </div>
          <span
            className="font-mono-ide text-[11px] font-semibold shrink-0"
            style={{ color: 'var(--accent-case)' }}
          >
            {formatNumber(item.count)}件
          </span>
        </div>
        <div
          className="h-1.5 rounded-full overflow-hidden ml-6"
          style={{ backgroundColor: 'var(--bg-hover)' }}
        >
          <div
            className="h-full rounded-full transition-all"
            style={{ width: `${pct}%`, backgroundColor: 'var(--accent-case)' }}
          />
        </div>
      </button>
    );
  };

  const renderLawRankRow = (
    item: RankedLawMetric,
    idx: number,
    maxCount: number,
    accentColor: string,
    unit: string
  ) => {
    const pct = Math.max(4, Math.round((item.count / maxCount) * 100));
    return (
      <button
        key={item.law_path}
        type="button"
        onClick={() => onOpenLawByPath(item.law_path, item.law_title)}
        className="w-full text-left px-2.5 py-1.5 rounded-md hover:bg-white/5 transition-colors cursor-pointer group space-y-1"
      >
        <div className="flex items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-2 min-w-0">
            <span
              className="font-mono-ide text-[10px] w-4 text-right shrink-0"
              style={{ color: idx < 3 ? accentColor : 'var(--text-muted)' }}
            >
              {idx + 1}
            </span>
            <span
              className="font-semibold truncate group-hover:underline"
              style={{ color: 'var(--text-primary)' }}
            >
              {item.law_title}
            </span>
            {item.extra && (
              <span
                className="font-mono-ide text-[10px] shrink-0 hidden sm:inline"
                style={{ color: 'var(--text-muted)' }}
              >
                {item.extra}
              </span>
            )}
          </div>
          <span
            className="font-mono-ide text-[11px] font-semibold shrink-0"
            style={{ color: accentColor }}
          >
            {formatNumber(item.count)}
            {unit}
          </span>
        </div>
        <div
          className="h-1.5 rounded-full overflow-hidden ml-6"
          style={{ backgroundColor: 'var(--bg-hover)' }}
        >
          <div
            className="h-full rounded-full transition-all"
            style={{ width: `${pct}%`, backgroundColor: accentColor }}
          />
        </div>
      </button>
    );
  };

  return (
    <div
      className="flex-1 flex flex-col min-w-0 min-h-0 h-full overflow-hidden"
      style={{ backgroundColor: 'var(--bg-canvas)' }}
    >
      {/* Header */}
      <div
        className="px-4 py-2.5 border-b flex items-center justify-between gap-3 shrink-0"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderColor: 'var(--border-default)',
        }}
      >
        <div className="flex items-center gap-2.5 min-w-0">
          <div
            className="w-7 h-7 rounded-lg border flex items-center justify-center shrink-0"
            style={{
              backgroundColor: 'var(--accent-ref-bg)',
              borderColor: 'color-mix(in srgb, var(--accent-ref) 40%, transparent)',
              color: 'var(--accent-ref)',
            }}
          >
            <BarChart3 className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <h1
              className="text-sm font-bold tracking-tight truncate"
              style={{ color: 'var(--text-primary)' }}
            >
              条文 × 判例トレンド分析ダッシュボード
            </h1>
            <p className="text-[11px] truncate" style={{ color: 'var(--text-muted)' }}>
              全現行法令・裁判例・他法令参照・未施行改正・脆弱性フラグの横断インテリジェンス（各項目のクリックで直接条文へジャンプ）
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={() => setRefreshNonce((n) => n + 1)}
            disabled={loading}
            title="集計を再読み込み"
            className="h-7 px-2 rounded-md border text-xs inline-flex items-center gap-1 cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
            <span className="hidden sm:inline">更新</span>
          </button>

          <button
            type="button"
            onClick={onReturnToEditor}
            className="h-7 px-2.5 rounded-md border text-xs inline-flex items-center gap-1.5 cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
          >
            <ArrowLeft className="w-3.5 h-3.5" />
            <span>エディタに戻る</span>
          </button>
        </div>
      </div>

      {/* Scrollable Dashboard Content */}
      <div className="flex-1 overflow-y-auto p-4 space-y-4">
        {loading && !data ? (
          <div
            className="py-20 flex items-center justify-center gap-2 text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            <Loader2 className="w-5 h-5 animate-spin" />
            <span>法令・判例・参照グラフを集計中…</span>
          </div>
        ) : error ? (
          <div className="py-16 text-center space-y-2">
            <div className="text-sm font-semibold" style={{ color: 'var(--diff-del-text)' }}>
              分析データを読み込めませんでした
            </div>
            <p className="text-xs" style={{ color: 'var(--text-muted)' }}>
              {error}
            </p>
          </div>
        ) : data ? (
          <>
            {/* 1. Top KPI Grid */}
            <div className="grid grid-cols-2 md:grid-cols-3 xl:grid-cols-5 gap-3">
              {[
                {
                  label: '現行法令',
                  value: formatNumber(data.total_laws),
                  sub: `${formatNumber(data.total_articles)} 条収録`,
                  icon: Scale,
                  color: 'var(--accent-primary)',
                  bg: 'var(--accent-ref-bg)',
                },
                {
                  label: '収録判例',
                  value: formatNumber(data.total_cases),
                  sub: '最高裁・高裁・地裁等',
                  icon: Landmark,
                  color: 'var(--accent-case)',
                  bg: 'var(--accent-case-bg)',
                },
                {
                  label: '他法令参照',
                  value: formatNumber(data.total_cross_refs),
                  sub: '双方向クロスリファレンス',
                  icon: Network,
                  color: 'var(--accent-junyo)',
                  bg: 'var(--accent-junyo-bg)',
                },
                {
                  label: '施行予定 (mishiko)',
                  value: `${formatNumber(data.mishiko_laws_count)}法令`,
                  sub: `${formatNumber(data.mishiko_articles_count)} 条が改正予定`,
                  icon: Sparkles,
                  color: 'var(--accent-mishiko)',
                  bg: 'var(--accent-mishiko-bg)',
                },
                {
                  label: 'Linter フラグ',
                  value: formatNumber(data.total_diagnostics),
                  sub: '静的脆弱性・表記診断',
                  icon: AlertTriangle,
                  color: 'var(--note-rose)',
                  bg: 'var(--note-rose-bg)',
                },
              ].map((kpi) => {
                const Icon = kpi.icon;
                return (
                  <div
                    key={kpi.label}
                    className="p-3.5 rounded-lg border flex items-start justify-between gap-2"
                    style={{
                      backgroundColor: 'var(--bg-surface)',
                      borderColor: 'var(--border-default)',
                    }}
                  >
                    <div className="min-w-0">
                      <div
                        className="text-[11px] font-medium truncate"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {kpi.label}
                      </div>
                      <div
                        className="text-xl font-bold font-mono-ide mt-1 leading-tight truncate"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {kpi.value}
                      </div>
                      <div
                        className="text-[10px] mt-1 truncate"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {kpi.sub}
                      </div>
                    </div>
                    <div
                      className="w-8 h-8 rounded-md flex items-center justify-center shrink-0"
                      style={{ backgroundColor: kpi.bg, color: kpi.color }}
                    >
                      <Icon className="w-4 h-4" />
                    </div>
                  </div>
                );
              })}
            </div>

            {/* 2. Two Interactive SVG Charts */}
            <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
              <section
                className="xl:col-span-7 p-4 rounded-lg border space-y-2"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <div className="flex items-center justify-between gap-2">
                  <h2
                    className="text-xs font-bold flex items-center gap-1.5"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    <Landmark className="w-4 h-4" style={{ color: 'var(--accent-case)' }} />
                    <span>判例件数の年別推移（1947–2026）</span>
                  </h2>
                </div>
                <CasesByYearChart data={data.cases_by_year} />
              </section>

              <section
                className="xl:col-span-5 p-4 rounded-lg border space-y-2"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <div className="flex items-center justify-between gap-2">
                  <h2
                    className="text-xs font-bold flex items-center gap-1.5"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    <GitBranch className="w-4 h-4" style={{ color: 'var(--accent-mishiko)' }} />
                    <span>施行予定（mishiko）月別タイムライン</span>
                  </h2>
                </div>
                <MishikoByMonthChart
                  data={data.mishiko_by_month}
                  onSelectMonth={onOpenMishikoCalendarMonth}
                />
              </section>
            </div>

            {/* 3. Three Clickable Ranking Panels */}
            <div className="grid grid-cols-1 lg:grid-cols-3 gap-4 pb-6">
              {/* Top 15 Cited Articles in Case Law */}
              <section
                className="p-3.5 rounded-lg border flex flex-col space-y-2"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <div className="flex items-center justify-between gap-2 pb-1 border-b" style={{ borderColor: 'var(--border-subtle)' }}>
                  <h2
                    className="text-xs font-bold flex items-center gap-1.5"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    <Landmark className="w-3.5 h-3.5" style={{ color: 'var(--accent-case)' }} />
                    <span>判例で最も引用される条文 Top 15</span>
                  </h2>
                  <ExternalLink className="w-3 h-3 opacity-50" />
                </div>
                <div className="space-y-0.5">
                  {topCitedArticles.length === 0 ? (
                    <div className="py-6 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
                      データなし
                    </div>
                  ) : (
                    topCitedArticles.map(renderArticleRankRow)
                  )}
                </div>
              </section>

              {/* Top 15 Cross-Referenced Laws */}
              <section
                className="p-3.5 rounded-lg border flex flex-col space-y-2"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <div className="flex items-center justify-between gap-2 pb-1 border-b" style={{ borderColor: 'var(--border-subtle)' }}>
                  <h2
                    className="text-xs font-bold flex items-center gap-1.5"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    <Network className="w-3.5 h-3.5" style={{ color: 'var(--accent-ref)' }} />
                    <span>他法令から最も参照される法律 Top 15</span>
                  </h2>
                  <ExternalLink className="w-3 h-3 opacity-50" />
                </div>
                <div className="space-y-0.5">
                  {topCrossrefLaws.length === 0 ? (
                    <div className="py-6 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
                      データなし
                    </div>
                  ) : (
                    topCrossrefLaws.map((item, idx) =>
                      renderLawRankRow(item, idx, maxCrossrefLaw, 'var(--accent-ref)', '件')
                    )
                  )}
                </div>
              </section>

              {/* Top 15 Most Amended Laws */}
              <section
                className="p-3.5 rounded-lg border flex flex-col space-y-2"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <div className="flex items-center justify-between gap-2 pb-1 border-b" style={{ borderColor: 'var(--border-subtle)' }}>
                  <h2
                    className="text-xs font-bold flex items-center gap-1.5"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    <History className="w-3.5 h-3.5" style={{ color: 'var(--accent-mishiko)' }} />
                    <span>改正回数の多い法律 Top 15</span>
                  </h2>
                  <ExternalLink className="w-3 h-3 opacity-50" />
                </div>
                <div className="space-y-0.5">
                  {topAmendedLaws.length === 0 ? (
                    <div className="py-6 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
                      データなし
                    </div>
                  ) : (
                    topAmendedLaws.map((item, idx) =>
                      renderLawRankRow(item, idx, maxAmendedLaw, 'var(--accent-mishiko)', '回')
                    )
                  )}
                </div>
              </section>
            </div>
          </>
        ) : null}
      </div>
    </div>
  );
}
