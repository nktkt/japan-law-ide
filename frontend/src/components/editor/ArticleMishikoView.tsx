import { useEffect, useState } from 'react';
import {
  Calendar,
  Columns2,
  FileDiff,
  Loader2,
  Rows2,
  Sparkles,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  ArticleMishikoResponse,
  LawTocResponse,
  NavLocation,
} from '../../types/api';
import { formatArticleLabel } from '../../utils/format';
import { DiffRenderer } from './DiffRenderer';

interface ArticleMishikoViewProps {
  lawPath: string;
  lawTitle: string;
  file: string;
  lawToc: LawTocResponse | null;
  diffStyle: 'split' | 'unified';
  onChangeDiffStyle: (style: 'split' | 'unified') => void;
  onOpenArticle: (loc: NavLocation) => void;
}

export function ArticleMishikoView({
  lawPath,
  lawTitle,
  file,
  lawToc,
  diffStyle,
  onChangeDiffStyle,
  onOpenArticle,
}: ArticleMishikoViewProps) {
  const [data, setData] = useState<ArticleMishikoResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    api
      .getArticleMishiko(lawPath, file, controller.signal)
      .then((res) => setData(res))
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err?.message || '施行予定データの取得に失敗しました');
        }
      })
      .finally(() => setLoading(false));
    return () => controller.abort();
  }, [lawPath, file]);

  if (loading) {
    return (
      <div
        className="flex-1 flex items-center justify-center gap-2 text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>mishiko ブランチとの差分を取得中…</span>
      </div>
    );
  }

  if (error) {
    return (
      <div className="p-6 text-xs" style={{ color: 'var(--diff-del-text)' }}>
        {error}
      </div>
    );
  }

  if (!data || !data.has_changes) {
    const otherMishikoFiles = (lawToc?.mishiko_files || []).filter((f) => f !== file);
    const articleMap = new Map((lawToc?.articles || []).map((a) => [a.file, a]));

    return (
      <div className="flex-1 overflow-y-auto p-8 flex flex-col items-center justify-center text-center space-y-4">
        <div
          className="w-12 h-12 rounded-xl flex items-center justify-center border"
          style={{
            backgroundColor: 'var(--bg-surface)',
            borderColor: 'var(--border-default)',
            color: 'var(--text-muted)',
          }}
        >
          <Sparkles className="w-5 h-5" />
        </div>

        <div className="space-y-1 max-w-md">
          <h3 className="text-sm font-semibold" style={{ color: 'var(--text-primary)' }}>
            この条文には施行予定（mishiko）の変更はありません
          </h3>
          <p className="text-xs leading-relaxed" style={{ color: 'var(--text-muted)' }}>
            現行の <code className="font-mono-ide">main</code> ブランチと未施行改正の{' '}
            <code className="font-mono-ide">mishiko</code> ブランチで本文は同一です。
          </p>
        </div>

        {otherMishikoFiles.length > 0 && (
          <div
            className="w-full max-w-lg rounded-lg border p-4 text-left space-y-2.5"
            style={{
              backgroundColor: 'var(--bg-surface)',
              borderColor: 'var(--accent-mishiko-border)',
            }}
          >
            <div
              className="flex items-center justify-between text-xs font-semibold"
              style={{ color: 'var(--accent-mishiko)' }}
            >
              <span className="flex items-center gap-1.5">
                <Sparkles className="w-3.5 h-3.5" />
                <span>同じ法令内の施行予定がある他の条文（{otherMishikoFiles.length}件）</span>
              </span>
              {lawToc?.mishiko_next_date && (
                <span className="font-mono-ide text-[10px]">
                  予定日: {lawToc.mishiko_next_date}
                </span>
              )}
            </div>

            <div className="flex flex-wrap gap-1.5">
              {otherMishikoFiles.slice(0, 24).map((mf) => {
                const entry = articleMap.get(mf);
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
                    className="px-2.5 py-1 rounded-md border text-xs transition-colors cursor-pointer hover:opacity-90"
                    style={{
                      backgroundColor: 'var(--accent-mishiko-bg)',
                      borderColor: 'var(--accent-mishiko-border)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    <span className="font-medium" style={{ color: 'var(--accent-mishiko)' }}>
                      {formatArticleLabel(entry?.article_num, mf)}
                    </span>
                    {entry?.caption && (
                      <span className="ml-1 text-[11px]" style={{ color: 'var(--text-secondary)' }}>
                        {entry.caption}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="flex flex-col h-full min-h-0">
      {/* Prominent Purple Mishiko Status Banner */}
      <div
        className="px-4 py-3 border-b shrink-0 flex items-start justify-between gap-4 flex-wrap"
        style={{
          backgroundColor: 'var(--accent-mishiko-bg)',
          borderColor: 'var(--accent-mishiko-border)',
        }}
      >
        <div className="space-y-1 min-w-0">
          <div className="flex items-center gap-2 flex-wrap">
            <span
              className="inline-flex items-center gap-1 px-2 py-0.5 rounded font-mono-ide text-[11px] font-semibold"
              style={{
                backgroundColor: 'var(--accent-mishiko)',
                color: '#0d1117',
              }}
            >
              <Sparkles className="w-3 h-3" />
              <span>施行予定 (mishiko)</span>
            </span>

            {data.status && (
              <span
                className="font-mono-ide text-[11px] px-1.5 py-0.5 rounded border"
                style={{
                  borderColor: 'var(--accent-mishiko-border)',
                  color: 'var(--accent-mishiko)',
                }}
              >
                {data.status === 'A'
                  ? '新設'
                  : data.status === 'D'
                    ? '削除予定'
                    : '改正予定'}
              </span>
            )}

            {data.in_force_date && (
              <span
                className="inline-flex items-center gap-1 font-mono-ide text-xs font-semibold"
                style={{ color: 'var(--text-primary)' }}
              >
                <Calendar className="w-3.5 h-3.5" style={{ color: 'var(--accent-mishiko)' }} />
                施行予定日: {data.in_force_date}
              </span>
            )}
          </div>

          <div
            className="flex items-center gap-3 flex-wrap text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            {data.amending_law && <span>改正法令: {data.amending_law}</span>}
            {data.promulgated_date && (
              <span className="font-mono-ide text-[11px]">
                公布日: {data.promulgated_date}
              </span>
            )}
            {data.date_note && (
              <span
                className="px-1.5 py-0.5 rounded text-[11px]"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  color: 'var(--text-secondary)',
                }}
              >
                注記: {data.date_note}
              </span>
            )}
          </div>
        </div>

        {/* Split / Unified toggle */}
        <div
          className="flex items-center rounded border p-0.5 text-[11px] shrink-0"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            borderColor: 'var(--border-default)',
          }}
        >
          <button
            onClick={() => onChangeDiffStyle('split')}
            className="px-2 py-0.5 rounded flex items-center gap-1 cursor-pointer"
            style={{
              backgroundColor: diffStyle === 'split' ? 'var(--bg-active)' : 'transparent',
              color: diffStyle === 'split' ? 'var(--text-primary)' : 'var(--text-muted)',
            }}
          >
            <Columns2 className="w-3 h-3" />
            <span>左右</span>
          </button>
          <button
            onClick={() => onChangeDiffStyle('unified')}
            className="px-2 py-0.5 rounded flex items-center gap-1 cursor-pointer"
            style={{
              backgroundColor: diffStyle === 'unified' ? 'var(--bg-active)' : 'transparent',
              color: diffStyle === 'unified' ? 'var(--text-primary)' : 'var(--text-muted)',
            }}
          >
            <Rows2 className="w-3 h-3" />
            <span>統合</span>
          </button>
        </div>
      </div>

      {/* Diff View */}
      <div className="flex-1 overflow-y-auto p-4">
        {data.diff ? (
          <DiffRenderer diff={data.diff} style={diffStyle} />
        ) : (
          <div
            className="py-10 flex flex-col items-center gap-2 text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            <FileDiff className="w-6 h-6 opacity-40" />
            <span>差分詳細を生成できませんでした</span>
          </div>
        )}
      </div>
    </div>
  );
}
