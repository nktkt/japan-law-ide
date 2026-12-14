import type { NoteColor } from '../types/api';

export interface NoteColorStyle {
  id: NoteColor;
  label: string;
  color: string;
  bg: string;
  border: string;
}

export const NOTE_COLORS: NoteColorStyle[] = [
  {
    id: 'amber',
    label: 'アンバー',
    color: 'var(--note-amber)',
    bg: 'var(--note-amber-bg)',
    border: 'var(--note-amber-border)',
  },
  {
    id: 'sky',
    label: 'スカイ',
    color: 'var(--note-sky)',
    bg: 'var(--note-sky-bg)',
    border: 'var(--note-sky-border)',
  },
  {
    id: 'emerald',
    label: 'エメラルド',
    color: 'var(--note-emerald)',
    bg: 'var(--note-emerald-bg)',
    border: 'var(--note-emerald-border)',
  },
  {
    id: 'rose',
    label: 'ローズ',
    color: 'var(--note-rose)',
    bg: 'var(--note-rose-bg)',
    border: 'var(--note-rose-border)',
  },
  {
    id: 'violet',
    label: 'バイオレット',
    color: 'var(--note-violet)',
    bg: 'var(--note-violet-bg)',
    border: 'var(--note-violet-border)',
  },
];

const NOTE_COLOR_MAP: Record<string, NoteColorStyle> = Object.fromEntries(
  NOTE_COLORS.map((c) => [c.id, c])
);

export function getNoteColorStyle(color?: string | null): NoteColorStyle {
  if (color && NOTE_COLOR_MAP[color]) {
    return NOTE_COLOR_MAP[color];
  }
  return NOTE_COLORS[0];
}
