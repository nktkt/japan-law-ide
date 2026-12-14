import type { WorkspaceNotesController } from '../../hooks/useWorkspaceNotes';
import type {
  ArticleResponse,
  BilingualSubMode,
  CaseDetailResponse,
  EditorTab,
  NavLocation,
  ParenDisplayMode,
  RevisionEntry,
  UserPreferences,
} from '../../types/api';
import { EditorPane } from './EditorPane';

export interface PaneState {
  tabs: EditorTab[];
  activeTabId: string | null;
  history: NavLocation[];
  historyIndex: number;
}

interface EditorWorkspaceProps {
  leftPane: PaneState;
  rightPane: PaneState;
  splitMode: boolean;
  focusedPane: 'left' | 'right';
  onFocusPane: (pane: 'left' | 'right') => void;
  onSelectTab: (pane: 'left' | 'right', tabId: string) => void;
  onCloseTab: (pane: 'left' | 'right', tabId: string) => void;
  onUpdateTab: (pane: 'left' | 'right', tabId: string, patch: Partial<EditorTab>) => void;
  onGoBack: (pane: 'left' | 'right') => void;
  onGoForward: (pane: 'left' | 'right') => void;
  isBookmarked: (tab: EditorTab) => boolean;
  onToggleBookmark: (tab: EditorTab) => void;
  showBlame: boolean;
  onToggleBlame: () => void;
  parenMode: ParenDisplayMode;
  onChangeParenMode: (mode: ParenDisplayMode) => void;
  diffStyle: 'split' | 'unified';
  onChangeDiffStyle: (style: 'split' | 'unified') => void;
  notes?: WorkspaceNotesController;
  readerPrefs?: UserPreferences;
  onOpenArticle: (
    loc: NavLocation,
    fromPane: 'left' | 'right',
    target: 'current' | 'side'
  ) => void;
  onOpenMishikoSidebar: () => void;
  onOpenCaselawSidebar?: () => void;
  onArticleLoaded: (article: ArticleResponse, revisions: RevisionEntry[]) => void;
  onCaseLoaded?: (detail: CaseDetailResponse) => void;
  onCloseSplit: () => void;
  bilingualSubMode?: BilingualSubMode;
  bilingualSubModeSignal?: number;
  onAskAiTranslate?: () => void;
}

export function EditorWorkspace({
  leftPane,
  rightPane,
  splitMode,
  focusedPane,
  onFocusPane,
  onSelectTab,
  onCloseTab,
  onUpdateTab,
  onGoBack,
  onGoForward,
  isBookmarked,
  onToggleBookmark,
  showBlame,
  onToggleBlame,
  parenMode,
  onChangeParenMode,
  diffStyle,
  onChangeDiffStyle,
  notes,
  readerPrefs,
  onOpenArticle,
  onOpenMishikoSidebar,
  onOpenCaselawSidebar,
  onArticleLoaded,
  onCaseLoaded,
  onCloseSplit,
  bilingualSubMode,
  bilingualSubModeSignal,
  onAskAiTranslate,
}: EditorWorkspaceProps) {
  return (
    <main className="flex-1 flex min-w-0 min-h-0 h-full">
      <div className="flex-1 flex min-w-0 min-h-0">
        <EditorPane
          paneId="left"
          isFocused={focusedPane === 'left'}
          onFocus={() => onFocusPane('left')}
          tabs={leftPane.tabs}
          activeTabId={leftPane.activeTabId}
          canGoBack={leftPane.historyIndex > 0}
          canGoForward={leftPane.historyIndex < leftPane.history.length - 1}
          onGoBack={() => onGoBack('left')}
          onGoForward={() => onGoForward('left')}
          onSelectTab={(id) => onSelectTab('left', id)}
          onCloseTab={(id) => onCloseTab('left', id)}
          onUpdateTab={(id, patch) => onUpdateTab('left', id, patch)}
          isBookmarked={isBookmarked}
          onToggleBookmark={onToggleBookmark}
          showBlame={showBlame}
          onToggleBlame={onToggleBlame}
          parenMode={parenMode}
          onChangeParenMode={onChangeParenMode}
          diffStyle={diffStyle}
          onChangeDiffStyle={onChangeDiffStyle}
          notes={notes}
          readerPrefs={readerPrefs}
          onOpenArticle={(loc, target) => onOpenArticle(loc, 'left', target || 'current')}
          onOpenMishikoSidebar={onOpenMishikoSidebar}
          onOpenCaselawSidebar={onOpenCaselawSidebar}
          onArticleLoaded={onArticleLoaded}
          onCaseLoaded={onCaseLoaded}
          bilingualSubMode={bilingualSubMode}
          bilingualSubModeSignal={bilingualSubModeSignal}
          onAskAiTranslate={onAskAiTranslate}
        />
      </div>

      {splitMode && (
        <div
          className="flex-1 flex min-w-0 min-h-0 border-l"
          style={{ borderColor: 'var(--border-default)' }}
        >
          <EditorPane
            paneId="right"
            isFocused={focusedPane === 'right'}
            onFocus={() => onFocusPane('right')}
            tabs={rightPane.tabs}
            activeTabId={rightPane.activeTabId}
            canGoBack={rightPane.historyIndex > 0}
            canGoForward={rightPane.historyIndex < rightPane.history.length - 1}
            onGoBack={() => onGoBack('right')}
            onGoForward={() => onGoForward('right')}
            onSelectTab={(id) => onSelectTab('right', id)}
            onCloseTab={(id) => onCloseTab('right', id)}
            onUpdateTab={(id, patch) => onUpdateTab('right', id, patch)}
            isBookmarked={isBookmarked}
            onToggleBookmark={onToggleBookmark}
            showBlame={showBlame}
            onToggleBlame={onToggleBlame}
            parenMode={parenMode}
            onChangeParenMode={onChangeParenMode}
            diffStyle={diffStyle}
            onChangeDiffStyle={onChangeDiffStyle}
            notes={notes}
            readerPrefs={readerPrefs}
            onOpenArticle={(loc, target) => onOpenArticle(loc, 'right', target || 'current')}
            onOpenMishikoSidebar={onOpenMishikoSidebar}
            onOpenCaselawSidebar={onOpenCaselawSidebar}
            onArticleLoaded={onArticleLoaded}
            onCaseLoaded={onCaseLoaded}
            onCloseSplitPane={onCloseSplit}
            bilingualSubMode={bilingualSubMode}
            bilingualSubModeSignal={bilingualSubModeSignal}
            onAskAiTranslate={onAskAiTranslate}
          />
        </div>
      )}
    </main>
  );
}
