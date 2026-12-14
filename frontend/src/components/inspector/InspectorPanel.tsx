import {
  GitCommitHorizontal,
  History,
  Landmark,
  Link2,
  List,
  Sparkles,
  X,
} from 'lucide-react';
import type {
  CaseDetailResponse,
  CaseInspectorTab,
  DiffSelection,
  EditorTab,
  HealthResponse,
  InspectorTab,
  LawTocResponse,
  NavLocation,
} from '../../types/api';
import { ArticleCasesTab } from './ArticleCasesTab';
import { BlameTab } from './BlameTab';
import { CaseInspectorTabs } from './CaseInspectorTabs';
import { HistoryTab } from './HistoryTab';
import { MishikoTab } from './MishikoTab';
import { SymbolsRefsTab } from './SymbolsRefsTab';

interface InspectorPanelProps {
  width: number;
  activeInspectorTab: InspectorTab;
  onSelectInspectorTab: (tab: InspectorTab) => void;
  activeCaseInspectorTab: CaseInspectorTab;
  onSelectCaseInspectorTab: (tab: CaseInspectorTab) => void;
  activeEditorTab: EditorTab | null;
  activeLawToc: LawTocResponse | null;
  activeCaseDetail: CaseDetailResponse | null;
  health: HealthResponse | null;
  onClose: () => void;
  onOpenArticle: (loc: NavLocation, openToSide?: boolean) => void;
  onOpenCaselawForLaw: (lawPath: string, lawTitle: string) => void;
  onOpenDiffInEditor: (sel: DiffSelection) => void;
  onTimeTravelToDate: (date: string) => void;
  onOpenMishikoDiffInEditor: () => void;
  onJumpToLine: (lineNo: number) => void;
}

