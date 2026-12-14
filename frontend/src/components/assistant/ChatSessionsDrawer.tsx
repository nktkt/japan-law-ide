import { useState } from 'react';
import {
  Archive,
  ArchiveRestore,
  Check,
  Loader2,
  MessageSquare,
  Pencil,
  Pin,
  PinOff,
  Plus,
  Trash2,
  X,
} from 'lucide-react';
import type { ChatSessionSummary } from '../../types/api';

interface ChatSessionsDrawerProps {
  sessions: ChatSessionSummary[];
  loading: boolean;
  activeSessionId: string | null;
  activeProjectName?: string | null;
  filterByProject: boolean;
  onToggleFilterByProject: () => void;
  showArchived: boolean;
  onChangeShowArchived: (archived: boolean) => void;
  onSelectSession: (session: ChatSessionSummary) => void;
  onNewChat: () => void;
  onRenameSession: (sessionId: string, newTitle: string) => Promise<void>;
  onPinSession: (sessionId: string, pinned: boolean) => Promise<void>;
  onArchiveSession: (sessionId: string, archived: boolean) => Promise<void>;
  onDeleteSession: (sessionId: string) => Promise<void>;
}

function formatRelativeDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  const diffMs = Date.now() - d.getTime();
  const mins = Math.floor(diffMs / 60_000);
  if (mins < 1) return 'たった今';
  if (mins < 60) return `${mins}分前`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}時間前`;
  return `${d.getMonth() + 1}/${d.getDate()}`;
}

export function ChatSessionsDrawer({
  sessions,
  loading,
  activeSessionId,
  activeProjectName,
  filterByProject,
  onToggleFilterByProject,
  showArchived,
  onChangeShowArchived,
  onSelectSession,
  onNewChat,
  onRenameSession,
  onPinSession,
  onArchiveSession,
  onDeleteSession,
}: ChatSessionsDrawerProps) {
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  const [busyId, setBusyId] = useState<string | null>(null);

  const visibleSessions = sessions.filter((s) =>
    showArchived ? s.archived : !s.archived
  );
  const activeCount = sessions.filter((s) => !s.archived).length;
  const archivedCount = sessions.filter((s) => s.archived).length;

  const commitRename = async (id: string) => {
    const trimmed = renameDraft.trim();
    if (!trimmed) {
      setRenamingId(null);
      return;
    }
    setBusyId(id);
    try {
      await onRenameSession(id, trimmed);
      setRenamingId(null);
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div
      className="border-b shrink-0 flex flex-col max-h-[260px]"
      style={{
        backgroundColor: 'var(--bg-elevated)',
        borderColor: 'var(--border-default)',
      }}
      data-testid="ai-history-drawer"
    >
      {/* Controls Row */}
      <div
        className="px-2.5 py-2 border-b flex items-center justify-between gap-2 shrink-0"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div
          className="inline-flex items-center rounded border p-0.5 text-[10.5px]"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            borderColor: 'var(--border-default)',
          }}
        >
          <button
            type="button"
            onClick={() => onChangeShowArchived(false)}
            className="px-2 py-0.5 rounded cursor-pointer transition-colors"
            style={{
              backgroundColor: !showArchived ? 'var(--bg-active)' : 'transparent',
              color: !showArchived ? 'var(--text-primary)' : 'var(--text-muted)',
              fontWeight: !showArchived ? 600 : 400,
            }}
          >
            アクティブ ({activeCount})
          </button>
          <button
            type="button"
            onClick={() => onChangeShowArchived(true)}
            className="px-2 py-0.5 rounded cursor-pointer transition-colors"
            style={{
              backgroundColor: showArchived ? 'var(--bg-active)' : 'transparent',
              color: showArchived ? 'var(--text-primary)' : 'var(--text-muted)',
              fontWeight: showArchived ? 600 : 400,
            }}
          >
            アーカイブ ({archivedCount})
          </button>
        </div>

        <div className="flex items-center gap-1">
          {activeProjectName && (
            <button
              type="button"
              onClick={onToggleFilterByProject}
              title={
                filterByProject
                  ? `案件「${activeProjectName}」のみ表示中（クリックで全案件表示）`
                  : `全案件表示中（クリックで「${activeProjectName}」に絞込）`
              }
              className="h-6 px-1.5 rounded border text-[10px] truncate max-w-[100px] cursor-pointer"
              style={{
                backgroundColor: filterByProject ? 'var(--accent-ai-bg)' : 'var(--bg-canvas)',
                borderColor: filterByProject ? 'var(--accent-ai-border)' : 'var(--border-default)',
                color: filterByProject ? 'var(--accent-ai)' : 'var(--text-muted)',
              }}
            >
              {filterByProject ? activeProjectName : '全案件'}
            </button>
          )}
          <button
            type="button"
            onClick={onNewChat}
            className="h-6 px-2 rounded text-[10.5px] font-semibold flex items-center gap-1 cursor-pointer shrink-0"
            style={{
              backgroundColor: 'var(--accent-ai)',
              color: '#ffffff',
            }}
          >
            <Plus className="w-3 h-3" />
            <span>新規</span>
          </button>
        </div>
      </div>

      {/* Session List */}
      <div className="flex-1 overflow-y-auto p-1.5 space-y-1">
        {loading && sessions.length === 0 ? (
          <div
            className="py-5 flex items-center justify-center gap-1.5 text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            <Loader2 className="w-3.5 h-3.5 animate-spin" />
            <span>チャット履歴を読み込み中…</span>
          </div>
        ) : visibleSessions.length === 0 ? (
          <div className="py-5 text-center text-[11px]" style={{ color: 'var(--text-muted)' }}>
            {showArchived
              ? 'アーカイブ済みのチャットはありません'
              : '保存されたチャット履歴はまだありません'}
          </div>
        ) : (
          visibleSessions.map((sess) => {
            const isActive = sess.id === activeSessionId;
            const isRenaming = renamingId === sess.id;
            const isBusy = busyId === sess.id;

            return (
              <div
                key={sess.id}
                className="group rounded-md border px-2 py-1.5 transition-colors cursor-pointer"
                style={{
                  backgroundColor: isActive ? 'var(--accent-ai-bg)' : 'var(--bg-canvas)',
                  borderColor: isActive ? 'var(--accent-ai-border)' : 'var(--border-subtle)',
                }}
                onClick={() => {
                  if (!isRenaming) onSelectSession(sess);
                }}
              >
                {isRenaming ? (
                  <div
                    className="flex items-center gap-1"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <input
                      type="text"
                      value={renameDraft}
                      onChange={(e) => setRenameDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') commitRename(sess.id);
                        if (e.key === 'Escape') setRenamingId(null);
                      }}
                      autoFocus
                      className="flex-1 min-w-0 h-6 px-1.5 rounded border text-[11px] outline-none"
                      style={{
                        backgroundColor: 'var(--bg-input)',
                        borderColor: 'var(--accent-ai)',
                        color: 'var(--text-primary)',
                      }}
                    />
                    <button
                      type="button"
                      onClick={() => commitRename(sess.id)}
                      disabled={isBusy}
                      className="p-1 rounded cursor-pointer"
                      style={{ color: 'var(--diff-add-text)' }}
                    >
                      <Check className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      onClick={() => setRenamingId(null)}
                      className="p-1 rounded cursor-pointer"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </div>
                ) : (
                  <div className="flex items-start justify-between gap-1.5">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1">
                        {sess.pinned && (
                          <Pin
                            className="w-2.5 h-2.5 shrink-0"
                            style={{ color: 'var(--accent-ai)' }}
                          />
                        )}
                        <MessageSquare
                          className="w-3 h-3 shrink-0 opacity-70"
                          style={{
                            color: isActive ? 'var(--accent-ai)' : 'var(--text-muted)',
                          }}
                        />
                        <span
                          className="text-[11.5px] font-medium truncate"
                          style={{ color: 'var(--text-primary)' }}
                          title={sess.title}
                        >
                          {sess.title}
                        </span>
                      </div>
                      <div
                        className="flex items-center gap-1.5 mt-0.5 text-[10px] font-mono-ide min-w-0"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        <span className="shrink-0 whitespace-nowrap">{sess.message_count}件</span>
                        <span className="shrink-0 whitespace-nowrap">·</span>
                        <span className="shrink-0 whitespace-nowrap">
                          {formatRelativeDate(sess.updated_at)}
                        </span>
                        {sess.last_message_preview && (
                          <span className="min-w-0 flex-1 truncate opacity-75">
                            {sess.last_message_preview}
                          </span>
                        )}
                      </div>
                    </div>

                    {/* Hover Actions */}
                    <div
                      className="flex items-center gap-0.5 shrink-0 opacity-0 group-hover:opacity-100 transition-opacity"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <button
                        type="button"
                        onClick={() => onPinSession(sess.id, !sess.pinned)}
                        title={sess.pinned ? 'ピン留め解除' : 'ピン留め'}
                        className="p-1 rounded hover:bg-white/10 cursor-pointer"
                        style={{ color: sess.pinned ? 'var(--accent-ai)' : 'var(--text-muted)' }}
                      >
                        {sess.pinned ? (
                          <PinOff className="w-3 h-3" />
                        ) : (
                          <Pin className="w-3 h-3" />
                        )}
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setRenamingId(sess.id);
                          setRenameDraft(sess.title);
                        }}
                        title="名前を変更"
                        className="p-1 rounded hover:bg-white/10 cursor-pointer"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        <Pencil className="w-3 h-3" />
                      </button>
                      <button
                        type="button"
                        onClick={() => onArchiveSession(sess.id, !sess.archived)}
                        title={sess.archived ? 'アーカイブから復元' : 'アーカイブ'}
                        className="p-1 rounded hover:bg-white/10 cursor-pointer"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {sess.archived ? (
                          <ArchiveRestore className="w-3 h-3" />
                        ) : (
                          <Archive className="w-3 h-3" />
                        )}
                      </button>
                      <button
                        type="button"
                        onClick={() => onDeleteSession(sess.id)}
                        title="削除"
                        className="p-1 rounded hover:bg-white/10 cursor-pointer"
                        style={{ color: 'var(--diff-del-text)' }}
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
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
