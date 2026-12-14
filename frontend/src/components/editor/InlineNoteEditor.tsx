import { useState } from 'react';
import { Check, Loader2, StickyNote, Tag, Trash2, X } from 'lucide-react';
import type { AnnotationItem, NoteColor, ProjectSummary } from '../../types/api';
import { getNoteColorStyle, NOTE_COLORS } from '../../utils/noteColors';

interface InlineNoteEditorProps {
  existing?: AnnotationItem | null;
  projects: ProjectSummary[];
  defaultProjectId: string;
  lineNo: number;
  paraNum?: number | null;
  quoteText: string;
  onSave: (draft: {
    projectId: string;
    color: NoteColor;
    memo: string;
    tags: string[];
  }) => Promise<void>;
  onDelete?: (annotationId: string) => Promise<void>;
  onCancel: () => void;
}

export function InlineNoteEditor({
  existing,
  projects,
  defaultProjectId,
  lineNo,
  paraNum,
  quoteText,
  onSave,
  onDelete,
  onCancel,
}: InlineNoteEditorProps) {
  const [projectId, setProjectId] = useState<string>(
    existing?.project_id || defaultProjectId || 'default'
  );
  const [color, setColor] = useState<NoteColor>(existing?.color || 'amber');
  const [memo, setMemo] = useState<string>(existing?.memo || '');
  const [tagsInput, setTagsInput] = useState<string>(
    existing?.tags?.join(', ') || ''
  );
  const [saving, setSaving] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const activeStyle = getNoteColorStyle(color);

  const parseTags = (raw: string): string[] =>
    Array.from(
      new Set(
        raw
          .split(/[,、\s]+/)
          .map((t) => t.trim().replace(/^#/, ''))
          .filter(Boolean)
      )
    );

  const handleSubmit = async (e?: React.FormEvent) => {
    if (e) e.preventDefault();
    if (saving || deleting) return;
    setSaving(true);
    setError(null);
    try {
      await onSave({
        projectId,
        color,
        memo: memo.trim(),
        tags: parseTags(tagsInput),
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : '保存に失敗しました');
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    if (!existing || !onDelete || saving || deleting) return;
    setDeleting(true);
    setError(null);
    try {
      await onDelete(existing.id);
    } catch (err) {
      setError(err instanceof Error ? err.message : '削除に失敗しました');
      setDeleting(false);
    }
  };

  return (
    <form
      onSubmit={handleSubmit}
      className="my-1.5 rounded-lg border p-3 max-w-[78ch] space-y-2.5 shadow-sm"
      style={{
        backgroundColor: 'var(--bg-elevated)',
        borderColor: activeStyle.border,
        borderLeftWidth: '3px',
        borderLeftColor: activeStyle.color,
      }}
    >
      {/* Header Row: Title + Color Swatches + Project Selector */}
      <div className="flex items-center justify-between gap-2 flex-wrap">
        <div className="flex items-center gap-2">
          <span
            className="inline-flex items-center gap-1 text-[11px] font-semibold"
            style={{ color: activeStyle.color }}
          >
            <StickyNote className="w-3.5 h-3.5" />
            <span>{existing ? 'ハイライト・メモを編集' : 'ハイライト・メモを追加'}</span>
          </span>
          <span
            className="font-mono-ide text-[10px] px-1.5 py-0.5 rounded"
            style={{
              backgroundColor: 'var(--bg-hover)',
              color: 'var(--text-muted)',
            }}
          >
            L{lineNo}
            {paraNum ? ` · 第${paraNum}項` : ''}
          </span>
        </div>

        <div className="flex items-center gap-2.5">
          {/* 5 Color Swatches */}
          <div className="flex items-center gap-1.5" role="radiogroup" aria-label="マーカー色">
            {NOTE_COLORS.map((swatch) => {
              const selected = color === swatch.id;
              return (
                <button
                  key={swatch.id}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  aria-label={swatch.label}
                  title={swatch.label}
                  onClick={() => setColor(swatch.id)}
                  className="w-4 h-4 rounded-full transition-transform cursor-pointer flex items-center justify-center"
                  style={{
                    backgroundColor: swatch.color,
                    transform: selected ? 'scale(1.18)' : 'scale(1)',
                    boxShadow: selected
                      ? `0 0 0 2px var(--bg-elevated), 0 0 0 3.5px ${swatch.color}`
                      : 'none',
                  }}
                >
                  {selected && <Check className="w-2.5 h-2.5 text-[#0d1117] stroke-[3]" />}
                </button>
              );
            })}
          </div>

          {/* Project selector */}
          {projects.length > 0 && (
            <select
              value={projectId}
              onChange={(e) => setProjectId(e.target.value)}
              aria-label="保存先案件"
              className="h-6 px-2 rounded border text-[11px] outline-none cursor-pointer max-w-[160px]"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            >
              {projects.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          )}
        </div>
      </div>

      {/* Quote Preview */}
      {quoteText && (
        <div
          className="text-[11px] px-2.5 py-1 rounded border-l-2 truncate"
          style={{
            backgroundColor: activeStyle.bg,
            borderLeftColor: activeStyle.color,
            color: 'var(--text-secondary)',
          }}
        >
          {quoteText}
        </div>
      )}

      {/* Memo Textarea */}
      <textarea
        value={memo}
        onChange={(e) => setMemo(e.target.value)}
        onKeyDown={(e) => {
          if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
            e.preventDefault();
            handleSubmit();
          } else if (e.key === 'Escape') {
            e.preventDefault();
            onCancel();
          }
        }}
        rows={2}
        autoFocus
        placeholder="調査メモ・解釈ポイント・確認事項などを入力…（⌘↵ で保存）"
        className="w-full rounded-md border px-2.5 py-1.5 text-xs outline-none resize-y leading-relaxed"
        style={{
          backgroundColor: 'var(--bg-input)',
          borderColor: 'var(--border-default)',
          color: 'var(--text-primary)',
        }}
      />

      {/* Tags Input + Actions */}
      <div className="flex items-center justify-between gap-2 flex-wrap">
        <div
          className="flex items-center gap-1.5 flex-1 min-w-[180px] h-7 px-2 rounded-md border"
          style={{
            backgroundColor: 'var(--bg-input)',
            borderColor: 'var(--border-default)',
          }}
        >
          <Tag className="w-3 h-3 shrink-0" style={{ color: 'var(--text-muted)' }} />
          <input
            type="text"
            value={tagsInput}
            onChange={(e) => setTagsInput(e.target.value)}
            placeholder="タグ（カンマ区切り 例: 争点, 判例確認）"
            className="flex-1 bg-transparent text-[11px] outline-none"
            style={{ color: 'var(--text-primary)' }}
          />
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          {existing && onDelete && (
            <button
              type="button"
              onClick={handleDelete}
              disabled={saving || deleting}
              className="h-7 px-2.5 rounded-md border text-[11px] font-medium inline-flex items-center gap-1 cursor-pointer transition-colors disabled:opacity-50"
              style={{
                backgroundColor: 'var(--diff-del-bg)',
                borderColor: 'color-mix(in srgb, var(--diff-del-text) 40%, transparent)',
                color: 'var(--diff-del-text)',
              }}
            >
              {deleting ? (
                <Loader2 className="w-3 h-3 animate-spin" />
              ) : (
                <Trash2 className="w-3 h-3" />
              )}
              <span>削除</span>
            </button>
          )}

          <button
            type="button"
            onClick={onCancel}
            disabled={saving || deleting}
            className="h-7 px-2.5 rounded-md border text-[11px] inline-flex items-center gap-1 cursor-pointer transition-colors"
            style={{
              backgroundColor: 'var(--bg-surface)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
          >
            <X className="w-3 h-3" />
            <span>キャンセル</span>
          </button>

          <button
            type="submit"
            disabled={saving || deleting}
            className="h-7 px-3 rounded-md text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer transition-opacity disabled:opacity-50"
            style={{
              backgroundColor: activeStyle.color,
              color: '#0d1117',
            }}
          >
            {saving ? (
              <Loader2 className="w-3 h-3 animate-spin" />
            ) : (
              <Check className="w-3 h-3" />
            )}
            <span>保存</span>
          </button>
        </div>
      </div>

      {error && (
        <div className="text-[11px]" style={{ color: 'var(--diff-del-text)' }}>
          {error}
        </div>
      )}
    </form>
  );
}

interface InlineNotePillRowProps {
  notes: AnnotationItem[];
  onEdit: (note: AnnotationItem) => void;
}

export function InlineNotePillRow({ notes, onEdit }: InlineNotePillRowProps) {
  if (notes.length === 0) return null;
  return (
    <div className="flex flex-wrap items-center gap-1.5 py-1 max-w-[82ch]">
      {notes.map((note) => {
        const style = getNoteColorStyle(note.color);
        return (
          <button
            key={note.id}
            type="button"
            onClick={() => onEdit(note)}
            title="クリックしてメモを編集"
            className="group/pill max-w-full inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md border text-[11px] transition-colors cursor-pointer text-left"
            style={{
              backgroundColor: style.bg,
              borderColor: style.border,
              color: 'var(--text-primary)',
            }}
          >
            <span
              className="w-2 h-2 rounded-full shrink-0"
              style={{ backgroundColor: style.color }}
            />
            <StickyNote className="w-3 h-3 shrink-0" style={{ color: style.color }} />
            <span className="truncate max-w-[360px] font-medium">
              {note.memo || '（ハイライトのみ）'}
            </span>
            {note.tags.length > 0 && (
              <span className="inline-flex items-center gap-1 shrink-0">
                {note.tags.slice(0, 3).map((tag) => (
                  <span
                    key={tag}
                    className="px-1.5 py-0 rounded text-[9.5px] font-mono-ide"
                    style={{
                      backgroundColor: 'var(--bg-elevated)',
                      color: style.color,
                    }}
                  >
                    #{tag}
                  </span>
                ))}
                {note.tags.length > 3 && (
                  <span
                    className="text-[9.5px] font-mono-ide"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    +{note.tags.length - 3}
                  </span>
                )}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
