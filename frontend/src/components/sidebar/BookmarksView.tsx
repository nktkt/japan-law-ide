import { Bookmark, FileText, Landmark, Trash2 } from 'lucide-react';
import { getBookmarkKey } from '../../hooks/useBookmarks';
import type { BookmarkItem, NavLocation } from '../../types/api';
import { getCourtBadgeStyle } from '../../utils/caselaw';
import { formatArticleLabel } from '../../utils/format';

interface BookmarksViewProps {
  bookmarks: BookmarkItem[];
  onOpenArticle: (loc: NavLocation, openToSide?: boolean) => void;
  onRemoveBookmark: (key: string) => void;
}

export function BookmarksView({
  bookmarks,
  onOpenArticle,
  onRemoveBookmark,
}: BookmarksViewProps) {
  if (bookmarks.length === 0) {
    return (
      <div className="p-5 text-center space-y-2">
        <Bookmark
          className="w-7 h-7 mx-auto opacity-30"
          style={{ color: 'var(--text-muted)' }}
        />
        <div className="text-xs font-medium" style={{ color: 'var(--text-secondary)' }}>
          ブックマークはまだありません
        </div>
        <p className="text-[11px] leading-relaxed" style={{ color: 'var(--text-muted)' }}>
          エディタタブ右上のスターアイコンをクリックすると、よく参照する条文や判例をここに保存できます。
        </p>
      </div>
    );
  }

  return (
    <div className="p-2 space-y-1 overflow-y-auto h-full">
      {bookmarks.map((bm) => {
        const key = getBookmarkKey(bm);
        const isCase = bm.kind === 'case' && Boolean(bm.caseId);

        if (isCase) {
          const badge = getCourtBadgeStyle(bm.courtGroup, bm.court);
          return (
            <div
              key={key}
              className="group rounded-md border flex items-center justify-between gap-1 pr-1.5 transition-colors"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <button
                onClick={(e) =>
                  onOpenArticle(
                    {
                      kind: 'case',
                      caseId: bm.caseId!,
                      casePath: bm.casePath,
                      court: bm.court,
                      courtGroup: bm.courtGroup,
                      caseNo: bm.caseNo,
                      caseTitle: bm.caseTitle,
                      decisionDate: bm.decisionDate,
                    },
                    e.metaKey || e.ctrlKey
                  )
                }
                className="flex-1 min-w-0 text-left p-2 cursor-pointer"
              >
                <div className="flex items-center gap-1.5">
                  <Landmark
                    className="w-3.5 h-3.5 shrink-0"
                    style={{ color: 'var(--accent-case)' }}
                  />
                  <span
                    className="px-1 py-0.2 rounded border text-[9.5px] font-semibold shrink-0"
                    style={{
                      backgroundColor: badge.bg,
                      borderColor: badge.border,
                      color: badge.color,
                    }}
                  >
                    {badge.label}
                  </span>
                  {bm.decisionDate && (
                    <span
                      className="font-mono-ide text-[10px] shrink-0"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {bm.decisionDate}
                    </span>
                  )}
                </div>
                <div
                  className="text-xs font-semibold truncate mt-0.5 pl-5"
                  style={{ color: 'var(--text-primary)' }}
                >
                  {bm.caseTitle || bm.caseNo || bm.caseId}
                </div>
                {bm.caseNo && bm.caseNo !== bm.caseTitle && (
                  <div
                    className="font-mono-ide text-[10px] truncate pl-5"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    {bm.caseNo}
                  </div>
                )}
              </button>

              <button
                onClick={() => onRemoveBookmark(key)}
                title="ブックマーク解除"
                className="p-1.5 rounded opacity-50 group-hover:opacity-100 transition-opacity cursor-pointer"
                style={{ color: 'var(--text-muted)' }}
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>
          );
        }

        return (
          <div
            key={key}
            className="group rounded-md border flex items-center justify-between gap-1 pr-1.5 transition-colors"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <button
              onClick={(e) =>
                onOpenArticle(
                  {
                    kind: 'article',
                    lawPath: bm.lawPath,
                    lawTitle: bm.lawTitle,
                    file: bm.file,
                    articleNum: bm.articleNum,
                    caption: bm.caption,
                  },
                  e.metaKey || e.ctrlKey
                )
              }
              className="flex-1 min-w-0 text-left p-2 cursor-pointer"
            >
              <div className="flex items-center gap-1.5">
                <FileText
                  className="w-3.5 h-3.5 shrink-0"
                  style={{ color: 'var(--accent-def)' }}
                />
                <span
                  className="text-xs font-semibold truncate"
                  style={{ color: 'var(--text-primary)' }}
                >
                  {bm.lawTitle}
                </span>
                <span
                  className="text-xs font-medium shrink-0"
                  style={{ color: 'var(--accent-ref)' }}
                >
                  {formatArticleLabel(bm.articleNum, bm.file)}
                </span>
              </div>
              {bm.caption && (
                <div
                  className="text-[11px] truncate mt-0.5 pl-5"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {bm.caption}
                </div>
              )}
            </button>

            <button
              onClick={() => onRemoveBookmark(key)}
              title="ブックマーク解除"
              className="p-1.5 rounded opacity-50 group-hover:opacity-100 transition-opacity cursor-pointer"
              style={{ color: 'var(--text-muted)' }}
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
