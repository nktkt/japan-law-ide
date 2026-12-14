import { X } from 'lucide-react';
import type { WorkspaceNotesController } from '../../hooks/useWorkspaceNotes';
import type {
  ActivityTab,
  BookmarkItem,
  HealthResponse,
  LawSummary,
  LawTocResponse,
  NavLocation,
} from '../../types/api';
import { ActivityHistoryView } from './ActivityHistoryView';
import { BookmarksView } from './BookmarksView';
import { CaselawView, type CaselawLawFilter } from './CaselawView';
import { ExplorerView } from './ExplorerView';
import { MishikoView, type MishikoViewMode } from './MishikoView';
import { NotesView } from './NotesView';
import { SearchView } from './SearchView';

interface SidebarProps {
  width: number;
  activeTab: ActivityTab;
  activeLawPath: string | null;
  activeLawTitle: string | null;
  activeFile: string | null;
  activeCaseId: string | null;
  activeToc: LawTocResponse | null;
  activeTocLoading: boolean;
  bookmarks: BookmarkItem[];
  notes: WorkspaceNotesController;
  health: HealthResponse | null;
  caselawLawFilter: CaselawLawFilter | null;
  onClearCaselawLawFilter: () => void;
  searchFocusTrigger: number;
  externalSearchQuery?: string | null;
  externalSearchSignal?: number;
  historyRefreshSignal?: number;
  mishikoInitialMode: MishikoViewMode;
  mishikoTargetMonth: string | null;
  mishikoModeSignal: number;
  onClose: () => void;
  onSelectLaw: (law: LawSummary) => void;
  onOpenArticle: (loc: NavLocation, openToSide?: boolean) => void;
  onRemoveBookmark: (key: string) => void;
  onReRunSearch?: (query: string) => void;
  onOpenAiPanel?: () => void;
  onOpenProjectManager?: () => void;
}

const TITLES: Record<ActivityTab, string> = {
  explorer: 'エクスプローラー',
  caselaw: '判例エクスプローラー',
  search: '全文検索',
  mishiko: '施行予定（mishiko）',
  notes: 'リサーチノート',
  history: '検索・操作履歴',
  bookmarks: 'ブックマーク',
};

export function Sidebar({
  width,
  activeTab,
  activeLawPath,
  activeLawTitle,
  activeFile,
  activeCaseId,
  activeToc,
  activeTocLoading,
  bookmarks,
  notes,
  health,
  caselawLawFilter,
  onClearCaselawLawFilter,
  searchFocusTrigger,
  externalSearchQuery,
  externalSearchSignal,
  historyRefreshSignal,
  mishikoInitialMode,
  mishikoTargetMonth,
  mishikoModeSignal,
  onClose,
  onSelectLaw,
  onOpenArticle,
  onRemoveBookmark,
  onReRunSearch,
  onOpenAiPanel,
  onOpenProjectManager,
}: SidebarProps) {
  return (
    <section
      style={{
        width: `${width}px`,
        backgroundColor: 'var(--bg-surface)',
        borderColor: 'var(--border-default)',
      }}
      className="shrink-0 h-full flex flex-col border-r min-w-0"
    >
      {/* Sidebar Header */}
      <div
        className="h-9 px-3 flex items-center justify-between border-b shrink-0 select-none"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <span
          className="text-[11px] font-semibold uppercase tracking-wider"
          style={{ color: 'var(--text-secondary)' }}
        >
          {TITLES[activeTab]}
        </span>
        <button
          type="button"
          onClick={onClose}
          title="サイドバーを閉じる"
          className="p-1 rounded hover:opacity-80 cursor-pointer"
          style={{ color: 'var(--text-muted)' }}
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>

      {/* Active View */}
      <div className="flex-1 min-h-0">
        {activeTab === 'explorer' && (
          <ExplorerView
            activeLawPath={activeLawPath}
            activeFile={activeFile}
            activeToc={activeToc}
            activeTocLoading={activeTocLoading}
            onSelectLaw={onSelectLaw}
            onOpenArticle={(loc) => onOpenArticle(loc, false)}
          />
        )}
        {activeTab === 'caselaw' && (
          <CaselawView
            activeCaseId={activeCaseId}
            health={health}
            lawFilter={caselawLawFilter}
            onClearLawFilter={onClearCaselawLawFilter}
            onOpenLocation={onOpenArticle}
          />
        )}
        {activeTab === 'search' && (
          <SearchView
            activeLawPath={activeLawPath}
            activeLawTitle={activeLawTitle}
            focusTrigger={searchFocusTrigger}
            externalQuery={externalSearchQuery}
            externalQuerySignal={externalSearchSignal}
            onSelectLaw={onSelectLaw}
            onOpenArticle={onOpenArticle}
          />
        )}
        {activeTab === 'mishiko' && (
          <MishikoView
            initialMode={mishikoInitialMode}
            targetMonth={mishikoTargetMonth}
            modeSignal={mishikoModeSignal}
            onOpenArticle={(loc) => onOpenArticle(loc, false)}
          />
        )}
        {activeTab === 'notes' && (
          <NotesView
            notes={notes}
            onOpenArticle={onOpenArticle}
            onOpenProjectManager={onOpenProjectManager}
          />
        )}
        {activeTab === 'history' && (
          <ActivityHistoryView
            refreshSignal={historyRefreshSignal}
            onReRunSearch={(q) => onReRunSearch?.(q)}
            onOpenLocation={onOpenArticle}
            onOpenAiPanel={() => onOpenAiPanel?.()}
          />
        )}
        {activeTab === 'bookmarks' && (
          <BookmarksView
            bookmarks={bookmarks}
            onOpenArticle={onOpenArticle}
            onRemoveBookmark={onRemoveBookmark}
          />
        )}
      </div>
    </section>
  );
}
