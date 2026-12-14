import { useEffect, useState } from 'react';
import { Calendar, FileDiff, Loader2, Sparkles } from 'lucide-react';
import { api } from '../../api/client';
import type {
  ArticleMishikoResponse,
  LawTocResponse,
  NavLocation,
} from '../../types/api';
import { formatArticleLabel } from '../../utils/format';

interface MishikoTabProps {
  lawPath: string;
  lawTitle: string;
  file: string;
  lawToc: LawTocResponse | null;
  onOpenMishikoDiffInEditor: () => void;
  onOpenArticle: (loc: NavLocation) => void;
}

export function MishikoTab({
  lawPath,
  lawTitle,
  file,
  lawToc,
  onOpenMishikoDiffInEditor,
  onOpenArticle,
}: MishikoTabProps) {
  const [data, setData] = useState<ArticleMishikoResponse | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    api
      .getArticleMishiko(lawPath, file, controller.signal)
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
        <span>施行予定を確認中…</span>
      </div>
    );
  }

  const articleMap = new Map((lawToc?.articles || []).map((a) => [a.file, a]));
  const lawMishikoFiles = lawToc?.mishiko_files || [];

  return (
    <div className="p-2.5 space-y-4 overflow-y-auto h-full">
      {/* Current article status */}
      <div
        className="rounded-md border p-3 space-y-2"
        style={{
          backgroundColor: data?.has_changes ? 'var(--accent-mishiko-bg)' : 'var(--bg-canvas)',
          borderColor: data?.has_changes
            ? 'var(--accent-mishiko-border)'
            : 'var(--border-subtle)',
        }}
      >
        <div
          className="flex items-center gap-1.5 text-xs font-semibold"
          style={{
            color: data?.has_changes ? 'var(--accent-mishiko)' : 'var(--text-secondary)',
          }}
        >
          <Sparkles className="w-3.5 h-3.5" />
          <span>
            {data?.has_changes ? 'この条文に施行予定の改正あり' : 'この条文の施行予定変更なし'}
          </span>
        </div>

        {data?.has_changes ? (
          <>
            <div className="space-y-1 text-[11px]" style={{ color: 'var(--text-secondary)' }}>
              {data.in_force_date && (
                <div className="flex items-center gap-1.5 font-mono-ide">
                  <Calendar className="w-3 h-3" style={{ color: 'var(--accent-mishiko)' }} />
                  <span>施行予定日: {data.in_force_date}</span>
                </div>
              )}
              {data.amending_law && <div>改正法令: {data.amending_law}</div>}
              {data.promulgated_date && (
                <div className="font-mono-ide">公布日: {data.promulgated_date}</div>
              )}
              {data.date_note && (
                <div className="text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
                  注記: {data.date_note}
                </div>
              )}
            </div>

            {data.diff && (
              <div className="flex items-center gap-2 font-mono-ide text-[11px]">
                <span style={{ color: 'var(--diff-add-text)' }}>
                  +{data.diff.stats.added} 追加
                </span>
                <span style={{ color: 'var(--diff-del-text)' }}>
                  -{data.diff.stats.deleted} 削除
                </span>
              </div>
            )}

            <button
              onClick={onOpenMishikoDiffInEditor}
              className="w-full py-1.5 rounded-md text-xs font-semibold flex items-center justify-center gap-1.5 cursor-pointer"
              style={{
                backgroundColor: 'var(--accent-mishiko)',
                color: '#0d1117',
              }}
            >
              <FileDiff className="w-3.5 h-3.5" />
              <span>エディタで施行予定Diffを開く</span>
            </button>
          </>
        ) : (
          <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            現在開いている条文は未施行ブランチ（mishiko）での変更対象外です。
          </p>
        )}
      </div>

      {/* Other mishiko articles in the same law */}
      <div className="space-y-1.5">
        <div
          className="flex items-center justify-between text-[11px] font-semibold"
          style={{ color: 'var(--text-secondary)' }}
        >
          <span>この法令内の未施行変更条文</span>
          <span className="font-mono-ide text-[10px]" style={{ color: 'var(--accent-mishiko)' }}>
            {lawMishikoFiles.length}件
          </span>
        </div>

        {lawMishikoFiles.length === 0 ? (
          <div className="text-[11px] px-1" style={{ color: 'var(--text-muted)' }}>
            この法令には現在、未施行の改正予定はありません。
          </div>
        ) : (
          <div className="space-y-1">
            {lawMishikoFiles.map((mf) => {
              const entry = articleMap.get(mf);
              const isCurrent = mf === file;
              return (
                <button
                  key={mf}
                  onClick={() =>
                    onOpenArticle({
                      lawPath,
                      lawTitle,
                      file: mf,
                      articleNum: entry?.article_num,
                      caption: entry?.caption || null,
                      hasMishiko: true,
                      mode: 'mishiko',
                    })
                  }
                  className="w-full text-left px-2.5 py-1.5 rounded-md border flex items-center justify-between gap-2 text-xs transition-colors cursor-pointer"
                  style={{
                    backgroundColor: isCurrent
                      ? 'var(--accent-mishiko-bg)'
                      : 'var(--bg-canvas)',
                    borderColor: isCurrent
                      ? 'var(--accent-mishiko-border)'
                      : 'var(--border-subtle)',
                  }}
                >
                  <div className="min-w-0 flex items-center gap-1.5">
                    <span
                      className="w-1.5 h-1.5 rounded-full shrink-0"
                      style={{ backgroundColor: 'var(--accent-mishiko)' }}
                    />
                    <span
                      className="font-medium shrink-0"
                      style={{ color: 'var(--text-primary)' }}
                    >
                      {formatArticleLabel(entry?.article_num, mf)}
                    </span>
                    {entry?.caption && (
                      <span
                        className="text-[11px] truncate"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {entry.caption}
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
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
