import {
  BarChart3,
  Bookmark,
  FolderTree,
  GitBranch,
  History,
  Landmark,
  Search,
  ShieldAlert,
  StickyNote,
} from 'lucide-react';
import type { ActivityTab, WorkbenchMode } from '../../types/api';
import { formatCompactCount } from '../../utils/caselaw';

interface ActivityBarProps {
  activeTab: ActivityTab;
  sidebarOpen: boolean;
  workbenchMode: WorkbenchMode;
  onSelectTab: (tab: ActivityTab) => void;
  onSelectWorkbench: (mode: Exclude<WorkbenchMode, 'editor'>) => void;
  mishikoCount: number;
  casesCount: number;
  caselawIndexing?: boolean;
  noteCount: number;
  bookmarkCount: number;
}

interface ActivityItemSpec {
  id: ActivityTab;
  label: string;
  shortcut?: string;
  icon: React.ComponentType<{ className?: string }>;
  badgeText?: string;
  badgeTone?: 'mishiko' | 'case' | 'note' | 'default';
  showDot?: boolean;
}

export function ActivityBar({
  activeTab,
  sidebarOpen,
  workbenchMode,
  onSelectTab,
  onSelectWorkbench,
  mishikoCount,
  casesCount,
  caselawIndexing,
  noteCount,
  bookmarkCount,
}: ActivityBarProps) {
  const primarySidebarItems: ActivityItemSpec[] = [
    {
      id: 'explorer',
      label: '法令エクスプローラー',
      icon: FolderTree,
    },
    {
      id: 'caselaw',
      label: '判例エクスプローラー',
      icon: Landmark,
      badgeText: casesCount > 0 ? formatCompactCount(casesCount) : undefined,
      badgeTone: 'case',
      showDot: casesCount === 0 && Boolean(caselawIndexing),
    },
    {
      id: 'search',
      label: '全文検索',
      shortcut: '⌘⇧F',
      icon: Search,
    },
    {
      id: 'mishiko',
      label: '施行予定 (mishiko)',
      icon: GitBranch,
      badgeText:
        mishikoCount > 0 ? (mishikoCount > 999 ? '999+' : String(mishikoCount)) : undefined,
      badgeTone: 'mishiko',
    },
    {
      id: 'notes',
      label: 'リサーチノート',
      icon: StickyNote,
      badgeText: noteCount > 0 ? (noteCount > 999 ? '999+' : String(noteCount)) : undefined,
      badgeTone: 'note',
    },
    {
      id: 'history',
      label: '検索・操作履歴',
      icon: History,
    },
  ];

  const workbenchItems: Array<{
    id: Exclude<WorkbenchMode, 'editor'>;
    label: string;
    icon: React.ComponentType<{ className?: string }>;
    accent: string;
  }> = [
    {
      id: 'compliance',
      label: '規約チェック（法改正インパクト）',
      icon: ShieldAlert,
      accent: 'var(--note-rose)',
    },
    {
      id: 'analytics',
      label: '分析ダッシュボード',
      icon: BarChart3,
      accent: 'var(--accent-primary)',
    },
  ];

  const bookmarkItem: ActivityItemSpec = {
    id: 'bookmarks',
    label: 'ブックマーク',
    icon: Bookmark,
    badgeText:
      bookmarkCount > 0 ? (bookmarkCount > 999 ? '999+' : String(bookmarkCount)) : undefined,
    badgeTone: 'default',
  };

  const renderSidebarButton = (item: ActivityItemSpec) => {
    const Icon = item.icon;
    const isActive = sidebarOpen && activeTab === item.id;
    const activeAccent =
      item.id === 'mishiko'
        ? 'var(--accent-mishiko)'
        : item.id === 'caselaw'
          ? 'var(--accent-case)'
          : item.id === 'notes'
            ? 'var(--note-amber)'
            : 'var(--accent-primary)';

    return (
      <button
        key={item.id}
        type="button"
        onClick={() => onSelectTab(item.id)}
        aria-label={item.label}
        title={item.shortcut ? `${item.label} (${item.shortcut})` : item.label}
        data-testid={`activity-tab-${item.id}`}
        className="relative w-10 h-8 rounded-md flex items-center justify-center transition-colors cursor-pointer shrink-0"
        style={{
          color: isActive
            ? item.id === 'mishiko'
              ? 'var(--accent-mishiko)'
              : item.id === 'caselaw'
                ? 'var(--accent-case)'
                : item.id === 'notes'
                  ? 'var(--note-amber)'
                  : 'var(--text-primary)'
            : 'var(--text-muted)',
          backgroundColor: isActive ? 'var(--bg-hover)' : 'transparent',
        }}
      >
        {isActive && (
          <span
            className="absolute left-0 top-1.5 bottom-1.5 w-[2.5px] rounded-r"
            style={{ backgroundColor: activeAccent }}
          />
        )}
        <Icon className="w-[18px] h-[18px]" />
        {item.badgeText !== undefined && (
          <span
            className="absolute -top-0.5 -right-0.5 min-w-[16px] h-4 px-1 rounded-full font-mono-ide text-[8.5px] font-semibold flex items-center justify-center leading-none"
            style={{
              backgroundColor:
                item.badgeTone === 'mishiko'
                  ? 'var(--accent-mishiko)'
                  : item.badgeTone === 'case'
                    ? 'var(--accent-case-bg)'
                    : item.badgeTone === 'note'
                      ? 'var(--note-amber)'
                      : 'var(--bg-active)',
              color:
                item.badgeTone === 'mishiko' || item.badgeTone === 'note'
                  ? '#0d1117'
                  : item.badgeTone === 'case'
                    ? 'var(--accent-case)'
                    : 'var(--text-primary)',
              border:
                item.badgeTone === 'mishiko' || item.badgeTone === 'note'
                  ? 'none'
                  : item.badgeTone === 'case'
                    ? '1px solid var(--accent-case-border)'
                    : '1px solid var(--border-default)',
            }}
          >
            {item.badgeText}
          </span>
        )}
        {item.showDot && (
          <span
            className="absolute top-1 right-1 w-2 h-2 rounded-full animate-pulse"
            style={{ backgroundColor: 'var(--accent-case)' }}
          />
        )}
      </button>
    );
  };

  return (
    <aside
      className="w-12 shrink-0 flex flex-col items-center py-1.5 gap-0.5 border-r select-none overflow-y-auto no-print"
      style={{
        backgroundColor: 'var(--bg-surface)',
        borderColor: 'var(--border-default)',
      }}
    >
      {/* Primary Sidebar Views */}
      {primarySidebarItems.map(renderSidebarButton)}

      {/* Subtle Divider before Workbenches */}
      <div
        className="w-6 h-px my-1 shrink-0"
        style={{ backgroundColor: 'var(--border-default)' }}
      />

      {/* Full-Center Analysis Workbenches */}
      {workbenchItems.map((wb) => {
        const Icon = wb.icon;
        const isActive = workbenchMode === wb.id;
        return (
          <button
            key={wb.id}
            type="button"
            onClick={() => onSelectWorkbench(wb.id)}
            aria-label={wb.label}
            title={wb.label}
            data-testid={`activity-workbench-${wb.id}`}
            className="relative w-10 h-8 rounded-md flex items-center justify-center transition-colors cursor-pointer shrink-0"
            style={{
              color: isActive ? wb.accent : 'var(--text-muted)',
              backgroundColor: isActive ? 'var(--bg-hover)' : 'transparent',
            }}
          >
            {isActive && (
              <span
                className="absolute left-0 top-1.5 bottom-1.5 w-[2.5px] rounded-r"
                style={{ backgroundColor: wb.accent }}
              />
            )}
            <Icon className="w-[18px] h-[18px]" />
          </button>
        );
      })}

      {/* Subtle Divider before Bookmarks */}
      <div
        className="w-6 h-px my-1 shrink-0"
        style={{ backgroundColor: 'var(--border-default)' }}
      />

      {renderSidebarButton(bookmarkItem)}
    </aside>
  );
}
