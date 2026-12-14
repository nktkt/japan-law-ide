import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../api/client';
import type {
  FontFamilyPref,
  LayoutPreset,
  LineHeightPref,
  MaxWidthPref,
  OkuriganaMode,
  ThinkingMode,
  UserPreferences,
} from '../types/api';

const PREFS_STORAGE_KEY = 'lawide_user_preferences_v1';

export const DEFAULT_USER_PREFERENCES: UserPreferences = {
  layout_preset: 'standard',
  font_family: 'sans',
  font_size: 15,
  line_height: 'normal',
  max_width: 'comfortable',
  okurigana_mode: 'original',
  legal_terms_guide: true,
  ruby_guide: false,
  default_thinking_mode: 'balanced',
  zen_mode: false,
  active_project_id: 'default',
};

const LINE_HEIGHT_MAP: Record<string, string> = {
  compact: '1.62',
  normal: '1.88',
  relaxed: '2.16',
};

const MAX_WIDTH_MAP: Record<string, string> = {
  narrow: '64ch',
  comfortable: '82ch',
  standard: '82ch',
  wide: '108ch',
  full: '100%',
};

const FONT_FAMILY_MAP: Record<string, string> = {
  sans: '"Noto Sans JP Variable", "Noto Sans JP", "Hiragino Sans", "Hiragino Kaku Gothic ProN", system-ui, sans-serif',
  serif:
    '"Shippori Mincho", "Hiragino Mincho ProN", "Yu Mincho", "Noto Serif JP", "Times New Roman", Georgia, serif',
};

function sanitizePreferences(raw: Partial<UserPreferences> | null | undefined): UserPreferences {
  if (!raw || typeof raw !== 'object') return { ...DEFAULT_USER_PREFERENCES };
  const fontSizeNum = Number(raw.font_size);
  const clampedFontSize = Number.isFinite(fontSizeNum)
    ? Math.max(13, Math.min(22, Math.round(fontSizeNum)))
    : DEFAULT_USER_PREFERENCES.font_size;

  const okurigana =
    raw.okurigana_mode === 'modern' ||
    raw.okurigana_mode === 'ruby' ||
    raw.okurigana_mode === 'both' ||
    raw.okurigana_mode === 'original'
      ? raw.okurigana_mode
      : raw.ruby_guide
        ? 'ruby'
        : DEFAULT_USER_PREFERENCES.okurigana_mode;

  return {
    layout_preset:
      raw.layout_preset === 'zen' ||
      raw.layout_preset === 'research' ||
      raw.layout_preset === 'compact' ||
      raw.layout_preset === 'standard'
        ? (raw.layout_preset as LayoutPreset)
        : DEFAULT_USER_PREFERENCES.layout_preset,
    font_family:
      raw.font_family === 'serif' || raw.font_family === 'sans'
        ? (raw.font_family as FontFamilyPref)
        : DEFAULT_USER_PREFERENCES.font_family,
    font_size: clampedFontSize,
    line_height:
      raw.line_height === 'compact' ||
      raw.line_height === 'normal' ||
      raw.line_height === 'relaxed'
        ? (raw.line_height as LineHeightPref)
        : DEFAULT_USER_PREFERENCES.line_height,
    max_width:
      raw.max_width === 'narrow' ||
      raw.max_width === 'comfortable' ||
      raw.max_width === 'wide' ||
      raw.max_width === 'full'
        ? (raw.max_width as MaxWidthPref)
        : raw.max_width === 'standard'
          ? 'comfortable'
          : DEFAULT_USER_PREFERENCES.max_width,
    okurigana_mode: okurigana as OkuriganaMode,
    legal_terms_guide:
      typeof raw.legal_terms_guide === 'boolean'
        ? raw.legal_terms_guide
        : DEFAULT_USER_PREFERENCES.legal_terms_guide,
    ruby_guide: okurigana === 'ruby' || okurigana === 'both',
    default_thinking_mode:
      raw.default_thinking_mode === 'fast' ||
      raw.default_thinking_mode === 'balanced' ||
      raw.default_thinking_mode === 'deep'
        ? (raw.default_thinking_mode as ThinkingMode)
        : DEFAULT_USER_PREFERENCES.default_thinking_mode,
    zen_mode: typeof raw.zen_mode === 'boolean' ? raw.zen_mode : false,
    active_project_id:
      typeof raw.active_project_id === 'string' && raw.active_project_id.trim()
        ? raw.active_project_id.trim()
        : DEFAULT_USER_PREFERENCES.active_project_id,
  };
}

