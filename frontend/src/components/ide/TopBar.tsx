import { useState } from 'react';
import {
  Check,
  ChevronDown,
  Clock,
  Columns2,
  FolderKanban,
  FolderPlus,
  Keyboard,
  Moon,
  PanelLeft,
  PanelRight,
  Pin,
  Search,
  ShieldCheck,
  Sparkles,
  Sun,
  User,
  X,
} from 'lucide-react';
import type {
  AuthUserInfo,
  LayoutPreset,
  NoteColor,
  ProjectSummary,
  ThemeMode,
  UserPreferences,
} from '../../types/api';
import { getNoteColorStyle, NOTE_COLORS } from '../../utils/noteColors';
import { LawIdeLogo } from './LawIdeLogo';
import { ReaderSettingsPopover } from './ReaderSettingsPopover';

interface TopBarProps {
  theme: ThemeMode;
  onToggleTheme: () => void;
  sidebarOpen: boolean;
  onToggleSidebar: () => void;
  inspectorOpen: boolean;
  onToggleInspector: () => void;
  aiOpen: boolean;
  onToggleAi: () => void;
  splitMode: boolean;
  onToggleSplit: () => void;
  onOpenCommandPalette: () => void;
  activeAsOfDate: string | null;
  onClearAsOfDate: () => void;
  totalLaws: number | null;
  totalCases?: number | null;
  // Wave 5: Reader UX Preferences
  preferences: UserPreferences;
  onUpdatePreferences: (patch: Partial<UserPreferences>) => void;
  onApplyLayoutPreset: (preset: LayoutPreset) => void;
  onResetPreferences: () => void;
  // Wave 5: Project Pill & Manager
  projects: ProjectSummary[];
  activeProject: ProjectSummary | null;
  onSelectProject: (projectId: string) => void;
  onOpenProjectManager: (createNew?: boolean) => void;
  // Wave 5: Auth & Shortcuts
  authUser: AuthUserInfo | null;
  authEnabled: boolean;
  onOpenSecuritySettings: () => void;
  onOpenShortcuts: () => void;
}

