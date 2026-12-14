import { useMemo, useState } from 'react';
import {
  Check,
  Columns2,
  Copy,
  Download,
  FileJson,
  FolderKanban,
  FolderPlus,
  Landmark,
  Loader2,
  Pencil,
  Scale,
  Search,
  StickyNote,
  Tag,
  Trash2,
  X,
} from 'lucide-react';
import type { WorkspaceNotesController } from '../../hooks/useWorkspaceNotes';
import type { AnnotationItem, NavLocation, NoteColor } from '../../types/api';
import { getNoteColorStyle, NOTE_COLORS } from '../../utils/noteColors';

interface NotesViewProps {
  notes: WorkspaceNotesController;
  onOpenArticle: (loc: NavLocation, openToSide?: boolean) => void;
  onOpenProjectManager?: () => void;
}

export function NotesView({ notes, onOpenArticle, onOpenProjectManager }: NotesViewProps) {
  const [searchQuery, setSearchQuery] = useState('');
  const [colorFilter, setColorFilter] = useState<NoteColor | null>(null);
  const [tagFilter, setTagFilter] = useState<string | null>(null);

  // Inline new-project creator
  const [creatingProject, setCreatingProject] = useState(false);
  const [newProjName, setNewProjName] = useState('');
  const [newProjDesc, setNewProjDesc] = useState('');
  const [newProjColor, setNewProjColor] = useState<NoteColor>('sky');
  const [projBusy, setProjBusy] = useState(false);
  const [projError, setProjError] = useState<string | null>(null);

  // Inline note quick-edit
  const [editingNoteId, setEditingNoteId] = useState<string | null>(null);
  const [editMemo, setEditMemo] = useState('');
  const [editColor, setEditColor] = useState<NoteColor>('amber');
  const [editTags, setEditTags] = useState('');
  const [editSaving, setEditSaving] = useState(false);

  // Export feedback
  const [exportStatus, setExportStatus] = useState<'idle' | 'copying' | 'copied' | 'downloading'>(
    'idle'
  );

  const projectAnnotations = notes.activeProjectAnnotations;

  // Collect all tags used in active project
  const availableTags = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of projectAnnotations) {
      for (const tag of item.tags) {
        counts.set(tag, (counts.get(tag) || 0) + 1);
      }
    }
    return Array.from(counts.entries())
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .slice(0, 16);
  }, [projectAnnotations]);

  // Filtered annotations
  const filteredAnnotations = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return projectAnnotations.filter((item) => {
      if (colorFilter && item.color !== colorFilter) return false;
      if (tagFilter && !item.tags.includes(tagFilter)) return false;
      if (q) {
        const haystack = [
          item.target_title,
          item.memo,
          item.quote_text,
          item.law_path || '',
          item.file || '',
          item.case_id || '',
          ...item.tags,
        ]
          .join(' ')
          .toLowerCase();
        if (!haystack.includes(q)) return false;
      }
      return true;
    });
  }, [projectAnnotations, colorFilter, tagFilter, searchQuery]);

  const handleCreateProject = async (e: React.FormEvent) => {
    e.preventDefault();
    const name = newProjName.trim();
    if (!name || projBusy) return;
    setProjBusy(true);
    setProjError(null);
    try {
      await notes.createProject({
        name,
        description: newProjDesc.trim(),
        color: newProjColor,
      });
      setNewProjName('');
      setNewProjDesc('');
      setCreatingProject(false);
    } catch (err) {
      setProjError(err instanceof Error ? err.message : '案件の作成に失敗しました');
    } finally {
      setProjBusy(false);
    }
  };

  const handleDeleteActiveProject = async () => {
    if (!notes.activeProject || notes.activeProject.id === 'default' || projBusy) return;
    setProjBusy(true);
    setProjError(null);
    try {
      await notes.deleteProject(notes.activeProject.id);
    } catch (err) {
      setProjError(err instanceof Error ? err.message : '案件の削除に失敗しました');
    } finally {
      setProjBusy(false);
    }
  };

  const startEditNote = (item: AnnotationItem) => {
    setEditingNoteId(item.id);
    setEditMemo(item.memo);
    setEditColor(item.color);
    setEditTags(item.tags.join(', '));
  };

  const saveEditNote = async (itemId: string) => {
    if (editSaving) return;
    setEditSaving(true);
    try {
      const tags = Array.from(
        new Set(
          editTags
            .split(/[,、\s]+/)
            .map((t) => t.trim().replace(/^#/, ''))
            .filter(Boolean)
        )
      );
      await notes.updateAnnotation(itemId, {
        memo: editMemo.trim(),
        color: editColor,
        tags,
      });
      setEditingNoteId(null);
    } catch {
      // keep form open on error
    } finally {
      setEditSaving(false);
    }
  };

  const handleJumpNote = (item: AnnotationItem, openToSide = false) => {
    if (item.target_kind === 'case' && item.case_id) {
      onOpenArticle(
        {
          kind: 'case',
          caseId: item.case_id,
          caseTitle: item.target_title,
          highlightLine: item.line_no,
        },
        openToSide
      );
      return;
    }
    if (item.law_path && item.file) {
      onOpenArticle(
        {
          kind: 'article',
          lawPath: item.law_path,
          file: item.file,
          highlightLine: item.line_no,
          highlightPara: item.para_num ?? null,
          mode: 'code',
        },
        openToSide
      );
    }
  };

  const triggerDownload = (filename: string, content: string, mimeType: string) => {
    const blob = new Blob([content], { type: mimeType });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
  };

  const handleCopyMarkdown = async () => {
    if (!notes.activeProject) return;
    setExportStatus('copying');
    try {
      const res = await notes.exportProject(notes.activeProject.id, 'markdown');
      await navigator.clipboard.writeText(res.content);
      setExportStatus('copied');
      setTimeout(() => setExportStatus('idle'), 1800);
    } catch {
      setExportStatus('idle');
    }
  };

  const handleDownloadExport = async (format: 'markdown' | 'json') => {
    if (!notes.activeProject) return;
    setExportStatus('downloading');
    try {
      const res = await notes.exportProject(notes.activeProject.id, format);
      triggerDownload(
        res.filename,
        res.content,
        format === 'json' ? 'application/json;charset=utf-8' : 'text/markdown;charset=utf-8'
      );
    } catch {
      // ignore
    } finally {
      setExportStatus('idle');
    }
  };

  const canDeleteActiveProject =
    Boolean(notes.activeProject) && notes.activeProject?.id !== 'default';

  return (
    <div className="flex flex-col h-full min-h-0">
      {/* Project Header & Selector */}
      <div
        className="p-2.5 border-b space-y-2 shrink-0"
        style={{
          borderColor: 'var(--border-subtle)',
          backgroundColor: 'var(--bg-surface)',
        }}
      >
        <div className="flex items-center gap-1.5">
          <select
            value={notes.activeProjectId}
            onChange={(e) => {
              notes.setActiveProjectId(e.target.value);
              setTagFilter(null);
            }}
            aria-label="アクティブな案件を選択"
            className="flex-1 min-w-0 h-7 px-2 rounded-md border text-xs font-semibold outline-none cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-primary)',
            }}
          >
            {notes.projects.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name} ({p.note_count})
              </option>
            ))}
          </select>

          <button
            type="button"
            onClick={() => {
              setCreatingProject((v) => !v);
              setProjError(null);
            }}
            title="新規案件を作成"
            className="h-7 px-2 rounded-md border text-[11px] inline-flex items-center gap-1 shrink-0 cursor-pointer transition-colors"
            style={{
              backgroundColor: creatingProject ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
              borderColor: creatingProject
                ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                : 'var(--border-default)',
              color: creatingProject ? 'var(--accent-ref)' : 'var(--text-secondary)',
            }}
          >
            <FolderPlus className="w-3.5 h-3.5" />
            <span>新規</span>
          </button>

          {onOpenProjectManager && (
            <button
              type="button"
              onClick={onOpenProjectManager}
              title="プロジェクト管理モーダルを開く（編集・ピン・複製・アーカイブ）"
              className="h-7 w-7 rounded-md border flex items-center justify-center shrink-0 cursor-pointer transition-colors"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-secondary)',
              }}
            >
              <FolderKanban className="w-3.5 h-3.5" />
            </button>
          )}

          {canDeleteActiveProject && (
            <button
              type="button"
              onClick={handleDeleteActiveProject}
              disabled={projBusy}
              title={`案件「${notes.activeProject?.name}」を削除`}
              className="h-7 w-7 rounded-md border flex items-center justify-center shrink-0 cursor-pointer transition-colors"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-default)',
                color: 'var(--diff-del-text)',
              }}
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        {/* Active Project Description */}
        {notes.activeProject?.description && !creatingProject && (
          <div className="text-[10.5px] truncate" style={{ color: 'var(--text-muted)' }}>
            {notes.activeProject.description}
          </div>
        )}

        {/* Inline New Project Creator */}
        {creatingProject && (
          <form
            onSubmit={handleCreateProject}
            className="p-2 rounded-md border space-y-2"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
            }}
          >
            <div className="flex items-center justify-between text-[11px] font-semibold">
              <span style={{ color: 'var(--text-primary)' }}>+ 新規案件を作成</span>
              <button
                type="button"
                onClick={() => setCreatingProject(false)}
                className="p-0.5 cursor-pointer"
                style={{ color: 'var(--text-muted)' }}
              >
                <X className="w-3 h-3" />
              </button>
            </div>
            <input
              type="text"
              value={newProjName}
              onChange={(e) => setNewProjName(e.target.value)}
              placeholder="案件名（例: 就業規則改定2026）"
              autoFocus
              className="w-full h-7 px-2 rounded border text-xs outline-none"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            />
            <input
              type="text"
              value={newProjDesc}
              onChange={(e) => setNewProjDesc(e.target.value)}
              placeholder="メモ・概要（任意）"
              className="w-full h-7 px-2 rounded border text-[11px] outline-none"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            />
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-1.5">
                {NOTE_COLORS.map((swatch) => (
                  <button
                    key={swatch.id}
                    type="button"
                    onClick={() => setNewProjColor(swatch.id)}
                    title={swatch.label}
                    className="w-3.5 h-3.5 rounded-full cursor-pointer"
                    style={{
                      backgroundColor: swatch.color,
                      boxShadow:
                        newProjColor === swatch.id
                          ? `0 0 0 2px var(--bg-canvas), 0 0 0 3.5px ${swatch.color}`
                          : 'none',
                    }}
                  />
                ))}
              </div>
              <button
                type="submit"
                disabled={!newProjName.trim() || projBusy}
                className="h-6 px-2.5 rounded text-[11px] font-semibold cursor-pointer disabled:opacity-40"
                style={{
                  backgroundColor: 'var(--accent-primary)',
                  color: '#0d1117',
                }}
              >
                {projBusy ? '作成中…' : '作成'}
              </button>
            </div>
          </form>
        )}

        {projError && (
          <div className="text-[10.5px]" style={{ color: 'var(--diff-del-text)' }}>
            {projError}
          </div>
        )}

        {/* Export Action Bar */}
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={handleCopyMarkdown}
            disabled={!notes.activeProject || exportStatus === 'copying'}
            className="flex-1 h-6 px-1.5 rounded border text-[10.5px] inline-flex items-center justify-center gap-1 cursor-pointer transition-colors disabled:opacity-45"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor:
                exportStatus === 'copied'
                  ? 'color-mix(in srgb, var(--diff-add-text) 55%, transparent)'
                  : 'var(--border-default)',
              color:
                exportStatus === 'copied' ? 'var(--diff-add-text)' : 'var(--text-secondary)',
            }}
            title="この案件の全メモをMarkdown形式でクリップボードにコピー"
          >
            {exportStatus === 'copied' ? (
              <Check className="w-3 h-3 shrink-0" />
            ) : (
              <Copy className="w-3 h-3 shrink-0" />
            )}
            <span className="truncate">
              {exportStatus === 'copied' ? 'コピー済' : 'MDコピー'}
            </span>
          </button>

          <button
            type="button"
            onClick={() => handleDownloadExport('markdown')}
            disabled={!notes.activeProject || exportStatus === 'downloading'}
            className="h-6 px-2 rounded border text-[10.5px] inline-flex items-center gap-1 shrink-0 cursor-pointer transition-colors disabled:opacity-45"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
            title=".md ダウンロード"
          >
            <Download className="w-3 h-3" />
            <span>.md</span>
          </button>

          <button
            type="button"
            onClick={() => handleDownloadExport('json')}
            disabled={!notes.activeProject || exportStatus === 'downloading'}
            className="h-6 px-2 rounded border text-[10.5px] inline-flex items-center gap-1 shrink-0 cursor-pointer transition-colors disabled:opacity-45"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
            title="JSON出力"
          >
            <FileJson className="w-3 h-3" />
            <span>JSON</span>
          </button>
        </div>

        {/* Search + Color Filter Dots */}
        <div className="flex items-center gap-1.5">
          <div className="relative flex-1 min-w-0">
            <Search
              className="w-3.5 h-3.5 absolute left-2 top-1/2 -translate-y-1/2 pointer-events-none"
              style={{ color: 'var(--text-muted)' }}
            />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="メモ・条文・タグを絞込…"
              className="w-full h-7 pl-7 pr-6 rounded-md border text-xs outline-none"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            />
            {searchQuery && (
              <button
                type="button"
                onClick={() => setSearchQuery('')}
                className="absolute right-1.5 top-1/2 -translate-y-1/2 cursor-pointer"
                style={{ color: 'var(--text-muted)' }}
              >
                <X className="w-3 h-3" />
              </button>
            )}
          </div>
        </div>

        {/* Color Swatches Filter + Tag Chips */}
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setColorFilter(null)}
              className="px-1.5 py-0.5 rounded text-[10px] cursor-pointer"
              style={{
                backgroundColor: !colorFilter ? 'var(--bg-active)' : 'transparent',
                color: !colorFilter ? 'var(--text-primary)' : 'var(--text-muted)',
                fontWeight: !colorFilter ? 600 : 400,
              }}
            >
              全色
            </button>
            {NOTE_COLORS.map((swatch) => {
              const active = colorFilter === swatch.id;
              return (
                <button
                  key={swatch.id}
                  type="button"
                  onClick={() => setColorFilter(active ? null : swatch.id)}
                  title={`${swatch.label}で絞込`}
                  className="w-3.5 h-3.5 rounded-full transition-transform cursor-pointer"
                  style={{
                    backgroundColor: swatch.color,
                    opacity: colorFilter && !active ? 0.35 : 1,
                    transform: active ? 'scale(1.22)' : 'scale(1)',
                    boxShadow: active
                      ? `0 0 0 1.5px var(--bg-surface), 0 0 0 3px ${swatch.color}`
                      : 'none',
                  }}
                />
              );
            })}
          </div>
          <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
            {filteredAnnotations.length}/{projectAnnotations.length}件
          </span>
        </div>

        {availableTags.length > 0 && (
          <div className="flex flex-wrap gap-1 pt-0.5">
            {availableTags.map(([tag, count]) => {
              const active = tagFilter === tag;
              return (
                <button
                  key={tag}
                  type="button"
                  onClick={() => setTagFilter(active ? null : tag)}
                  className="px-1.5 py-0.5 rounded text-[10px] font-mono-ide inline-flex items-center gap-1 border cursor-pointer transition-colors"
                  style={{
                    backgroundColor: active ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
                    borderColor: active
                      ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                      : 'var(--border-subtle)',
                    color: active ? 'var(--accent-ref)' : 'var(--text-secondary)',
                  }}
                >
                  <Tag className="w-2.5 h-2.5" />
                  <span>{tag}</span>
                  <span className="opacity-65">{count}</span>
                </button>
              );
            })}
          </div>
        )}
      </div>

      {/* Annotations List */}
      <div className="flex-1 overflow-y-auto p-2 space-y-2">
        {notes.loading && notes.projects.length === 0 ? (
          <div
            className="py-10 flex items-center justify-center gap-2 text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            <Loader2 className="w-4 h-4 animate-spin" />
            <span>ノートを読み込み中…</span>
          </div>
        ) : filteredAnnotations.length === 0 ? (
          <div className="py-10 px-4 text-center space-y-2">
            <StickyNote
              className="w-7 h-7 mx-auto opacity-40"
              style={{ color: 'var(--note-amber)' }}
            />
            <div className="text-xs font-medium" style={{ color: 'var(--text-secondary)' }}>
              {projectAnnotations.length === 0
                ? 'この案件にはまだメモがありません'
                : '条件に一致するメモはありません'}
            </div>
            <p className="text-[11px] leading-relaxed" style={{ color: 'var(--text-muted)' }}>
              条文や判例本文の各行にマウスを合わせ、右端のマーカーボタンからハイライトとメモを追加できます。
            </p>
          </div>
        ) : (
          filteredAnnotations.map((item) => {
            const style = getNoteColorStyle(item.color);
            const isCase = item.target_kind === 'case';
            const isEditing = editingNoteId === item.id;

            return (
              <div
                key={item.id}
                className="group rounded-md border overflow-hidden transition-colors"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                  borderLeftWidth: '3px',
                  borderLeftColor: style.color,
                }}
              >
                {isEditing ? (
                  <div className="p-2.5 space-y-2">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[11px] font-semibold truncate">
                        {item.target_title}
                      </span>
                      <div className="flex items-center gap-1">
                        {NOTE_COLORS.map((swatch) => (
                          <button
                            key={swatch.id}
                            type="button"
                            onClick={() => setEditColor(swatch.id)}
                            className="w-3.5 h-3.5 rounded-full cursor-pointer"
                            style={{
                              backgroundColor: swatch.color,
                              boxShadow:
                                editColor === swatch.id
                                  ? `0 0 0 1.5px var(--bg-canvas), 0 0 0 3px ${swatch.color}`
                                  : 'none',
                            }}
                          />
                        ))}
                      </div>
                    </div>
                    <textarea
                      value={editMemo}
                      onChange={(e) => setEditMemo(e.target.value)}
                      rows={2}
                      className="w-full rounded border px-2 py-1 text-xs outline-none resize-y"
                      style={{
                        backgroundColor: 'var(--bg-input)',
                        borderColor: 'var(--border-default)',
                        color: 'var(--text-primary)',
                      }}
                    />
                    <input
                      type="text"
                      value={editTags}
                      onChange={(e) => setEditTags(e.target.value)}
                      placeholder="タグ（カンマ区切り）"
                      className="w-full h-6 px-2 rounded border text-[11px] outline-none"
                      style={{
                        backgroundColor: 'var(--bg-input)',
                        borderColor: 'var(--border-default)',
                        color: 'var(--text-primary)',
                      }}
                    />
                    <div className="flex items-center justify-end gap-1.5">
                      <button
                        type="button"
                        onClick={() => setEditingNoteId(null)}
                        className="h-6 px-2 rounded border text-[10.5px] cursor-pointer"
                        style={{
                          backgroundColor: 'var(--bg-surface)',
                          borderColor: 'var(--border-default)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        キャンセル
                      </button>
                      <button
                        type="button"
                        onClick={() => saveEditNote(item.id)}
                        disabled={editSaving}
                        className="h-6 px-2.5 rounded text-[10.5px] font-semibold cursor-pointer"
                        style={{
                          backgroundColor: getNoteColorStyle(editColor).color,
                          color: '#0d1117',
                        }}
                      >
                        {editSaving ? '保存中…' : '保存'}
                      </button>
                    </div>
                  </div>
                ) : (
                  <div className="p-2.5 space-y-1.5">
                    {/* Card Header */}
                    <div className="flex items-start justify-between gap-1.5">
                      <button
                        type="button"
                        onClick={() => handleJumpNote(item, false)}
                        className="flex-1 min-w-0 text-left flex items-center gap-1.5 cursor-pointer hover:underline"
                      >
                        {isCase ? (
                          <Landmark
                            className="w-3.5 h-3.5 shrink-0"
                            style={{ color: 'var(--accent-case)' }}
                          />
                        ) : (
                          <Scale
                            className="w-3.5 h-3.5 shrink-0"
                            style={{ color: style.color }}
                          />
                        )}
                        <span
                          className="text-xs font-semibold truncate"
                          style={{ color: 'var(--text-primary)' }}
                        >
                          {item.target_title}
                        </span>
                      </button>

                      <div className="flex items-center gap-0.5 shrink-0">
                        <span
                          className="font-mono-ide text-[9.5px] px-1 py-0.2 rounded"
                          style={{
                            backgroundColor: style.bg,
                            color: style.color,
                          }}
                        >
                          L{item.line_no}
                          {item.para_num ? ` §${item.para_num}` : ''}
                        </span>
                        <button
                          type="button"
                          onClick={() => handleJumpNote(item, true)}
                          title="右ペイン（分割）で開く"
                          className="p-1 rounded opacity-0 group-hover:opacity-100 hover:bg-white/10 cursor-pointer"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          <Columns2 className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => startEditNote(item)}
                          title="メモを編集"
                          className="p-1 rounded opacity-0 group-hover:opacity-100 hover:bg-white/10 cursor-pointer"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          <Pencil className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => notes.deleteAnnotation(item.id)}
                          title="メモを削除"
                          className="p-1 rounded opacity-0 group-hover:opacity-100 hover:bg-white/10 cursor-pointer"
                          style={{ color: 'var(--diff-del-text)' }}
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    </div>

                    {/* Quoted Excerpt */}
                    {item.quote_text && (
                      <button
                        type="button"
                        onClick={() => handleJumpNote(item, false)}
                        className="w-full text-left px-2 py-1 rounded text-[11px] line-clamp-2 cursor-pointer"
                        style={{
                          backgroundColor: style.bg,
                          color: 'var(--text-secondary)',
                        }}
                      >
                        {item.quote_text}
                      </button>
                    )}

                    {/* User Memo */}
                    {item.memo && (
                      <div
                        className="text-xs leading-relaxed whitespace-pre-wrap break-words"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {item.memo}
                      </div>
                    )}

                    {/* Tags */}
                    {item.tags.length > 0 && (
                      <div className="flex flex-wrap gap-1 pt-0.5">
                        {item.tags.map((tag) => (
                          <button
                            key={tag}
                            type="button"
                            onClick={() => setTagFilter(tagFilter === tag ? null : tag)}
                            className="px-1.5 py-0 rounded text-[10px] font-mono-ide cursor-pointer"
                            style={{
                              backgroundColor: 'var(--bg-hover)',
                              color: style.color,
                            }}
                          >
                            #{tag}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
