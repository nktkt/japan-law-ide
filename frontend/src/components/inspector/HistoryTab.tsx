import { useEffect, useState } from 'react';
import {
  ChevronDown,
  ChevronRight,
  Clock,
  FileDiff,
  GitCommitHorizontal,
  Loader2,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  ArticleDiffResponse,
  DiffSelection,
  RevisionEntry,
} from '../../types/api';
import { DiffRenderer } from '../editor/DiffRenderer';

interface HistoryTabProps {
  lawPath: string;
  file: string;
  onOpenDiffInEditor: (sel: DiffSelection) => void;
  onTimeTravelToDate: (date: string) => void;
}

export function HistoryTab({
  lawPath,
  file,
  onOpenDiffInEditor,
  onTimeTravelToDate,
}: HistoryTabProps) {
  const [revisions, setRevisions] = useState<RevisionEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [expandedSha, setExpandedSha] = useState<string | null>(null);
  const [inlineDiff, setInlineDiff] = useState<ArticleDiffResponse | null>(null);
  const [inlineDiffLoading, setInlineDiffLoading] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setExpandedSha(null);
    setInlineDiff(null);
    api
      .getArticleHistory(lawPath, file, controller.signal)
      .then((res) => setRevisions(res.revisions))
      .catch(() => setRevisions([]))
      .finally(() => setLoading(false));
    return () => controller.abort();
  }, [lawPath, file]);

  const toggleExpand = async (rev: RevisionEntry, idx: number) => {
    if (expandedSha === rev.commit_sha) {
      setExpandedSha(null);
      setInlineDiff(null);
      return;
    }

    setExpandedSha(rev.commit_sha);
    const parent = revisions[idx + 1];
    if (!parent) {
      setInlineDiff(null);
      return;
    }

    setInlineDiffLoading(true);
    try {
      const diff = await api.getArticleDiff({
        law: lawPath,
        file,
        from_sha: parent.commit_sha,
        to_sha: rev.commit_sha,
      });
      setInlineDiff(diff);
    } catch {
      setInlineDiff(null);
    } finally {
      setInlineDiffLoading(false);
    }
  };

  if (loading) {
    return (
      <div
        className="py-10 flex items-center justify-center gap-2 text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>改正履歴を読み込み中…</span>
      </div>
    );
  }

  if (revisions.length === 0) {
    return (
      <div className="p-4 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
        改正履歴が見つかりません
      </div>
    );
  }

  return (
    <div className="p-2.5 overflow-y-auto h-full">
      <div className="relative pl-4 space-y-2.5">
        {/* Vertical Git Graph Spine */}
        <div
          className="absolute left-[7px] top-3 bottom-3 w-[2px]"
          style={{ backgroundColor: 'var(--border-default)' }}
        />

        {revisions.map((rev, idx) => {
          const isLatest = idx === 0;
          const isExpanded = expandedSha === rev.commit_sha;
          const parent = revisions[idx + 1];

          return (
            <div key={rev.commit_sha} className="relative">
              {/* Graph Node Dot */}
              <span
                className="absolute -left-[13px] top-3 w-2.5 h-2.5 rounded-full border-2"
                style={{
                  backgroundColor: isLatest ? 'var(--accent-ref)' : 'var(--bg-surface)',
                  borderColor: isLatest ? 'var(--accent-ref)' : 'var(--border-strong)',
                }}
              />

              <div
                className="rounded-md border overflow-hidden"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: isExpanded ? 'var(--accent-ref)' : 'var(--border-subtle)',
                }}
              >
                <button
                  onClick={() => toggleExpand(rev, idx)}
                  className="w-full text-left p-2.5 space-y-1 cursor-pointer"
                >
                  <div className="flex items-center justify-between gap-1.5">
                    <div className="flex items-center gap-1.5 min-w-0">
                      {isExpanded ? (
                        <ChevronDown className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--text-muted)' }} />
                      ) : (
                        <ChevronRight className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--text-muted)' }} />
                      )}
                      <span
                        className="font-mono-ide text-xs font-semibold"
                        style={{ color: isLatest ? 'var(--accent-ref)' : 'var(--text-primary)' }}
                      >
                        {rev.in_force || rev.promulgated || '初期収録'}
                      </span>
                      {isLatest && (
                        <span
                          className="text-[9.5px] px-1.5 py-0.2 rounded font-semibold"
                          style={{
                            backgroundColor: 'var(--accent-ref-bg)',
                            color: 'var(--accent-ref)',
                          }}
                        >
                          現行
                        </span>
                      )}
                    </div>

                    <div className="flex items-center gap-1 font-mono-ide text-[10px] shrink-0">
                      {rev.lines_added > 0 && (
                        <span style={{ color: 'var(--diff-add-text)' }}>
                          +{rev.lines_added}
                        </span>
                      )}
                      {rev.lines_deleted > 0 && (
                        <span style={{ color: 'var(--diff-del-text)' }}>
                          -{rev.lines_deleted}
                        </span>
                      )}
                    </div>
                  </div>

                  <div
                    className="text-xs font-medium leading-snug pl-5"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    {rev.amending_laws.length > 0
                      ? rev.amending_laws.join(' / ')
                      : rev.subject || rev.author}
                  </div>

                  <div
                    className="flex items-center gap-2 text-[10px] font-mono-ide pl-5"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    <span className="inline-flex items-center gap-0.5">
                      <GitCommitHorizontal className="w-3 h-3" />
                      {rev.commit_sha.slice(0, 7)}
                    </span>
                    {rev.promulgated && <span>公布: {rev.promulgated}</span>}
                  </div>
                </button>

                {isExpanded && (
                  <div
                    className="border-t p-2 space-y-2"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      backgroundColor: 'var(--bg-surface)',
                    }}
                  >
                    {/* Action buttons */}
                    <div className="flex items-center gap-1.5 flex-wrap">
                      {parent && (
                        <button
                          onClick={() =>
                            onOpenDiffInEditor({
                              fromSha: parent.commit_sha,
                              toSha: rev.commit_sha,
                            })
                          }
                          className="px-2 py-1 rounded text-[11px] font-medium inline-flex items-center gap-1 cursor-pointer"
                          style={{
                            backgroundColor: 'var(--accent-ref-bg)',
                            color: 'var(--accent-ref)',
                          }}
                        >
                          <FileDiff className="w-3 h-3" />
                          <span>エディタで全画面Diff</span>
                        </button>
                      )}
                      {rev.in_force && (
                        <button
                          onClick={() => onTimeTravelToDate(rev.in_force!)}
                          className="px-2 py-1 rounded text-[11px] inline-flex items-center gap-1 cursor-pointer"
                          style={{
                            backgroundColor: 'var(--accent-timetravel-bg)',
                            color: 'var(--accent-timetravel)',
                          }}
                        >
                          <Clock className="w-3 h-3" />
                          <span>この時点を表示</span>
                        </button>
                      )}
                    </div>

                    {/* Inline diff preview */}
                    {!parent ? (
                      <div className="text-[11px] px-1" style={{ color: 'var(--text-muted)' }}>
                        最古の収録版です（比較対象の親リビジョンがありません）
                      </div>
                    ) : inlineDiffLoading ? (
                      <div
                        className="py-4 flex items-center justify-center gap-1.5 text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                        <span>差分プレビュー取得中…</span>
                      </div>
                    ) : inlineDiff ? (
                      <div className="max-h-72 overflow-y-auto">
                        <DiffRenderer diff={inlineDiff} style="unified" compact />
                      </div>
                    ) : null}
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
