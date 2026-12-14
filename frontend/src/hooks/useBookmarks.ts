import { useCallback, useEffect, useState } from 'react';
import type { BookmarkItem, EditorTab } from '../types/api';
import { loadBookmarks, saveBookmarks } from '../utils/storage';

export function getBookmarkKey(
  item: Pick<BookmarkItem, 'kind' | 'lawPath' | 'file' | 'caseId'>
): string {
  if (item.kind === 'case' && item.caseId) {
    return `case::${item.caseId}`;
  }
  return `${item.lawPath}::${item.file}`;
}

export function useBookmarks() {
  const [bookmarks, setBookmarks] = useState<BookmarkItem[]>(() => loadBookmarks());

  useEffect(() => {
    saveBookmarks(bookmarks);
  }, [bookmarks]);

  const isBookmarked = useCallback(
    (tab: Pick<EditorTab, 'kind' | 'lawPath' | 'file' | 'caseId'>) => {
      const key = getBookmarkKey(tab);
      return bookmarks.some((b) => getBookmarkKey(b) === key);
    },
    [bookmarks]
  );

  const toggleBookmark = useCallback((item: Omit<BookmarkItem, 'addedAt'>) => {
    const key = getBookmarkKey(item);
    setBookmarks((prev) => {
      const exists = prev.some((b) => getBookmarkKey(b) === key);
      if (exists) {
        return prev.filter((b) => getBookmarkKey(b) !== key);
      }
      return [{ ...item, addedAt: Date.now() }, ...prev];
    });
  }, []);

  const removeBookmark = useCallback((key: string) => {
    setBookmarks((prev) => prev.filter((b) => getBookmarkKey(b) !== key));
  }, []);

  return { bookmarks, isBookmarked, toggleBookmark, removeBookmark };
}
