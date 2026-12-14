import { useEffect, useState } from 'react';
import {
  Columns2,
  Landmark,
  Link2,
  List,
  Loader2,
  LocateFixed,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  CaseDetailResponse,
  CaseInspectorTab,
  NavLocation,
} from '../../types/api';
import {
  caseToNavLocation,
  getCaseDisplayTitle,
  getCourtBadgeStyle,
} from '../../utils/caselaw';
import { formatArticleLabel } from '../../utils/format';

interface CaseInspectorTabsProps {
  caseId: string;
  casePath?: string;
  activeTab: CaseInspectorTab;
  cachedDetail?: CaseDetailResponse | null;
  onOpenLocation: (loc: NavLocation, openToSide?: boolean) => void;
  onJumpToLine: (lineNo: number) => void;
}

export function CaseInspectorTabs({
  caseId,
  casePath,
  activeTab,
  cachedDetail,
  onOpenLocation,
  onJumpToLine,
}: CaseInspectorTabsProps) {
  const matchesCached = cachedDetail && cachedDetail.case.case_id === caseId;
  const [detail, setDetail] = useState<CaseDetailResponse | null>(
    matchesCached ? cachedDetail : null
  );
  const [loading, setLoading] = useState(!matchesCached);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (cachedDetail && cachedDetail.case.case_id === caseId) {
      setDetail(cachedDetail);
      setLoading(false);
      setError(null);
      return;
    }

    const controller = new AbortController();
    setLoading(true);
    setError(null);
    api
      .getCase({ id: caseId, path: casePath }, controller.signal)
      .then((res) => setDetail(res))
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err?.message || '判例メタ情報の取得に失敗しました');
        }
      })
      .finally(() => setLoading(false));

    return () => controller.abort();
  }, [caseId, casePath, cachedDetail]);

  if (loading) {
    return (
      <div
        className="py-10 flex items-center justify-center gap-2 text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>判例構造を読み込み中…</span>
      </div>
    );
  }

  if (error || !detail) {
    return (
      <div className="p-3 text-xs" style={{ color: 'var(--diff-del-text)' }}>
        {error || '判例情報を読み込めませんでした'}
      </div>
    );
  }

  // Tab 1: 参照条文
  if (activeTab === 'statutes') {
    const sorted = [...detail.cited_statutes].sort((a, b) => {
      if (a.resolved !== b.resolved) return a.resolved ? -1 : 1;
      return b.occurrences - a.occurrences;
    });

    return (
      <div className="p-2.5 space-y-2 overflow-y-auto h-full">
        <div
          className="flex items-center justify-between text-[11px] font-semibold px-0.5"
          style={{ color: 'var(--accent-ref)' }}
        >
          <span className="flex items-center gap-1.5">
            <Link2 className="w-3.5 h-3.5" />
            <span>この判例が参照する条文</span>
          </span>
          <span className="font-mono-ide text-[10px]">{sorted.length}件</span>
        </div>

        {sorted.length === 0 ? (
          <div className="py-6 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
            検出された参照条文はありません
          </div>
        ) : (
          <div className="space-y-1.5">
            {sorted.map((st, idx) => {
              const title =
                st.resolved && st.target_law_title
                  ? `${st.target_law_title} ${
                      st.target_article_num ||
                      (st.target_file ? formatArticleLabel(null, st.target_file) : '')
                    }${st.target_para ? ` 第${st.target_para}項` : ''}`.trim()
                  : st.text;

              return (
                <div
                  key={`${st.text}-${st.target_law || ''}-${st.target_file || ''}-${idx}`}
                  className="rounded-md border px-2 py-1.5 flex items-center justify-between gap-1.5"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <button
                    type="button"
                    onClick={(e) => {
                      if (st.resolved && st.target_law && st.target_file) {
                        onOpenLocation(
                          {
                            kind: 'article',
                            lawPath: st.target_law,
                            lawTitle: st.target_law_title || undefined,
                            file: st.target_file,
                            articleNum: st.target_article_num || undefined,
                            highlightPara: st.target_para ?? null,
                            asOfDate: detail.case.decision_date || null,
                          },
                          e.metaKey || e.ctrlKey
                        );
                      } else {
                        onJumpToLine(st.first_line_no);
                      }
                    }}
                    className="flex-1 min-w-0 text-left cursor-pointer"
                  >
                    <div className="flex items-center gap-1.5 flex-wrap">
                      <span
                        className="text-xs font-semibold truncate"
                        style={{
                          color: st.resolved ? 'var(--accent-ref)' : 'var(--text-muted)',
                        }}
                      >
                        {title}
                      </span>
                      {st.amended_since && (
                        <span
                          className="inline-flex items-center gap-0.5 px-1 py-0 rounded text-[9.5px] font-semibold shrink-0"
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
                      <span
                        className="font-mono-ide text-[9.5px] px-1 rounded shrink-0"
                        style={{
                          backgroundColor: 'var(--bg-hover)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        ×{st.occurrences}
                      </span>
                    </div>
                    {st.text !== title && (
                      <div
                        className="text-[10.5px] truncate mt-0.5"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        表記: {st.text}
                      </div>
                    )}
                  </button>

                  <div className="flex items-center gap-0.5 shrink-0">
                    <button
                      type="button"
                      onClick={() => onJumpToLine(st.first_line_no)}
                      title={`判例本文の初出箇所 (L${st.first_line_no}) へスクロール`}
                      className="px-1.5 py-0.5 rounded font-mono-ide text-[10px] inline-flex items-center gap-0.5 hover:bg-white/10 cursor-pointer"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <LocateFixed className="w-2.5 h-2.5" />
                      <span>L{st.first_line_no}</span>
                    </button>

                    {st.resolved && st.target_law && st.target_file && (
                      <button
                        type="button"
                        onClick={() =>
                          onOpenLocation(
                            {
                              kind: 'article',
                              lawPath: st.target_law!,
                              lawTitle: st.target_law_title || undefined,
                              file: st.target_file!,
                              articleNum: st.target_article_num || undefined,
                              highlightPara: st.target_para ?? null,
                              asOfDate: detail.case.decision_date || null,
                            },
                            true
                          )
                        }
                        title="右ペイン（分割表示）で条文を開く"
                        className="p-1 rounded hover:bg-white/10 cursor-pointer"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        <Columns2 className="w-3 h-3" />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    );
  }

  // Tab 2: 構成 (目次)
  if (activeTab === 'outline') {
    return (
      <div className="p-2.5 space-y-2 overflow-y-auto h-full">
        <div
          className="flex items-center justify-between text-[11px] font-semibold px-0.5"
          style={{ color: 'var(--accent-case)' }}
        >
          <span className="flex items-center gap-1.5">
            <List className="w-3.5 h-3.5" />
            <span>判決構成（目次）</span>
          </span>
          <span className="font-mono-ide text-[10px]">{detail.sections.length}</span>
        </div>

        {detail.sections.length === 0 ? (
          <div className="py-6 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
            見出しセクションが検出されませんでした
          </div>
        ) : (
          <div className="space-y-0.5">
            {detail.sections.map((sec, idx) => (
              <button
                key={`${sec.line_no}-${sec.title}-${idx}`}
                type="button"
                onClick={() => onJumpToLine(sec.line_no)}
                className="w-full text-left py-1.5 pr-2 rounded-md flex items-center justify-between gap-2 transition-colors cursor-pointer hover:bg-white/5"
                style={{
                  paddingLeft: `${0.5 + Math.max(0, Math.min(sec.level - 1, 3)) * 0.75}rem`,
                  color: sec.level <= 1 ? 'var(--text-primary)' : 'var(--text-secondary)',
                }}
              >
                <span
                  className={`truncate ${
                    sec.level <= 1 ? 'text-xs font-semibold' : 'text-[11.5px]'
                  }`}
                >
                  {sec.title}
                </span>
                <span
                  className="font-mono-ide text-[10px] shrink-0"
                  style={{ color: 'var(--text-muted)' }}
                >
                  L{sec.line_no}
                </span>
              </button>
            ))}
          </div>
        )}
      </div>
    );
  }

  // Tab 3: 関連判例
  return (
    <div className="p-2.5 space-y-2 overflow-y-auto h-full">
      <div
        className="flex items-center justify-between text-[11px] font-semibold px-0.5"
        style={{ color: 'var(--accent-case)' }}
      >
        <span className="flex items-center gap-1.5">
          <Landmark className="w-3.5 h-3.5" />
          <span>関連判例（共通参照条文）</span>
        </span>
        <span className="font-mono-ide text-[10px]">{detail.related_cases.length}件</span>
      </div>

      {detail.related_cases.length === 0 ? (
        <div className="py-6 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
          関連する判例が見つかりませんでした
        </div>
      ) : (
        <div className="space-y-1.5">
          {detail.related_cases.map((rc) => {
            const badge = getCourtBadgeStyle(rc.court_group, rc.court, rc.court_group_label);
            const title = getCaseDisplayTitle(rc);
            const showCaseNo = Boolean(rc.case_no && rc.case_no.trim() !== title.trim());

            return (
              <div
                key={rc.case_id}
                role="button"
                tabIndex={0}
                onClick={(e) =>
                  onOpenLocation(caseToNavLocation(rc), e.metaKey || e.ctrlKey)
                }
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    onOpenLocation(caseToNavLocation(rc), e.metaKey || e.ctrlKey);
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
                    {rc.decision_date && (
                      <span
                        className="font-mono-ide text-[10px] shrink-0"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        {rc.decision_date}
                      </span>
                    )}
                  </div>
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onOpenLocation(caseToNavLocation(rc), true);
                    }}
                    title="分割で開く"
                    className="p-1 rounded opacity-60 group-hover:opacity-100 hover:bg-white/10 shrink-0 cursor-pointer"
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
                    {rc.case_no}
                  </div>
                )}

                {rc.cited_law_titles && rc.cited_law_titles.length > 0 && (
                  <div className="flex flex-wrap gap-1 pt-0.5">
                    {rc.cited_law_titles.slice(0, 3).map((lt, i) => (
                      <span
                        key={`${lt}-${i}`}
                        className="px-1.5 py-0.2 rounded text-[9.5px] truncate max-w-[115px]"
                        style={{
                          backgroundColor: 'var(--accent-ref-bg)',
                          color: 'var(--accent-ref)',
                        }}
                      >
                        {lt}
                      </span>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
