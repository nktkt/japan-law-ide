import type { BookmarkItem, ParenDisplayMode, ThemeMode } from '../types/api';

const KEYS = {
  theme: 'lawide:theme',
  bookmarks: 'lawide:bookmarks',
  showBlame: 'lawide:showBlame',
  parenMode: 'lawide:parenMode',
  diffStyle: 'lawide:diffStyle',
} as const;

export function loadTheme(): ThemeMode {
  try {
    const val = localStorage.getItem(KEYS.theme);
    if (val === 'light' || val === 'dark') return val;
  } catch {
    // ignore
  }
  return 'dark';
}

export function saveTheme(theme: ThemeMode): void {
  try {
    localStorage.setItem(KEYS.theme, theme);
  } catch {
    // ignore
  }
}

export function loadBookmarks(): BookmarkItem[] {
  try {
    const raw = localStorage.getItem(KEYS.bookmarks);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed)) return parsed;
  } catch {
    // ignore
  }
  return [];
}

export function saveBookmarks(items: BookmarkItem[]): void {
  try {
    localStorage.setItem(KEYS.bookmarks, JSON.stringify(items));
  } catch {
    // ignore
  }
}

export function loadShowBlame(): boolean {
  try {
    const val = localStorage.getItem(KEYS.showBlame);
    if (val === 'false') return false;
    if (val === 'true') return true;
  } catch {
    // ignore
  }
  return true; // Enabled by default so IDE immediately showcases Git Blame!
}

export function saveShowBlame(val: boolean): void {
  try {
    localStorage.setItem(KEYS.showBlame, String(val));
  } catch {
    // ignore
  }
}

export function loadParenMode(): ParenDisplayMode {
  try {
    const val = localStorage.getItem(KEYS.parenMode);
    if (val === 'normal' || val === 'rainbow' || val === 'dim' || val === 'collapse') {
      return val;
    }
  } catch {
    // ignore
  }
  return 'rainbow';
}

export function saveParenMode(mode: ParenDisplayMode): void {
  try {
    localStorage.setItem(KEYS.parenMode, mode);
  } catch {
    // ignore
  }
}

export function loadDiffStyle(): 'split' | 'unified' {
  try {
    const val = localStorage.getItem(KEYS.diffStyle);
    if (val === 'split' || val === 'unified') return val;
  } catch {
    // ignore
  }
  return 'split';
}

export function saveDiffStyle(style: 'split' | 'unified'): void {
  try {
    localStorage.setItem(KEYS.diffStyle, style);
  } catch {
    // ignore
  }
}