function loadLocalPreferences(): UserPreferences {
  try {
    const raw = localStorage.getItem(PREFS_STORAGE_KEY);
    if (!raw) return { ...DEFAULT_USER_PREFERENCES };
    return sanitizePreferences(JSON.parse(raw) as Partial<UserPreferences>);
  } catch {
    return { ...DEFAULT_USER_PREFERENCES };
  }
}

export function applyReaderCssVars(prefs: UserPreferences): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.style.setProperty('--reader-font-size', `${prefs.font_size}px`);
  root.style.setProperty(
    '--reader-line-height',
    LINE_HEIGHT_MAP[prefs.line_height] ?? LINE_HEIGHT_MAP.normal
  );
  root.style.setProperty(
    '--reader-max-width',
    MAX_WIDTH_MAP[prefs.max_width] ?? MAX_WIDTH_MAP.standard
  );
  root.style.setProperty(
    '--reader-font-family',
    FONT_FAMILY_MAP[prefs.font_family] ?? FONT_FAMILY_MAP.sans
  );
}

export interface UserPreferencesController {
  preferences: UserPreferences;
  loadedFromServer: boolean;
  updatePreferences: (patch: Partial<UserPreferences>) => void;
  resetPreferences: () => void;
}

export function useUserPreferences(enabled: boolean): UserPreferencesController {
  const [preferences, setPreferences] = useState<UserPreferences>(() => {
    const initial = loadLocalPreferences();
    applyReaderCssVars(initial);
    return initial;
  });
  const [loadedFromServer, setLoadedFromServer] = useState(false);
  const saveTimerRef = useRef<number | null>(null);
  const skipNextRemoteSyncRef = useRef(false);

  // Sync CSS variables + localStorage immediately
  useEffect(() => {
    applyReaderCssVars(preferences);
    try {
      localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(preferences));
    } catch {
      // ignore storage errors
    }
  }, [preferences]);

  // Fetch server-persisted preferences once authenticated
  useEffect(() => {
    if (!enabled) {
      setLoadedFromServer(false);
      return;
    }
    const controller = new AbortController();
    api
      .getUserPreferences(controller.signal)
      .then((serverPrefs) => {
        if (controller.signal.aborted) return;
        const clean = sanitizePreferences(serverPrefs);
        skipNextRemoteSyncRef.current = true;
        setPreferences(clean);
        setLoadedFromServer(true);
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setLoadedFromServer(true);
        }
      });
    return () => controller.abort();
  }, [enabled]);

  // Debounced PUT /api/user/preferences
  const persistRemote = useCallback(
    (next: UserPreferences) => {
      if (!enabled) return;
      if (saveTimerRef.current) {
        window.clearTimeout(saveTimerRef.current);
      }
      saveTimerRef.current = window.setTimeout(() => {
        api.saveUserPreferences(next).catch(() => {
          // keep local copy if offline/transient error
        });
      }, 320);
    },
    [enabled]
  );

  useEffect(() => {
    return () => {
      if (saveTimerRef.current) window.clearTimeout(saveTimerRef.current);
    };
  }, []);

  const updatePreferences = useCallback(
    (patch: Partial<UserPreferences>) => {
      setPreferences((prev) => {
        const merged = sanitizePreferences({ ...prev, ...patch });
        if (skipNextRemoteSyncRef.current) {
          skipNextRemoteSyncRef.current = false;
        } else {
          persistRemote(merged);
        }
        return merged;
      });
    },
    [persistRemote]
  );

  const resetPreferences = useCallback(() => {
    const fresh = { ...DEFAULT_USER_PREFERENCES };
    setPreferences(fresh);
    persistRemote(fresh);
  }, [persistRemote]);

  return {
    preferences,
    loadedFromServer,
    updatePreferences,
    resetPreferences,
  };
}
