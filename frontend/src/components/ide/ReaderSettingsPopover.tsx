import { useEffect, useRef } from 'react';
import {
  BookOpenCheck,
  Columns3,
  Maximize2,
  Minus,
  Plus,
  RotateCcw,
  Sparkles,
  Type,
} from 'lucide-react';
import type {
  FontFamilyPref,
  LayoutPreset,
  LineHeightPref,
  MaxWidthPref,
  OkuriganaMode,
  UserPreferences,
} from '../../types/api';

interface ReaderSettingsPopoverProps {
  open: boolean;
  preferences: UserPreferences;
  onUpdate: (patch: Partial<UserPreferences>) => void;
  onApplyLayoutPreset: (preset: LayoutPreset) => void;
  onReset: () => void;
  onClose: () => void;
}

const LAYOUT_PRESETS: Array<{ id: LayoutPreset; label: string; desc: string }> = [
  { id: 'standard', label: '標準 IDE', desc: 'サイドバー＋本文＋右パネル' },
  { id: 'zen', label: '集中リーディング', desc: 'Zen 全画面 (⌘⇧Z)' },
  { id: 'research', label: 'リサーチ重視', desc: '分割表示＋AI/インスペクタ' },
  { id: 'compact', label: 'コンパクト', desc: '狭い画面でも一覧性重視' },
];

const OKURIGANA_OPTIONS: Array<{ id: OkuriganaMode; label: string }> = [
  { id: 'original', label: '原文' },
  { id: 'modern', label: '現代送り仮名' },
  { id: 'ruby', label: 'ふりがな' },
  { id: 'both', label: '両方' },
];

const LINE_HEIGHT_OPTIONS: Array<{ id: LineHeightPref; label: string }> = [
  { id: 'compact', label: '狭め' },
  { id: 'normal', label: '標準' },
  { id: 'relaxed', label: 'ゆったり' },
];

const MAX_WIDTH_OPTIONS: Array<{ id: MaxWidthPref; label: string }> = [
  { id: 'narrow', label: '64ch' },
  { id: 'comfortable', label: '標準' },
  { id: 'wide', label: '広め' },
  { id: 'full', label: '全幅' },
];

