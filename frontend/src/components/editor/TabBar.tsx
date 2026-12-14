import {
  ArrowLeft,
  ArrowRight,
  Clock,
  FileText,
  Landmark,
  Star,
  X,
} from 'lucide-react';
import type { EditorTab } from '../../types/api';
import { formatCaseTabLabel } from '../../utils/caselaw';
import { formatArticleLabel } from '../../utils/format';

interface TabBarProps {
  tabs: EditorTab[];
  activeTabId: string | null;
  isFocusedPane: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  onGoBack: () => void;
  onGoForward: () => void;
  onSelectTab: (tabId: string) => void;
  onCloseTab: (tabId: string) => void;
  isActiveBookmarked: boolean;
  onToggleBookmark: () => void;
  onCloseSplitPane?: () => void;
}

export function TabBar({
  tabs,
  activeTabId,
  isFocusedPane,
  canGoBack,
  canGoForward,
  onGoBack,
  onGoForward,
  onSelectTab,
  onCloseTab,
  isActiveBookmarked,
  onToggleBookmark,
  onCloseSplitPane,
}: TabBarProps) {
  return (
    <div
      className="h-9 shrink-0 flex items-center border-b select-none"
      style={{
        backgroundColor: 'var(--bg-surface)',
        borderColor: 'var(--border-default)',
      }}
    >
      {/* Back / Forward Navigation */}
      <div
        className="flex items-center px-1.5 gap-0.5 border-r h-full shrink-0"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <button
          onClick={onGoBack}
          disabled={!canGoBack}
          title="戻る (Alt+←)"
          className="p-1 rounded transition-colors disabled:opacity-30 cursor-pointer disabled:cursor-default"
          style={{ color: 'var(--text-secondary)' }}
        >
          <ArrowLeft className="w-3.5 h-3.5" />
        </button>
        <button
          onClick={onGoForward}
          disabled={!canGoForward}
          title="進む (Alt+→)"
          className="p-1 rounded transition-colors disabled:opacity-30 cursor-pointer disabled:cursor-default"
          style={{ color: 'var(--text-secondary)' }}
        >
          <ArrowRight className="w-3.5 h-3.5" />
        </button>
      </div>

      {/* Scrollable Tabs */}
      <div className="flex-1 flex items-center h-full overflow-x-auto min-w-0">
        {tabs.map((tab) => {
          const isActive = tab.id === activeTabId;
          const isCase = tab.kind === 'case';
          const label = isCase ? formatCaseTabLabel(tab) : formatArticleLabel(tab.articleNum, tab.file);
          const fullTitle = isCase
            ? `${tab.court || '判例'} ${tab.decisionDate || ''} ${tab.caseNo || ''} ${tab.caseTitle || ''}`.trim()
            : `${tab.lawTitle} ${label}${tab.caption ? ` ${tab.caption}` : ''}`;

          return (
            <div
              key={tab.id}
              onClick={() => onSelectTab(tab.id)}
              onMouseDown={(e) => {
                // Middle click closes tab
                if (e.button === 1) {
                  e.preventDefault();
                  onCloseTab(tab.id);
                }
              }}
              className="group relative h-full px-3 flex items-center gap-1.5 border-r shrink-0 max-w-[230px] cursor-pointer transition-colors"
              style={{
                backgroundColor: isActive ? 'var(--bg-canvas)' : 'transparent',
                borderColor: 'var(--border-subtle)',
                color: isActive ? 'var(--text-primary)' : 'var(--text-muted)',
              }}
              title={fullTitle}
            >
              {isActive && (
                <span
                  className="absolute top-0 left-0 right-0 h-[2px]"
                  style={{
                    backgroundColor: isFocusedPane
                      ? isCase
                        ? 'var(--accent-case)'
                        : tab.mode === 'mishiko'
                          ? 'var(--accent-mishiko)'
                          : tab.mode === 'graph'
                            ? 'var(--accent-junyo)'
                            : tab.asOfDate
                              ? 'var(--accent-timetravel)'
                              : 'var(--accent-primary)'
                      : 'var(--border-strong)',
                  }}
                />
              )}

              {isCase ? (
                <Landmark
                  className="w-3.5 h-3.5 shrink-0"
                  style={{
                    color: isActive ? 'var(--accent-case)' : 'var(--text-muted)',
                  }}
                />
              ) : (
                <FileText
                  className="w-3.5 h-3.5 shrink-0"
                  style={{
                    color:
                      tab.mode === 'mishiko'
                        ? 'var(--accent-mishiko)'
                        : isActive
                          ? 'var(--accent-ref)'
                          : 'var(--text-muted)',
                  }}
                />
              )}

              <span className="text-xs font-medium truncate">
                {isCase ? label : `${tab.lawTitle} ${label}`}
              </span>

              {!isCase && tab.asOfDate && (
                <Clock
                  className="w-3 h-3 shrink-0"
                  style={{ color: 'var(--accent-timetravel)' }}
                />
              )}

              {!isCase && tab.hasMishiko && (
                <span
                  className="w-1.5 h-1.5 rounded-full shrink-0"
                  style={{ backgroundColor: 'var(--accent-mishiko)' }}
                  title="施行予定あり"
                />
              )}

              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onCloseTab(tab.id);
                }}
                title="タブを閉じる"
                className="ml-0.5 p-0.5 rounded opacity-0 group-hover:opacity-100 hover:bg-white/10 transition-opacity cursor-pointer"
                style={{
                  opacity: isActive ? 0.7 : undefined,
                  color: 'var(--text-muted)',
                }}
              >
                <X className="w-3 h-3" />
              </button>
            </div>
          );
        })}
      </div>

      {/* Right actions: Bookmark + optional Close Split */}
      <div
        className="flex items-center gap-1 px-2 border-l h-full shrink-0"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        {activeTabId && (
          <button
            onClick={onToggleBookmark}
            title={isActiveBookmarked ? 'ブックマーク解除' : 'ブックマークに追加'}
            className="p-1 rounded transition-colors cursor-pointer"
            style={{
              color: isActiveBookmarked ? 'var(--accent-def)' : 'var(--text-muted)',
            }}
          >
            <Star
              className="w-3.5 h-3.5"
              fill={isActiveBookmarked ? 'currentColor' : 'none'}
            />
          </button>
        )}

        {onCloseSplitPane && (
          <button
            onClick={onCloseSplitPane}
            title="右ペインを閉じる"
            className="p-1 rounded transition-colors cursor-pointer"
            style={{ color: 'var(--text-muted)' }}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        )}
      </div>
    </div>
  );
}
