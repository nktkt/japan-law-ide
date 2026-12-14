import { useEffect, useState } from 'react';
import { FileDiff, Loader2 } from 'lucide-react';
import { api } from '../../api/client';
import type { ArticleBlameResponse, DiffSelection } from '../../types/api';
import { getBlameRecencyColor } from '../../utils/format';

interface BlameTabProps {
  lawPath: string;
  file: string;
  onInspectCommit: (sel: DiffSelection) => void;
  onJumpToLine: (lineNo: number) => void;
}

export function BlameTab({
  lawPath,
  file,
  onInspectCommit,
  onJumpToLine,
}: BlameTabProps) {
  const [data, setData] = useState<ArticleBlameResponse | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    api
      .getArticleBlame(lawPath, file, controller.signal)
      .then((res) => setData(res))
      .catch(() => setData(null))
      .finally(() => setLoading(false));
    return () => controller.abort();
  }, [lawPath, file]);

  if (loading) {
    return (
      <div
        className="py-10 flex items-center justify-center gap-2 text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>行ごとの根拠法令を解析中…</span>
      </div>
    );
  }

  if (!data || data.lines.length === 0) {
    return (
      <div className="p-4 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
        Blame 情報がありません
      </div>
    );
  }

  return (
    <div className="p-2.5 space-y-1.5 overflow-y-auto h-full">
      <div className="text-[11px] px-1 pb-1" style={{ color: 'var(--text-muted)' }}>
        各行の最終改正法令（クリックで該当行または改正差分へ移動）
      </div>

      {data.lines.map((line) => {
        const recencyColor = getBlameRecencyColor(line.in_force, line.is_initial_egov);
        return (
          <div
            key={line.line_no}
            className="rounded-md border overflow-hidden flex items-stretch"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div
              className="w-1 shrink-0"
              style={{ backgroundColor: recencyColor }}
            />
            <div className="flex-1 min-w-0 p-2 space-y-1">
              <div className="flex items-center justify-between gap-2">
                <button
                  onClick={() => onJumpToLine(line.line_no)}
                  className="font-mono-ide text-[11px] font-semibold hover:underline cursor-pointer"
                  style={{ color: 'var(--accent-ref)' }}
                >
                  Line {line.line_no}
                </button>
                <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
                  {line.in_force || '初期収録'}
                </span>
              </div>

              <div className="text-xs font-medium leading-snug" style={{ color: 'var(--text-primary)' }}>
                {line.is_initial_egov
                  ? 'e-Gov 初期収録データ'
                  : line.amending_laws.join(' / ') || line.summary || line.author}
              </div>

              <div className="flex items-center justify-between gap-2 pt-0.5">
                <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
                  {line.promulgated ? `公布 ${line.promulgated}` : line.commit_sha.slice(0, 8)}
                </span>
                <button
                  onClick={() => onInspectCommit({ toSha: line.commit_sha })}
                  className="text-[10.5px] inline-flex items-center gap-1 hover:underline cursor-pointer"
                  style={{ color: 'var(--accent-ref)' }}
                >
                  <FileDiff className="w-3 h-3" />
                  <span>差分</span>
                </button>
              </div>
            </div>
          </div>
        );
      })}
    </div>
  );
}
