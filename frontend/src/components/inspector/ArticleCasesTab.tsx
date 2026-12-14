import { useEffect, useState } from 'react';
import {
  ArrowRight,
  ChevronDown,
  ChevronRight,
  Columns2,
  Landmark,
  Loader2,
  Scale,
  TrendingUp,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  ArticleCasesResponse,
  ArticleTrendResponse,
  CaseSummary,
  HealthResponse,
  NavLocation,
  YearlyCaseCount,
} from '../../types/api';
import {
  caseToNavLocation,
  getCaseDisplayTitle,
  getCourtBadgeStyle,
} from '../../utils/caselaw';
import { formatNumber } from '../../utils/format';

function ArticleTrendSparkline({ trend }: { trend: ArticleTrendResponse }) {
  const [hovered, setHovered] = useState<YearlyCaseCount | null>(null);

  if (!trend || trend.by_year.length === 0) {
    return null;
  }

  const sorted = [...trend.by_year].sort((a, b) => a.year - b.year);
  const minYear = sorted[0].year;
  const maxYear = sorted[sorted.length - 1].year;
  const span = Math.max(1, maxYear - minYear + 1);
  const maxCount = Math.max(1, ...sorted.map((d) => d.total));

  const svgW = 260;
  const svgH = 48;
  const padY = 4;
  const plotH = svgH - padY * 2;
  const slotW = svgW / span;
  const barW = Math.max(2, Math.min(10, slotW - (span > 35 ? 0.6 : 1.5)));

  return (
    <div
      className="rounded-md border p-2.5 space-y-1.5"
      style={{
        backgroundColor: 'var(--bg-canvas)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex items-center justify-between gap-1 text-[10.5px]">
        <span
          className="inline-flex items-center gap-1 font-semibold"
          style={{ color: 'var(--text-secondary)' }}
        >
          <TrendingUp className="w-3 h-3" style={{ color: 'var(--accent-case)' }} />
          <span>年別判例トレンド</span>
        </span>
        {hovered ? (
          <span className="font-mono-ide text-[10px]" style={{ color: 'var(--accent-case)' }}>
            {hovered.year}年: {hovered.total}件
            {hovered.supreme > 0 ? ` (最高裁${hovered.supreme})` : ''}
          </span>
        ) : trend.peak_year ? (
          <span className="font-mono-ide text-[10px]" style={{ color: 'var(--accent-case)' }}>
            ピーク: {trend.peak_year}年 ({formatNumber(trend.peak_count)}件)
          </span>
        ) : null}
      </div>

      <svg
        viewBox={`0 0 ${svgW} ${svgH}`}
        className="w-full h-12 block select-none"
        role="img"
        aria-label="この条文の年別判例推移スパークライン"
      >
        <line
          x1={0}
          x2={svgW}
          y1={svgH - padY}
          y2={svgH - padY}
          stroke="var(--border-subtle)"
          strokeWidth={1}
        />
        {sorted.map((d) => {
          const x = (d.year - minYear) * slotW + (slotW - barW) / 2;
          const totalH = Math.max(2, (d.total / maxCount) * plotH);
          const supH = (Math.min(d.supreme, d.total) / maxCount) * plotH;
          const otherH = Math.max(0, totalH - supH);
          const isHov = hovered?.year === d.year;

          return (
            <g
              key={d.year}
              onMouseEnter={() => setHovered(d)}
              onMouseLeave={() => setHovered(null)}
              className="cursor-pointer"
            >
              {otherH > 0 && (
                <rect
                  x={x}
                  y={svgH - padY - totalH}
                  width={barW}
                  height={otherH}
                  rx={0.8}
                  fill="var(--accent-ref)"
                  opacity={hovered && !isHov ? 0.45 : 0.85}
                />
              )}
              {supH > 0 && (
                <rect
                  x={x}
                  y={svgH - padY - supH}
                  width={barW}
                  height={supH}
                  rx={0.8}
                  fill="var(--accent-case)"
                  opacity={hovered && !isHov ? 0.45 : 1}
                />
              )}
              <rect
                x={(d.year - minYear) * slotW}
                y={0}
                width={slotW}
                height={svgH}
                fill="transparent"
              />
            </g>
          );
        })}
      </svg>

      <div
        className="flex items-center justify-between font-mono-ide text-[9.5px]"
        style={{ color: 'var(--text-muted)' }}
      >
        <span>{minYear}年</span>
        <span>計 {formatNumber(trend.total_cases)}件</span>
        <span>{maxYear}年</span>
      </div>
    </div>
  );
}

interface ArticleCasesTabProps {
  lawPath: string;
  lawTitle: string;
  file: string;
  health: HealthResponse | null;
  onOpenLocation: (loc: NavLocation, openToSide?: boolean) => void;
  onOpenCaselawForLaw: (lawPath: string, lawTitle: string) => void;
}

export function ArticleCasesTab({
  lawPath,
  lawTitle,
  file,
  health,
  onOpenLocation,
  onOpenCaselawForLaw,
}: ArticleCasesTabProps) {
  const [data, setData] = useState<ArticleCasesResponse | null>(null);
  const [trend, setTrend] = useState<ArticleTrendResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [lawCasesOpen, setLawCasesOpen] = useState(true);

  const caselawIndexReady = health?.caselaw_index_ready;

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    setTrend(null);
    api
      .getArticleCases(lawPath, file, 30, controller.signal)
      .then((res) => {
        setData(res);
        setLawCasesOpen(true);
      })
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err?.message || '関連判例の取得に失敗しました');
        }
      })
      .finally(() => setLoading(false));

    api
      .getArticleTrend(lawPath, file, controller.signal)
      .then((res) => setTrend(res))
      .catch(() => setTrend(null));

    return () => controller.abort();
  }, [lawPath, file, caselawIndexReady]);

  const renderCaseCard = (c: CaseSummary) => {
    const badge = getCourtBadgeStyle(c.court_group, c.court, c.court_group_label);
    const title = getCaseDisplayTitle(c);
    const showCaseNo = Boolean(c.case_no && c.case_no.trim() !== title.trim());

    return (
      <div
        key={c.case_id}
        role="button"
        tabIndex={0}
        onClick={(e) => onOpenLocation(caseToNavLocation(c), e.metaKey || e.ctrlKey)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            onOpenLocation(caseToNavLocation(c), e.metaKey || e.ctrlKey);
          }
        }}
        className="group rounded-md border p-2 space-y-1 transition-colors cursor-pointer hover:border-amber-500/40"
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
            {c.decision_date && (
              <span
                className="font-mono-ide text-[10px] shrink-0"
                style={{ color: 'var(--text-secondary)' }}
              >
                {c.decision_date}
              </span>
            )}
            {c.case_type && (
              <span
                className="text-[9.5px] px-1 rounded shrink-0"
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
            aria-label="分割で開く"
            title="分割で開く（条文の右ペインに判例を表示）"
            className="p-1 rounded opacity-65 group-hover:opacity-100 hover:bg-white/10 shrink-0 cursor-pointer"
            style={{ color: 'var(--accent-case)' }}
          >
            <Columns2 className="w-3 h-3" />
          </button>
        </div>

        <div
          className="text-xs font-semibold leading-snug line-clamp-2"
          style={{ color: 'var(--text-primary)' }}
        >
          {title}
        </div>

        {showCaseNo && (
          <div
            className="font-mono-ide text-[10px] truncate"
            style={{ color: 'var(--text-muted)' }}
          >
            {c.case_no}
          </div>
        )}
      </div>
    );
  };

  if (loading) {
    return (
      <div
        className="py-10 flex items-center justify-center gap-2 text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>関連判例を検索中…</span>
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

  return (
    <div className="p-2.5 space-y-3.5 overflow-y-auto h-full">
      {/* Indexing notice if still building */}
      {health?.caselaw_ready === true && health?.caselaw_index_ready === false && (
        <div
          className="px-2.5 py-2 rounded-md border flex items-center gap-2 text-[11px]"
          style={{
            backgroundColor: 'var(--accent-case-bg)',
            borderColor: 'var(--accent-case-border)',
            color: 'var(--accent-case)',
          }}
        >
          <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
          <span>判例インデックスを構築中…</span>
        </div>
      )}

      {/* Summary Counts Card + View All Link */}
      <div
        className="rounded-md border p-2.5 space-y-2"
        style={{
          backgroundColor: 'var(--bg-canvas)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex items-center justify-between gap-2 text-[11px]">
          <div className="flex items-center gap-2 flex-wrap">
            <span
              className="px-1.5 py-0.5 rounded font-mono-ide text-[10.5px] font-semibold"
              style={{
                backgroundColor: 'var(--accent-case-bg)',
                color: 'var(--accent-case)',
              }}
            >
              条文直接参照: {formatNumber(data.total_exact)}件
            </span>
            <span
              className="font-mono-ide text-[10.5px]"
              style={{ color: 'var(--text-muted)' }}
            >
              法令全体: {formatNumber(data.total_law)}件
            </span>
          </div>
        </div>

        <button
          type="button"
          onClick={() => onOpenCaselawForLaw(lawPath, lawTitle)}
          className="w-full py-1 px-2 rounded border flex items-center justify-between text-[11px] font-medium transition-colors cursor-pointer"
          style={{
            backgroundColor: 'var(--bg-surface)',
            borderColor: 'var(--border-default)',
            color: 'var(--accent-ref)',
          }}
        >
          <span className="truncate">判例一覧で全て見る</span>
          <ArrowRight className="w-3 h-3 shrink-0" />
        </button>
      </div>

      {/* Yearly Case-Law Trend Sparkline */}
      {trend && trend.by_year.length > 0 && <ArticleTrendSparkline trend={trend} />}

      {/* Section 1: Exact Article Cases */}
      <section className="space-y-1.5">
        <div
          className="flex items-center justify-between text-[11px] font-semibold"
          style={{ color: 'var(--accent-case)' }}
        >
          <span className="flex items-center gap-1.5">
            <Landmark className="w-3.5 h-3.5" />
            <span>この条文を参照する判例</span>
          </span>
          <span className="font-mono-ide text-[10px]">
            {formatNumber(data.total_exact)}件
          </span>
        </div>

        {data.exact_article_cases.length === 0 ? (
          <div
            className="text-[11px] px-2 py-2.5 rounded-md border text-center"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            この条文を直接引用する判例は見つかりませんでした
          </div>
        ) : (
          <div className="space-y-1.5">
            {data.exact_article_cases.map(renderCaseCard)}
          </div>
        )}
      </section>

      {/* Section 2: Law-Level Cases (collapsible) */}
      <section className="space-y-1.5">
        <button
          type="button"
          onClick={() => setLawCasesOpen((v) => !v)}
          className="w-full flex items-center justify-between text-[11px] font-semibold cursor-pointer py-0.5"
          style={{ color: 'var(--text-secondary)' }}
        >
          <span className="flex items-center gap-1">
            {lawCasesOpen ? (
              <ChevronDown className="w-3.5 h-3.5" />
            ) : (
              <ChevronRight className="w-3.5 h-3.5" />
            )}
            <Scale className="w-3 h-3" style={{ color: 'var(--accent-ref)' }} />
            <span>この法令を参照する主要判例</span>
          </span>
          <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
            {formatNumber(data.total_law)}件
          </span>
        </button>

        {lawCasesOpen && (
          data.law_level_cases.length === 0 ? (
            <div
              className="text-[11px] px-1"
              style={{ color: 'var(--text-muted)' }}
            >
              この法令を参照する判例は見つかりませんでした
            </div>
          ) : (
            <div className="space-y-1.5">
              {data.law_level_cases.map(renderCaseCard)}
            </div>
          )
        )}
      </section>
    </div>
  );
}
