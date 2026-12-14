import { useEffect, useState } from 'react';
import {
  Archive,
  ArchiveRestore,
  Check,
  Copy,
  Download,
  FileJson,
  FolderKanban,
  FolderPlus,
  Loader2,
  MessageSquare,
  Pencil,
  Pin,
  PinOff,
  StickyNote,
  Trash2,
  X,
} from 'lucide-react';
import type { WorkspaceNotesController } from '../../hooks/useWorkspaceNotes';
import type { NoteColor, ProjectSummary } from '../../types/api';
import { getNoteColorStyle, NOTE_COLORS } from '../../utils/noteColors';

interface ProjectManagerModalProps {
  open: boolean;
  notes: WorkspaceNotesController;
  initialCreateOpen?: boolean;
  onClose: () => void;
  onProjectSelected?: (projectId: string) => void;
}

function triggerDownload(filename: string, content: string, mimeType: string) {
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

export function ProjectManagerModal({
  open,
  notes,
  initialCreateOpen = false,
  onClose,
  onProjectSelected,
}: ProjectManagerModalProps) {
  const [tab, setTab] = useState<'active' | 'archived'>('active');
  const [createOpen, setCreateOpen] = useState(initialCreateOpen);
  const [newName, setNewName] = useState('');
  const [newDesc, setNewDesc] = useState('');
  const [newColor, setNewColor] = useState<NoteColor>('sky');
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Inline edit state
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState('');
  const [editDesc, setEditDesc] = useState('');
  const [editColor, setEditColor] = useState<NoteColor>('sky');

  // Inline delete confirm state
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setCreateOpen(initialCreateOpen);
      setError(null);
      setEditingId(null);
      setConfirmDeleteId(null);
      notes.refresh();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, initialCreateOpen]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  if (!open) return null;

  const list = tab === 'active' ? notes.projects : notes.archivedProjects;

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = newName.trim();
    if (!trimmed || busyId) return;
    setBusyId('create');
    setError(null);
    try {
      const created = await notes.createProject({
        name: trimmed,
        description: newDesc.trim(),
        color: newColor,
      });
      setNewName('');
      setNewDesc('');
      setCreateOpen(false);
      setTab('active');
      onProjectSelected?.(created.id);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'プロジェクトの作成に失敗しました');
    } finally {
      setBusyId(null);
    }
  };

  const startEdit = (p: ProjectSummary) => {
    setEditingId(p.id);
    setEditName(p.name);
    setEditDesc(p.description || '');
    const validColor = NOTE_COLORS.some((c) => c.id === p.color)
      ? (p.color as NoteColor)
      : 'sky';
    setEditColor(validColor);
    setConfirmDeleteId(null);
  };

  const saveEdit = async (projectId: string) => {
    if (!editName.trim() || busyId) return;
    setBusyId(projectId);
    setError(null);
    try {
      await notes.updateProject(projectId, {
        name: editName.trim(),
        description: editDesc.trim(),
        color: editColor,
      });
      setEditingId(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : '更新に失敗しました');
    } finally {
      setBusyId(null);
    }
  };

  const handleSelectProject = (projectId: string) => {
    notes.setActiveProjectId(projectId);
    onProjectSelected?.(projectId);
    onClose();
  };

  const handlePin = async (p: ProjectSummary) => {
    if (busyId) return;
    setBusyId(p.id);
    setError(null);
    try {
      await notes.pinProject(p.id, !p.pinned);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'ピン留めの更新に失敗しました');
    } finally {
      setBusyId(null);
    }
  };

  const handleDuplicate = async (p: ProjectSummary) => {
    if (busyId) return;
    setBusyId(p.id);
    setError(null);
    try {
      await notes.duplicateProject(p.id, `${p.name} (コピー)`);
      setTab('active');
    } catch (err) {
      setError(err instanceof Error ? err.message : '複製に失敗しました');
    } finally {
      setBusyId(null);
    }
  };

  const handleArchiveToggle = async (p: ProjectSummary) => {
    if (busyId) return;
    setBusyId(p.id);
    setError(null);
    try {
      await notes.archiveProject(p.id, !p.archived);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'アーカイブ操作に失敗しました');
    } finally {
      setBusyId(null);
    }
  };

  const handleDelete = async (projectId: string) => {
    if (busyId) return;
    setBusyId(projectId);
    setError(null);
    try {
      await notes.deleteProject(projectId);
      setConfirmDeleteId(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : '削除に失敗しました');
    } finally {
      setBusyId(null);
    }
  };

  const handleExport = async (p: ProjectSummary, format: 'markdown' | 'json') => {
    if (busyId) return;
    setBusyId(p.id);
    try {
      const res = await notes.exportProject(p.id, format);
      triggerDownload(
        res.filename,
        res.content,
        format === 'json' ? 'application/json;charset=utf-8' : 'text/markdown;charset=utf-8'
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : 'エクスポートに失敗しました');
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
      style={{ backgroundColor: 'rgba(1, 4, 9, 0.62)', backdropFilter: 'blur(3px)' }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      data-testid="project-manager-modal"
    >
      <div
        className="w-full max-w-[680px] max-h-[86vh] rounded-xl border flex flex-col overflow-hidden"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderColor: 'var(--border-default)',
          boxShadow: 'var(--shadow-modal)',
        }}
      >
        {/* Header */}
        <div
          className="px-5 py-3.5 border-b flex items-center justify-between gap-3 shrink-0"
          style={{
            backgroundColor: 'var(--bg-elevated)',
            borderColor: 'var(--border-default)',
          }}
        >
          <div className="flex items-center gap-2.5">
            <FolderKanban className="w-4.5 h-4.5" style={{ color: 'var(--accent-primary)' }} />
            <div>
              <h2 className="text-sm font-bold tracking-tight">リサーチプロジェクト管理</h2>
              <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                案件ごとのメモ・ハイライト・AI チャット履歴を整理・アーカイブ・エクスポート
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setCreateOpen((v) => !v)}
              data-testid="pm-new-project-toggle"
              className="h-7 px-3 rounded-md text-xs font-semibold flex items-center gap-1.5 cursor-pointer"
              style={{
                backgroundColor: 'var(--accent-primary)',
                color: '#0d1117',
              }}
            >
              <FolderPlus className="w-3.5 h-3.5" />
              <span>新規プロジェクト</span>
            </button>
            <button
              type="button"
              onClick={onClose}
              className="p-1.5 rounded hover:opacity-80 cursor-pointer"
              style={{ color: 'var(--text-muted)' }}
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Tabs Bar */}
        <div
          className="px-5 pt-2 border-b flex items-center justify-between gap-3 shrink-0"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => setTab('active')}
              data-testid="pm-tab-active"
              className="px-3 py-2 text-xs font-semibold border-b-2 transition-colors cursor-pointer"
              style={{
                borderColor: tab === 'active' ? 'var(--accent-primary)' : 'transparent',
                color: tab === 'active' ? 'var(--text-primary)' : 'var(--text-muted)',
              }}
            >
              アクティブ ({notes.projects.length})
            </button>
            <button
              type="button"
              onClick={() => setTab('archived')}
              data-testid="pm-tab-archived"
              className="px-3 py-2 text-xs font-semibold border-b-2 transition-colors cursor-pointer"
              style={{
                borderColor: tab === 'archived' ? 'var(--accent-primary)' : 'transparent',
                color: tab === 'archived' ? 'var(--text-primary)' : 'var(--text-muted)',
              }}
            >
              アーカイブ済み ({notes.archivedProjects.length})
            </button>
          </div>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5 space-y-3.5">
          {error && (
            <div
              className="p-2.5 rounded-lg border text-xs"
              style={{
                backgroundColor: 'var(--diff-del-bg)',
                borderColor: 'color-mix(in srgb, var(--diff-del-text) 45%, transparent)',
                color: 'var(--diff-del-text)',
              }}
            >
              {error}
            </div>
          )}

          {/* Create New Project Form */}
          {createOpen && (
            <form
              onSubmit={handleCreate}
              className="p-4 rounded-xl border space-y-3"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'color-mix(in srgb, var(--accent-primary) 45%, transparent)',
              }}
              data-testid="pm-create-form"
            >
              <div className="flex items-center justify-between">
                <span className="text-xs font-bold flex items-center gap-1.5">
                  <FolderPlus className="w-3.5 h-3.5" style={{ color: 'var(--accent-primary)' }} />
                  <span>新しいプロジェクトを作成</span>
                </span>
                <button
                  type="button"
                  onClick={() => setCreateOpen(false)}
                  className="p-0.5 cursor-pointer"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                <input
                  type="text"
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  placeholder="プロジェクト名（例: 就業規則改定2026）"
                  autoFocus
                  data-testid="pm-new-name-input"
                  className="h-8 px-2.5 rounded-md border text-xs outline-none"
                  style={{
                    backgroundColor: 'var(--bg-input)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-primary)',
                  }}
                />
                <input
                  type="text"
                  value={newDesc}
                  onChange={(e) => setNewDesc(e.target.value)}
                  placeholder="説明・メモ（任意）"
                  className="h-8 px-2.5 rounded-md border text-xs outline-none"
                  style={{
                    backgroundColor: 'var(--bg-input)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-primary)',
                  }}
                />
              </div>

              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                    カラー:
                  </span>
                  {NOTE_COLORS.map((swatch) => (
                    <button
                      key={swatch.id}
                      type="button"
                      onClick={() => setNewColor(swatch.id)}
                      title={swatch.label}
                      className="w-4 h-4 rounded-full cursor-pointer transition-transform"
                      style={{
                        backgroundColor: swatch.color,
                        boxShadow:
                          newColor === swatch.id
                            ? `0 0 0 2px var(--bg-canvas), 0 0 0 3.5px ${swatch.color}`
                            : 'none',
                      }}
                    />
                  ))}
                </div>
                <button
                  type="submit"
                  disabled={!newName.trim() || busyId === 'create'}
                  data-testid="pm-create-submit-btn"
                  className="h-8 px-4 rounded-md text-xs font-semibold flex items-center gap-1.5 cursor-pointer disabled:opacity-45"
                  style={{
                    backgroundColor: 'var(--accent-primary)',
                    color: '#0d1117',
                  }}
                >
                  {busyId === 'create' && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                  <span>作成して切替</span>
                </button>
              </div>
            </form>
          )}

          {/* Project Cards */}
          {list.length === 0 ? (
            <div
              className="py-12 px-4 rounded-xl border text-center space-y-2"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <FolderKanban
                className="w-7 h-7 mx-auto opacity-40"
                style={{ color: 'var(--text-muted)' }}
              />
              <div className="text-xs font-medium" style={{ color: 'var(--text-secondary)' }}>
                {tab === 'archived'
                  ? 'アーカイブ済みのプロジェクトはありません'
                  : 'アクティブなプロジェクトがありません'}
              </div>
            </div>
          ) : (
            <div className="space-y-2.5">
              {list.map((p) => {
                const colorStyle = getNoteColorStyle(
                  NOTE_COLORS.some((c) => c.id === p.color) ? (p.color as NoteColor) : 'sky'
                );
                const isActive = p.id === notes.activeProjectId;
                const isEditing = editingId === p.id;
                const isConfirmDelete = confirmDeleteId === p.id;
                const isBusy = busyId === p.id;
                const isDefault = p.id === 'default';

                return (
                  <div
                    key={p.id}
                    className="rounded-xl border overflow-hidden transition-colors"
                    style={{
                      backgroundColor: 'var(--bg-canvas)',
                      borderColor: isActive ? colorStyle.border : 'var(--border-default)',
                      borderLeftWidth: '4px',
                      borderLeftColor: colorStyle.color,
                    }}
                  >
                    {isEditing ? (
                      <div className="p-3.5 space-y-2.5">
                        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                          <input
                            type="text"
                            value={editName}
                            onChange={(e) => setEditName(e.target.value)}
                            autoFocus
                            className="h-8 px-2.5 rounded border text-xs outline-none"
                            style={{
                              backgroundColor: 'var(--bg-input)',
                              borderColor: 'var(--border-default)',
                              color: 'var(--text-primary)',
                            }}
                          />
                          <input
                            type="text"
                            value={editDesc}
                            onChange={(e) => setEditDesc(e.target.value)}
                            placeholder="説明（任意）"
                            className="h-8 px-2.5 rounded border text-xs outline-none"
                            style={{
                              backgroundColor: 'var(--bg-input)',
                              borderColor: 'var(--border-default)',
                              color: 'var(--text-primary)',
                            }}
                          />
                        </div>
                        <div className="flex items-center justify-between gap-2">
                          <div className="flex items-center gap-1.5">
                            {NOTE_COLORS.map((swatch) => (
                              <button
                                key={swatch.id}
                                type="button"
                                onClick={() => setEditColor(swatch.id)}
                                className="w-4 h-4 rounded-full cursor-pointer"
                                style={{
                                  backgroundColor: swatch.color,
                                  boxShadow:
                                    editColor === swatch.id
                                      ? `0 0 0 2px var(--bg-canvas), 0 0 0 3.5px ${swatch.color}`
                                      : 'none',
                                }}
                              />
                            ))}
                          </div>
                          <div className="flex items-center gap-1.5">
                            <button
                              type="button"
                              onClick={() => setEditingId(null)}
                              className="h-7 px-2.5 rounded border text-xs cursor-pointer"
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
                              onClick={() => saveEdit(p.id)}
                              disabled={!editName.trim() || isBusy}
                              className="h-7 px-3 rounded text-xs font-semibold cursor-pointer disabled:opacity-50"
                              style={{
                                backgroundColor: colorStyle.color,
                                color: '#0d1117',
                              }}
                            >
                              保存
                            </button>
                          </div>
                        </div>
                      </div>
                    ) : (
                      <div className="p-3.5 space-y-2.5">
                        <div className="flex items-start justify-between gap-3">
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2 flex-wrap">
                              {p.pinned && (
                                <Pin
                                  className="w-3.5 h-3.5 shrink-0"
                                  style={{ color: colorStyle.color }}
                                />
                              )}
                              <span className="text-xs font-bold truncate">{p.name}</span>
                              {isActive && (
                                <span
                                  className="px-1.5 py-0.5 rounded text-[10px] font-semibold inline-flex items-center gap-1"
                                  style={{
                                    backgroundColor: colorStyle.bg,
                                    color: colorStyle.color,
                                  }}
                                >
                                  <Check className="w-2.5 h-2.5" />
                                  選択中
                                </span>
                              )}
                              {isDefault && (
                                <span
                                  className="px-1.5 py-0.5 rounded text-[9.5px] font-mono-ide"
                                  style={{
                                    backgroundColor: 'var(--bg-hover)',
                                    color: 'var(--text-muted)',
                                  }}
                                >
                                  デフォルト
                                </span>
                              )}
                            </div>
                            {p.description && (
                              <p
                                className="text-[11px] mt-1 leading-snug"
                                style={{ color: 'var(--text-muted)' }}
                              >
                                {p.description}
                              </p>
                            )}
                          </div>

                          {!p.archived && !isActive && (
                            <button
                              type="button"
                              onClick={() => handleSelectProject(p.id)}
                              className="h-7 px-2.5 rounded-md border text-[11px] font-semibold shrink-0 cursor-pointer transition-colors"
                              style={{
                                backgroundColor: colorStyle.bg,
                                borderColor: colorStyle.border,
                                color: colorStyle.color,
                              }}
                            >
                              切替
                            </button>
                          )}
                        </div>

                        {/* Stats & Action Buttons */}
                        <div
                          className="pt-2 border-t flex items-center justify-between gap-2 flex-wrap"
                          style={{ borderColor: 'var(--border-subtle)' }}
                        >
                          <div
                            className="flex items-center gap-3 text-[11px] font-mono-ide"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            <span className="inline-flex items-center gap-1">
                              <StickyNote className="w-3 h-3 opacity-75" />
                              メモ {p.note_count}件
                            </span>
                            <span className="inline-flex items-center gap-1">
                              <MessageSquare className="w-3 h-3 opacity-75" />
                              AIチャット {p.chat_count ?? 0}件
                            </span>
                          </div>

                          {isConfirmDelete ? (
                            <div className="flex items-center gap-1.5">
                              <span className="text-[10.5px]" style={{ color: 'var(--diff-del-text)' }}>
                                完全に削除しますか？
                              </span>
                              <button
                                type="button"
                                onClick={() => setConfirmDeleteId(null)}
                                className="h-6 px-2 rounded border text-[10.5px] cursor-pointer"
                                style={{
                                  borderColor: 'var(--border-default)',
                                  color: 'var(--text-secondary)',
                                }}
                              >
                                取消
                              </button>
                              <button
                                type="button"
                                onClick={() => handleDelete(p.id)}
                                disabled={isBusy}
                                className="h-6 px-2.5 rounded text-[10.5px] font-semibold cursor-pointer"
                                style={{
                                  backgroundColor: 'var(--diff-del-text)',
                                  color: '#ffffff',
                                }}
                              >
                                削除
                              </button>
                            </div>
                          ) : (
                            <div className="flex items-center gap-1">
                              <button
                                type="button"
                                onClick={() => handlePin(p)}
                                disabled={isBusy}
                                title={p.pinned ? 'ピン留め解除' : '上部にピン留め'}
                                className="p-1.5 rounded border cursor-pointer transition-colors"
                                style={{
                                  backgroundColor: p.pinned ? colorStyle.bg : 'var(--bg-surface)',
                                  borderColor: 'var(--border-subtle)',
                                  color: p.pinned ? colorStyle.color : 'var(--text-muted)',
                                }}
                              >
                                {p.pinned ? (
                                  <PinOff className="w-3.5 h-3.5" />
                                ) : (
                                  <Pin className="w-3.5 h-3.5" />
                                )}
                              </button>
                              <button
                                type="button"
                                onClick={() => startEdit(p)}
                                disabled={isBusy}
                                title="名前・説明・色を編集"
                                className="p-1.5 rounded border cursor-pointer"
                                style={{
                                  backgroundColor: 'var(--bg-surface)',
                                  borderColor: 'var(--border-subtle)',
                                  color: 'var(--text-secondary)',
                                }}
                              >
                                <Pencil className="w-3.5 h-3.5" />
                              </button>
                              <button
                                type="button"
                                onClick={() => handleDuplicate(p)}
                                disabled={isBusy}
                                title="このプロジェクトとメモを複製"
                                className="p-1.5 rounded border cursor-pointer"
                                style={{
                                  backgroundColor: 'var(--bg-surface)',
                                  borderColor: 'var(--border-subtle)',
                                  color: 'var(--text-secondary)',
                                }}
                              >
                                <Copy className="w-3.5 h-3.5" />
                              </button>
                              <button
                                type="button"
                                onClick={() => handleExport(p, 'markdown')}
                                disabled={isBusy}
                                title="Markdown (.md) でエクスポート"
                                className="p-1.5 rounded border cursor-pointer"
                                style={{
                                  backgroundColor: 'var(--bg-surface)',
                                  borderColor: 'var(--border-subtle)',
                                  color: 'var(--text-secondary)',
                                }}
                              >
                                <Download className="w-3.5 h-3.5" />
                              </button>
                              <button
                                type="button"
                                onClick={() => handleExport(p, 'json')}
                                disabled={isBusy}
                                title="JSON でエクスポート"
                                className="p-1.5 rounded border cursor-pointer"
                                style={{
                                  backgroundColor: 'var(--bg-surface)',
                                  borderColor: 'var(--border-subtle)',
                                  color: 'var(--text-secondary)',
                                }}
                              >
                                <FileJson className="w-3.5 h-3.5" />
                              </button>
                              {!isDefault && (
                                <button
                                  type="button"
                                  onClick={() => handleArchiveToggle(p)}
                                  disabled={isBusy}
                                  title={p.archived ? 'アーカイブから復元' : 'アーカイブに移動'}
                                  className="p-1.5 rounded border cursor-pointer"
                                  style={{
                                    backgroundColor: 'var(--bg-surface)',
                                    borderColor: 'var(--border-subtle)',
                                    color: 'var(--text-secondary)',
                                  }}
                                >
                                  {p.archived ? (
                                    <ArchiveRestore className="w-3.5 h-3.5" />
                                  ) : (
                                    <Archive className="w-3.5 h-3.5" />
                                  )}
                                </button>
                              )}
                              {!isDefault && (
                                <button
                                  type="button"
                                  onClick={() => setConfirmDeleteId(p.id)}
                                  disabled={isBusy}
                                  title="プロジェクトを削除"
                                  className="p-1.5 rounded border cursor-pointer"
                                  style={{
                                    backgroundColor: 'var(--bg-surface)',
                                    borderColor: 'var(--border-subtle)',
                                    color: 'var(--diff-del-text)',
                                  }}
                                >
                                  <Trash2 className="w-3.5 h-3.5" />
                                </button>
                              )}
                            </div>
                          )}
                        </div>
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Footer */}
        <div
          className="px-5 py-3 border-t flex items-center justify-between text-[11px] shrink-0"
          style={{
            backgroundColor: 'var(--bg-elevated)',
            borderColor: 'var(--border-default)',
            color: 'var(--text-muted)',
          }}
        >
          <span>デフォルトプロジェクト（「一般リサーチ」）は削除から保護されています</span>
          <button
            type="button"
            onClick={onClose}
            className="h-7 px-3.5 rounded-md border text-xs font-semibold cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-surface)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-primary)',
            }}
          >
            閉じる
          </button>
        </div>
      </div>
    </div>
  );
}