export function TopBar({
  theme,
  onToggleTheme,
  sidebarOpen,
  onToggleSidebar,
  inspectorOpen,
  onToggleInspector,
  aiOpen,
  onToggleAi,
  splitMode,
  onToggleSplit,
  onOpenCommandPalette,
  activeAsOfDate,
  onClearAsOfDate,
  totalLaws,
  totalCases,
  preferences,
  onUpdatePreferences,
  onApplyLayoutPreset,
  onResetPreferences,
  projects,
  activeProject,
  onSelectProject,
  onOpenProjectManager,
  authUser,
  authEnabled,
  onOpenSecuritySettings,
  onOpenShortcuts,
}: TopBarProps) {
  const [readerOpen, setReaderOpen] = useState(false);
  const [projectMenuOpen, setProjectMenuOpen] = useState(false);

  const activeColorStyle = getNoteColorStyle(
    activeProject && NOTE_COLORS.some((c) => c.id === activeProject.color)
      ? (activeProject.color as NoteColor)
      : 'sky'
  );

  const hasCustomReaderUx =
    preferences.font_size !== 15 ||
    preferences.font_family !== 'sans' ||
    preferences.okurigana_mode !== 'original' ||
    preferences.line_height !== 'normal' ||
    preferences.max_width !== 'comfortable';

  return (
    <header
      className="h-11 shrink-0 flex items-center justify-between px-2.5 gap-2 select-none border-b no-print"
      style={{
        backgroundColor: 'var(--bg-surface)',
        borderColor: 'var(--border-default)',
      }}
    >
      {/* Left: Sidebar toggle + Logo + Active Project Pill */}
      <div className="flex items-center gap-2 shrink-0 min-w-0">
        <button
          type="button"
          onClick={onToggleSidebar}
          title="サイドバー切替 (⌘B)"
          className="p-1.5 rounded-md transition-colors cursor-pointer shrink-0"
          style={{
            color: sidebarOpen ? 'var(--text-primary)' : 'var(--text-muted)',
            backgroundColor: sidebarOpen ? 'var(--bg-hover)' : 'transparent',
          }}
        >
          <PanelLeft className="w-4 h-4" />
        </button>

        <div className="flex items-center gap-2 shrink-0">
          <div
            className="w-6 h-6 rounded-md overflow-hidden border shrink-0 shadow-xs"
            style={{ borderColor: 'var(--border-default)' }}
          >
            <LawIdeLogo className="w-full h-full block" />
          </div>
          <div className="flex items-baseline gap-1.5">
            <span
              className="text-[13px] font-semibold tracking-tight whitespace-nowrap"
              style={{ color: 'var(--text-primary)' }}
            >
              法令 IDE
            </span>
          </div>
        </div>

        {/* Active Project Quick-Switch Pill */}
        <div className="relative shrink-0 ml-1">
          <button
            type="button"
            onClick={() => {
              setProjectMenuOpen((v) => !v);
              setReaderOpen(false);
            }}
            data-testid="topbar-project-pill"
            title="アクティブなリサーチプロジェクトを切替・管理"
            className="h-7 px-2 rounded-md border flex items-center gap-1.5 text-xs transition-colors cursor-pointer max-w-[170px]"
            style={{
              backgroundColor: projectMenuOpen ? 'var(--bg-active)' : 'var(--bg-canvas)',
              borderColor: projectMenuOpen ? activeColorStyle.border : 'var(--border-default)',
              color: 'var(--text-primary)',
            }}
          >
            <span
              className="w-2 h-2 rounded-full shrink-0"
              style={{ backgroundColor: activeColorStyle.color }}
            />
            <span className="truncate font-medium">
              {activeProject?.name || '一般リサーチ'}
            </span>
            <ChevronDown className="w-3 h-3 shrink-0 opacity-70" />
          </button>

          {projectMenuOpen && (
            <>
              <div
                className="fixed inset-0 z-40"
                onClick={() => setProjectMenuOpen(false)}
              />
              <div
                className="absolute left-0 mt-1.5 w-64 rounded-xl border p-1.5 z-50 space-y-1"
                style={{
                  backgroundColor: 'var(--bg-elevated)',
                  borderColor: 'var(--border-default)',
                  boxShadow: 'var(--shadow-popover)',
                }}
                data-testid="topbar-project-dropdown"
              >
                <div
                  className="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider"
                  style={{ color: 'var(--text-muted)' }}
                >
                  プロジェクト切替
                </div>
                <div className="max-h-56 overflow-y-auto space-y-0.5">
                  {projects.map((p) => {
                    const pColor = getNoteColorStyle(
                      NOTE_COLORS.some((c) => c.id === p.color) ? (p.color as NoteColor) : 'sky'
                    );
                    const isCurrent = p.id === activeProject?.id;
                    return (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() => {
                          onSelectProject(p.id);
                          setProjectMenuOpen(false);
                        }}
                        className="w-full text-left px-2 py-1.5 rounded-md flex items-center justify-between gap-2 text-xs cursor-pointer transition-colors hover:bg-white/5"
                        style={{
                          backgroundColor: isCurrent ? pColor.bg : 'transparent',
                          color: isCurrent ? 'var(--text-primary)' : 'var(--text-secondary)',
                        }}
                      >
                        <span className="flex items-center gap-1.5 min-w-0">
                          <span
                            className="w-2 h-2 rounded-full shrink-0"
                            style={{ backgroundColor: pColor.color }}
                          />
                          {p.pinned && (
                            <Pin className="w-2.5 h-2.5 shrink-0" style={{ color: pColor.color }} />
                          )}
                          <span className="truncate font-medium">{p.name}</span>
                        </span>
                        <span className="flex items-center gap-1.5 shrink-0 font-mono-ide text-[10px] opacity-75">
                          <span>{p.note_count}</span>
                          {isCurrent && (
                            <Check className="w-3 h-3" style={{ color: pColor.color }} />
                          )}
                        </span>
                      </button>
                    );
                  })}
                </div>

                <div
                  className="pt-1 mt-1 border-t space-y-0.5"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  <button
                    type="button"
                    onClick={() => {
                      setProjectMenuOpen(false);
                      onOpenProjectManager(true);
                    }}
                    className="w-full text-left px-2 py-1.5 rounded-md flex items-center gap-2 text-xs cursor-pointer hover:bg-white/5"
                    style={{ color: 'var(--accent-primary)' }}
                  >
                    <FolderPlus className="w-3.5 h-3.5" />
                    <span className="font-medium">新規プロジェクトを作成…</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setProjectMenuOpen(false);
                      onOpenProjectManager(false);
                    }}
                    data-testid="topbar-open-project-manager"
                    className="w-full text-left px-2 py-1.5 rounded-md flex items-center gap-2 text-xs cursor-pointer hover:bg-white/5"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    <FolderKanban className="w-3.5 h-3.5" />
                    <span>プロジェクト管理を開く…</span>
                  </button>
                </div>
              </div>
            </>
          )}
        </div>
      </div>

      {/* Center: Command Palette Trigger */}
      <div className="flex-1 max-w-md mx-2 flex items-center justify-center gap-2 min-w-[140px]">
        <button
          type="button"
          onClick={onOpenCommandPalette}
          className="w-full h-7 px-2.5 rounded-md border flex items-center justify-between gap-2 text-xs transition-colors cursor-pointer group min-w-0"
          style={{
            backgroundColor: 'var(--bg-input)',
            borderColor: 'var(--border-default)',
            color: 'var(--text-muted)',
          }}
        >
          <span className="flex items-center gap-2 truncate min-w-0">
            <Search className="w-3.5 h-3.5 shrink-0" />
            <span className="truncate">
              法令・条文・判例へクイック移動…（例: 労働基準法 39, 民法 709）
            </span>
          </span>
          <span className="flex items-center gap-1 shrink-0 font-mono-ide text-[10px]">
            <kbd
              className="px-1.5 py-0.5 rounded border"
              style={{
                backgroundColor: 'var(--bg-surface)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-secondary)',
              }}
            >
              ⌘K
            </kbd>
          </span>
        </button>

        {activeAsOfDate && (
          <div
            className="shrink-0 h-7 px-2 rounded-md border flex items-center gap-1.5 text-xs font-mono-ide"
            style={{
              backgroundColor: 'var(--accent-timetravel-bg)',
              borderColor: 'var(--accent-timetravel-border)',
              color: 'var(--accent-timetravel)',
            }}
            title="時点参照（タイムトラベル）モード有効"
          >
            <Clock className="w-3.5 h-3.5" />
            <span>{activeAsOfDate}</span>
            <button
              type="button"
              onClick={onClearAsOfDate}
              className="ml-0.5 hover:opacity-75 cursor-pointer"
              title="現行法へ戻る"
            >
              <X className="w-3 h-3" />
            </button>
          </div>
        )}
      </div>

      {/* Right: Controls */}
      <div className="flex items-center gap-1 shrink-0">
        {totalLaws !== null && totalLaws > 0 && (
          <span
            className="font-mono-ide text-[11px] mr-1 hidden 2xl:inline whitespace-nowrap"
            style={{ color: 'var(--text-muted)' }}
          >
            {totalLaws.toLocaleString('ja-JP')} 法令
            {totalCases !== null && totalCases !== undefined && totalCases > 0 && (
              <span> · {totalCases.toLocaleString('ja-JP')} 判例</span>
            )}
          </span>
        )}

        {/* Reader UX Popover Trigger (Aa 表示) */}
        <div className="relative">
          <button
            type="button"
            onClick={() => {
              setReaderOpen((v) => !v);
              setProjectMenuOpen(false);
            }}
            data-testid="topbar-reader-btn"
            aria-expanded={readerOpen}
            title="読みやすさ・表示設定（配置・文字サイズ・送り仮名・法律用語ガイド）"
            className="h-7 px-2 rounded-md border flex items-center gap-1 text-xs font-medium transition-colors cursor-pointer whitespace-nowrap"
            style={{
              backgroundColor: readerOpen ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
              borderColor: readerOpen
                ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                : 'var(--border-default)',
              color: readerOpen ? 'var(--accent-ref)' : 'var(--text-secondary)',
            }}
          >
            <span className="font-semibold tracking-tight">Aa</span>
            <span className="hidden lg:inline">表示</span>
            {hasCustomReaderUx && (
              <span
                className="w-1.5 h-1.5 rounded-full shrink-0"
                style={{ backgroundColor: 'var(--accent-legal-term)' }}
              />
            )}
          </button>

          <ReaderSettingsPopover
            open={readerOpen}
            preferences={preferences}
            onUpdate={onUpdatePreferences}
            onApplyLayoutPreset={(preset) => {
              onApplyLayoutPreset(preset);
              if (preset === 'zen') setReaderOpen(false);
            }}
            onReset={onResetPreferences}
            onClose={() => setReaderOpen(false)}
          />
        </div>

        <button
          type="button"
          onClick={onToggleSplit}
          title="分割エディタ切替 (⌘\\)"
          className="h-7 px-2 rounded-md border flex items-center gap-1.5 text-xs transition-colors cursor-pointer"
          style={{
            backgroundColor: splitMode ? 'var(--accent-ref-bg)' : 'transparent',
            borderColor: splitMode
              ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
              : 'transparent',
            color: splitMode ? 'var(--accent-ref)' : 'var(--text-secondary)',
          }}
        >
          <Columns2 className="w-3.5 h-3.5" />
          <span className="hidden lg:inline">分割</span>
        </button>

        <button
          type="button"
          onClick={onToggleAi}
          aria-pressed={aiOpen}
          title="AI リーガル RAG アシスタント切替 (⌘I)"
          data-testid="topbar-ai-toggle"
          className="h-7 px-2.5 rounded-md border flex items-center gap-1.5 text-xs font-semibold transition-colors cursor-pointer whitespace-nowrap"
          style={{
            backgroundColor: aiOpen ? 'var(--accent-ai-bg)' : 'transparent',
            borderColor: aiOpen ? 'var(--accent-ai-border)' : 'var(--border-default)',
            color: aiOpen ? 'var(--accent-ai)' : 'var(--text-secondary)',
          }}
        >
          <Sparkles className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-ai)' }} />
          <span>AI</span>
        </button>

        <button
          type="button"
          onClick={onToggleInspector}
          title="右インスペクタ切替"
          className="p-1.5 rounded-md transition-colors cursor-pointer"
          style={{
            color: inspectorOpen ? 'var(--text-primary)' : 'var(--text-muted)',
            backgroundColor: inspectorOpen ? 'var(--bg-hover)' : 'transparent',
          }}
        >
          <PanelRight className="w-4 h-4" />
        </button>

        <div
          className="w-px h-4 mx-0.5"
          style={{ backgroundColor: 'var(--border-default)' }}
        />

        <button
          type="button"
          onClick={onOpenShortcuts}
          title="キーボードショートカット一覧 (⌘/)"
          className="p-1.5 rounded-md transition-colors cursor-pointer hidden sm:inline-flex"
          style={{ color: 'var(--text-secondary)' }}
        >
          <Keyboard className="w-4 h-4" />
        </button>

        <button
          type="button"
          onClick={onToggleTheme}
          title={theme === 'dark' ? 'ライト（法令紙面）テーマへ切替' : 'ダーク IDE テーマへ切替'}
          className="p-1.5 rounded-md transition-colors cursor-pointer"
          style={{ color: 'var(--text-secondary)' }}
        >
          {theme === 'dark' ? <Sun className="w-4 h-4" /> : <Moon className="w-4 h-4" />}
        </button>

        {/* User / Security Settings Button */}
        <button
          type="button"
          onClick={onOpenSecuritySettings}
          data-testid="topbar-security-btn"
          title="アカウント・2FA・YubiKey セキュリティ設定"
          className="h-7 px-2 rounded-md border flex items-center gap-1.5 text-xs transition-colors cursor-pointer whitespace-nowrap ml-0.5"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            borderColor: authUser?.totp_enabled
              ? 'color-mix(in srgb, var(--diff-add-text) 40%, transparent)'
              : 'var(--border-default)',
            color: 'var(--text-primary)',
          }}
        >
          {authUser?.totp_enabled || (authUser?.webauthn_count ?? 0) > 0 ? (
            <ShieldCheck className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--diff-add-text)' }} />
          ) : (
            <User className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--text-secondary)' }} />
          )}
          <span className="hidden xl:inline max-w-[78px] truncate text-[11px] font-medium">
            {authUser?.display_name || (authEnabled ? '管理者' : 'ローカル')}
          </span>
        </button>
      </div>
    </header>
  );
}