export function InspectorPanel({
  width,
  activeInspectorTab,
  onSelectInspectorTab,
  activeCaseInspectorTab,
  onSelectCaseInspectorTab,
  activeEditorTab,
  activeLawToc,
  activeCaseDetail,
  health,
  onClose,
  onOpenArticle,
  onOpenCaselawForLaw,
  onOpenDiffInEditor,
  onTimeTravelToDate,
  onOpenMishikoDiffInEditor,
  onJumpToLine,
}: InspectorPanelProps) {
  const isCaseActive = activeEditorTab?.kind === 'case';

  const articleTabs: Array<{
    id: InspectorTab;
    label: string;
    title: string;
    icon: React.ComponentType<{ className?: string }>;
    dot?: boolean;
  }> = [
    { id: 'symbols', label: '参照', title: '参照・定義（Symbols & Refs）', icon: Link2 },
    { id: 'cases', label: '判例', title: 'この条文・法令を参照する判例', icon: Landmark },
    { id: 'history', label: '履歴', title: '改正履歴（Git History）', icon: History },
    {
      id: 'mishiko',
      label: '予定',
      title: '施行予定（mishiko）',
      icon: Sparkles,
      dot: Boolean(activeEditorTab?.hasMishiko),
    },
    { id: 'blame', label: 'Blame', title: '行ごとの改正根拠法令（Git Blame）', icon: GitCommitHorizontal },
  ];

  const caseTabs: Array<{
    id: CaseInspectorTab;
    label: string;
    title: string;
    icon: React.ComponentType<{ className?: string }>;
  }> = [
    { id: 'statutes', label: '参照条文', title: 'この判例が参照する条文一覧', icon: Link2 },
    { id: 'outline', label: '構成', title: '判決構成（目次）', icon: List },
    { id: 'related', label: '関連判例', title: '共通条文を参照する関連判例', icon: Landmark },
  ];

  return (
    <aside
      style={{
        width: `${width}px`,
        backgroundColor: 'var(--bg-surface)',
        borderColor: 'var(--border-default)',
      }}
      className="shrink-0 h-full flex flex-col border-l min-w-0"
    >
      {/* Inspector Tab Header — carefully sized so all 5 tabs + close fit cleanly inside 320px with ZERO clipping */}
      <div
        className="h-9 px-1 border-b flex items-center justify-between gap-0.5 shrink-0 select-none"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="flex items-center gap-0.5 min-w-0 overflow-x-auto">
          {isCaseActive
            ? caseTabs.map((t) => {
                const Icon = t.icon;
                const isActive = activeCaseInspectorTab === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    title={t.title}
                    onClick={() => onSelectCaseInspectorTab(t.id)}
                    className="px-2 py-1 rounded text-[11px] whitespace-nowrap flex items-center gap-1 transition-colors shrink-0 cursor-pointer"
                    style={{
                      backgroundColor: isActive ? 'var(--bg-active)' : 'transparent',
                      color: isActive ? 'var(--accent-case)' : 'var(--text-muted)',
                      fontWeight: isActive ? 600 : 400,
                    }}
                  >
                    <Icon className="w-3 h-3 shrink-0" />
                    <span>{t.label}</span>
                  </button>
                );
              })
            : articleTabs.map((t) => {
                const Icon = t.icon;
                const isActive = activeInspectorTab === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    title={t.title}
                    onClick={() => onSelectInspectorTab(t.id)}
                    className="px-1.5 py-1 rounded text-[10.5px] whitespace-nowrap flex items-center gap-[3px] transition-colors shrink-0 cursor-pointer"
                    style={{
                      backgroundColor: isActive ? 'var(--bg-active)' : 'transparent',
                      color: isActive
                        ? t.id === 'mishiko'
                          ? 'var(--accent-mishiko)'
                          : t.id === 'cases'
                            ? 'var(--accent-case)'
                            : 'var(--text-primary)'
                        : 'var(--text-muted)',
                      fontWeight: isActive ? 600 : 400,
                    }}
                  >
                    <Icon className="w-3 h-3 shrink-0" />
                    <span>{t.label}</span>
                    {t.dot && (
                      <span
                        className="w-1.5 h-1.5 rounded-full shrink-0"
                        style={{ backgroundColor: 'var(--accent-mishiko)' }}
                      />
                    )}
                  </button>
                );
              })}
        </div>

        <button
          type="button"
          onClick={onClose}
          title="インスペクタを閉じる"
          className="p-1 rounded hover:opacity-80 shrink-0 cursor-pointer"
          style={{ color: 'var(--text-muted)' }}
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>

      {/* Content */}
      <div className="flex-1 min-h-0">
        {!activeEditorTab ? (
          <div
            className="p-6 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            条文や判例を開くと、参照関係・関連判例・改正履歴・Blame 根拠法令がここに表示されます。
          </div>
        ) : isCaseActive ? (
          <CaseInspectorTabs
            caseId={activeEditorTab.caseId || ''}
            casePath={activeEditorTab.casePath}
            activeTab={activeCaseInspectorTab}
            cachedDetail={activeCaseDetail}
            onOpenLocation={onOpenArticle}
            onJumpToLine={onJumpToLine}
          />
        ) : activeInspectorTab === 'symbols' ? (
          <SymbolsRefsTab
            lawPath={activeEditorTab.lawPath}
            file={activeEditorTab.file}
            onOpenArticle={onOpenArticle}
          />
        ) : activeInspectorTab === 'cases' ? (
          <ArticleCasesTab
            lawPath={activeEditorTab.lawPath}
            lawTitle={activeEditorTab.lawTitle}
            file={activeEditorTab.file}
            health={health}
            onOpenLocation={onOpenArticle}
            onOpenCaselawForLaw={onOpenCaselawForLaw}
          />
        ) : activeInspectorTab === 'history' ? (
          <HistoryTab
            lawPath={activeEditorTab.lawPath}
            file={activeEditorTab.file}
            onOpenDiffInEditor={onOpenDiffInEditor}
            onTimeTravelToDate={onTimeTravelToDate}
          />
        ) : activeInspectorTab === 'mishiko' ? (
          <MishikoTab
            lawPath={activeEditorTab.lawPath}
            lawTitle={activeEditorTab.lawTitle}
            file={activeEditorTab.file}
            lawToc={activeLawToc}
            onOpenMishikoDiffInEditor={onOpenMishikoDiffInEditor}
            onOpenArticle={(loc) => onOpenArticle(loc, false)}
          />
        ) : (
          <BlameTab
            lawPath={activeEditorTab.lawPath}
            file={activeEditorTab.file}
            onInspectCommit={onOpenDiffInEditor}
            onJumpToLine={onJumpToLine}
          />
        )}
      </div>
    </aside>
  );
}