export function ReaderSettingsPopover({
  open,
  preferences,
  onUpdate,
  onApplyLayoutPreset,
  onReset,
  onClose,
}: ReaderSettingsPopoverProps) {
  const ref = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <>
      <div className="fixed inset-0 z-40" onClick={onClose} />
      <div
        ref={ref}
        data-testid="reader-settings-popover"
        className="absolute right-0 mt-1.5 w-[356px] max-w-[calc(100vw-24px)] max-h-[82vh] overflow-y-auto rounded-xl border p-3.5 z-50 space-y-3.5"
        style={{
          backgroundColor: 'var(--bg-elevated)',
          borderColor: 'var(--border-default)',
          boxShadow: 'var(--shadow-popover)',
        }}
      >
        {/* Header */}
        <div
          className="flex items-center justify-between pb-2 border-b"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div className="flex items-center gap-1.5">
            <Type className="w-4 h-4" style={{ color: 'var(--accent-primary)' }} />
            <span className="text-xs font-bold">読みやすさ・表示設定</span>
          </div>
          <button
            type="button"
            onClick={onReset}
            className="text-[10.5px] inline-flex items-center gap-1 hover:underline cursor-pointer"
            style={{ color: 'var(--text-muted)' }}
            title="すべての表示設定をデフォルトに戻す"
          >
            <RotateCcw className="w-3 h-3" />
            <span>初期化</span>
          </button>
        </div>

        {/* 1. Layout Preset */}
        <div className="space-y-1.5">
          <div
            className="text-[10.5px] font-semibold flex items-center gap-1.5"
            style={{ color: 'var(--text-secondary)' }}
          >
            <Columns3 className="w-3.5 h-3.5" />
            <span>配置プリセット</span>
          </div>
          <div className="grid grid-cols-2 gap-1.5">
            {LAYOUT_PRESETS.map((preset) => {
              const active =
                preset.id === 'zen'
                  ? preferences.zen_mode
                  : !preferences.zen_mode && preferences.layout_preset === preset.id;
              return (
                <button
                  key={preset.id}
                  type="button"
                  onClick={() => onApplyLayoutPreset(preset.id)}
                  data-testid={`layout-preset-${preset.id}`}
                  className="text-left px-2.5 py-2 rounded-lg border transition-colors cursor-pointer"
                  style={{
                    backgroundColor: active ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
                    borderColor: active
                      ? 'color-mix(in srgb, var(--accent-ref) 50%, transparent)'
                      : 'var(--border-subtle)',
                  }}
                >
                  <div
                    className="text-[11.5px] font-semibold flex items-center gap-1"
                    style={{ color: active ? 'var(--accent-ref)' : 'var(--text-primary)' }}
                  >
                    {preset.id === 'zen' && <Maximize2 className="w-3 h-3" />}
                    <span>{preset.label}</span>
                  </div>
                  <div className="text-[10px] mt-0.5 truncate" style={{ color: 'var(--text-muted)' }}>
                    {preset.desc}
                  </div>
                </button>
              );
            })}
          </div>
        </div>

        {/* 2. Font Family */}
        <div className="space-y-1.5">
          <div className="text-[10.5px] font-semibold" style={{ color: 'var(--text-secondary)' }}>
            書体（フォント）
          </div>
          <div
            className="grid grid-cols-2 p-0.5 rounded-lg border gap-1"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
            }}
          >
            {(
              [
                ['sans', 'Noto Sans JP（ゴシック）'],
                ['serif', '明朝体（法典紙面）'],
              ] as Array<[FontFamilyPref, string]>
            ).map(([id, label]) => {
              const active = preferences.font_family === id;
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => onUpdate({ font_family: id })}
                  className="py-1.5 px-2 rounded-md text-[11px] transition-colors cursor-pointer"
                  style={{
                    backgroundColor: active ? 'var(--bg-active)' : 'transparent',
                    color: active ? 'var(--text-primary)' : 'var(--text-muted)',
                    fontWeight: active ? 600 : 400,
                    fontFamily:
                      id === 'serif'
                        ? '"Hiragino Mincho ProN", "Yu Mincho", Georgia, serif'
                        : undefined,
                  }}
                >
                  {label}
                </button>
              );
            })}
          </div>
        </div>

        {/* 3. Font Size Slider (13px - 22px) */}
        <div className="space-y-1.5">
          <div className="flex items-center justify-between text-[10.5px]">
            <span className="font-semibold" style={{ color: 'var(--text-secondary)' }}>
              文字サイズ
            </span>
            <span className="font-mono-ide font-semibold" style={{ color: 'var(--accent-primary)' }}>
              {preferences.font_size}px
            </span>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() =>
                onUpdate({ font_size: Math.max(13, preferences.font_size - 1) })
              }
              aria-label="文字を小さく"
              className="w-7 h-7 rounded-md border flex items-center justify-center cursor-pointer"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-secondary)',
              }}
            >
              <Minus className="w-3.5 h-3.5" />
            </button>
            <input
              type="range"
              min={13}
              max={22}
              step={1}
              value={preferences.font_size}
              onChange={(e) => onUpdate({ font_size: Number(e.target.value) })}
              data-testid="reader-fontsize-slider"
              className="flex-1 accent-sky-500 cursor-pointer"
            />
            <button
              type="button"
              onClick={() =>
                onUpdate({ font_size: Math.min(22, preferences.font_size + 1) })
              }
              aria-label="文字を大きく"
              className="w-7 h-7 rounded-md border flex items-center justify-center cursor-pointer"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-secondary)',
              }}
            >
              <Plus className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        {/* 4. Line Height & Max Width */}
        <div className="grid grid-cols-2 gap-2.5">
          <div className="space-y-1">
            <div className="text-[10.5px] font-semibold" style={{ color: 'var(--text-secondary)' }}>
              行間
            </div>
            <div
              className="flex rounded-md border p-0.5"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-default)',
              }}
            >
              {LINE_HEIGHT_OPTIONS.map((opt) => {
                const active = preferences.line_height === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => onUpdate({ line_height: opt.id })}
                    className="flex-1 py-1 rounded text-[10.5px] cursor-pointer transition-colors"
                    style={{
                      backgroundColor: active ? 'var(--bg-active)' : 'transparent',
                      color: active ? 'var(--text-primary)' : 'var(--text-muted)',
                      fontWeight: active ? 600 : 400,
                    }}
                  >
                    {opt.label}
                  </button>
                );
              })}
            </div>
          </div>

          <div className="space-y-1">
            <div className="text-[10.5px] font-semibold" style={{ color: 'var(--text-secondary)' }}>
              本文最大幅
            </div>
            <div
              className="flex rounded-md border p-0.5"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-default)',
              }}
            >
              {MAX_WIDTH_OPTIONS.map((opt) => {
                const active = preferences.max_width === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => onUpdate({ max_width: opt.id })}
                    className="flex-1 py-1 rounded text-[10px] cursor-pointer transition-colors"
                    style={{
                      backgroundColor: active ? 'var(--bg-active)' : 'transparent',
                      color: active ? 'var(--text-primary)' : 'var(--text-muted)',
                      fontWeight: active ? 600 : 400,
                    }}
                  >
                    {opt.label}
                  </button>
                );
              })}
            </div>
          </div>
        </div>

        {/* 5. Okurigana & Furigana Mode */}
        <div
          className="pt-2.5 border-t space-y-1.5"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div
            className="text-[10.5px] font-semibold flex items-center justify-between"
            style={{ color: 'var(--text-secondary)' }}
          >
            <span className="flex items-center gap-1">
              <Sparkles className="w-3 h-3" style={{ color: 'var(--accent-junyo)' }} />
              <span>送り仮名補完・難読漢字ふりがな</span>
            </span>
          </div>
          <div
            className="grid grid-cols-4 rounded-md border p-0.5 gap-0.5"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
            }}
          >
            {OKURIGANA_OPTIONS.map((opt) => {
              const active = preferences.okurigana_mode === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() =>
                    onUpdate({
                      okurigana_mode: opt.id,
                      ruby_guide: opt.id === 'ruby' || opt.id === 'both',
                    })
                  }
                  data-testid={`okurigana-mode-${opt.id}`}
                  className="py-1 px-1 rounded text-[10.5px] whitespace-nowrap cursor-pointer transition-colors"
                  style={{
                    backgroundColor: active ? 'var(--accent-junyo-bg)' : 'transparent',
                    color: active ? 'var(--accent-junyo)' : 'var(--text-muted)',
                    fontWeight: active ? 600 : 400,
                  }}
                >
                  {opt.label}
                </button>
              );
            })}
          </div>
          <div className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
            例: 雇入れ → 雇<span className="okurigana-hint">[い]</span>入れ ／{' '}
            <ruby className="legal-ruby">
              瑕疵<rt>かし</rt>
            </ruby>
            ・
            <ruby className="legal-ruby">
              相殺<rt>そうさい</rt>
            </ruby>
          </div>
        </div>

        {/* 6. Legal Terms Guide Toggle */}
        <div
          className="pt-2.5 border-t flex items-center justify-between gap-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div className="min-w-0">
            <div className="text-xs font-semibold flex items-center gap-1.5">
              <BookOpenCheck className="w-3.5 h-3.5" style={{ color: 'var(--accent-legal-term)' }} />
              <span>法律用語ガイド（120語+）</span>
            </div>
            <p className="text-[10.5px] mt-0.5 leading-snug" style={{ color: 'var(--text-muted)' }}>
              <span className="span-legal-term">善意</span>・
              <span className="span-legal-term">みなす</span>・
              <span className="span-legal-term">ただし</span> 等をホバーで即解説
            </p>
          </div>

          <button
            type="button"
            role="switch"
            aria-checked={preferences.legal_terms_guide}
            data-testid="legal-terms-guide-toggle"
            onClick={() => onUpdate({ legal_terms_guide: !preferences.legal_terms_guide })}
            className="w-10 h-5.5 rounded-full relative transition-colors cursor-pointer shrink-0 p-0.5"
            style={{
              backgroundColor: preferences.legal_terms_guide
                ? 'var(--accent-legal-term)'
                : 'var(--border-strong)',
            }}
          >
            <span
              className="block w-4.5 h-4.5 rounded-full bg-white shadow-xs transition-transform"
              style={{
                transform: preferences.legal_terms_guide ? 'translateX(18px)' : 'translateX(0)',
              }}
            />
          </button>
        </div>
      </div>
    </>
  );
}
