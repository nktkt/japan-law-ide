import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  BarChart3,
  Braces,
  CalendarDays,
  Columns2,
  CornerDownLeft,
  FolderKanban,
  GitCommitHorizontal,
  Globe,
  History,
  Keyboard,
  Landmark,
  Languages,
  Loader2,
  Maximize2,
  Moon,
  PanelRight,
  Scale,
  Search,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  StickyNote,
  Sun,
  Terminal,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  CaseSummary,
  LawSummary,
  NavLocation,
  ParenDisplayMode,
  ThemeMode,
} from '../../types/api';
import {
  caseToNavLocation,
  getCaseDisplayTitle,
  getCourtBadgeStyle,
} from '../../utils/caselaw';
import { matchArticleFile, parseQuickJumpQuery } from '../../utils/format';

interface CommandAction {
  id: string;
  label: string;
  description: string;
  icon: React.ComponentType<{ className?: string; style?: React.CSSProperties }>;
  run: () => void;
}

type PaletteResultItem =
  | { kind: 'law'; law: LawSummary }
  | { kind: 'case'; item: CaseSummary };

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
  theme: ThemeMode;
  showBlame: boolean;
  splitMode: boolean;
  inspectorOpen: boolean;
  aiOpen: boolean;
  problemsOpen: boolean;
  onToggleTheme: () => void;
  onToggleBlame: () => void;
  onChangeParenMode: (mode: ParenDisplayMode) => void;
  onToggleSplit: () => void;
  onToggleInspector: () => void;
  onToggleAi: () => void;
  onToggleProblems: () => void;
  onOpenBilingualJpen: () => void;
  onOpenComparativeSplit: () => void;
  onOpenMishikoSidebar: () => void;
  onOpenMishikoCalendar: () => void;
  onOpenNotesSidebar: () => void;
  onOpenComplianceWorkbench: () => void;
  onOpenAnalyticsWorkbench: () => void;
  onOpenCaselawSidebar: () => void;
  onOpenSearchSidebar: () => void;
  onOpenArticle: (loc: NavLocation) => void;
  zenMode?: boolean;
  onToggleZenMode?: () => void;
  onOpenHistorySidebar?: () => void;
  onOpenProjectManager?: () => void;
  onOpenSecuritySettings?: () => void;
  onOpenShortcuts?: () => void;
}

export function CommandPalette({
  open,
  onClose,
  theme,
  showBlame,
  splitMode,
  inspectorOpen,
  aiOpen,
  problemsOpen,
  onToggleTheme,
  onToggleBlame,
  onChangeParenMode,
  onToggleSplit,
  onToggleInspector,
  onToggleAi,
  onToggleProblems,
  onOpenBilingualJpen,
  onOpenComparativeSplit,
  onOpenMishikoSidebar,
  onOpenMishikoCalendar,
  onOpenNotesSidebar,
  onOpenComplianceWorkbench,
  onOpenAnalyticsWorkbench,
  onOpenCaselawSidebar,
  onOpenSearchSidebar,
  onOpenArticle,
  zenMode = false,
  onToggleZenMode,
  onOpenHistorySidebar,
  onOpenProjectManager,
  onOpenSecuritySettings,
  onOpenShortcuts,
}: CommandPaletteProps) {
  const [input, setInput] = useState('');
  const [laws, setLaws] = useState<LawSummary[]>([]);
  const [cases, setCases] = useState<CaseSummary[]>([]);
  const [loading, setLoading] = useState(false);
  const [resolving, setResolving] = useState(false);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const isCommandMode = input.trim().startsWith('>');

  const commands = useMemo<CommandAction[]>(
    () => [
      {
        id: 'toggle-ai',
        label: `AI アシスタントを開く (⌘I)（現在: ${aiOpen ? '表示' : '非表示'}）`,
        description: 'ローカル RAG / Ollama / Gemini / Claude で開いている条文・判例を分析',
        icon: Sparkles,
        run: onToggleAi,
      },
      {
        id: 'open-bilingual-jpen',
        label: '日英対訳を開く',
        description: '公式英語対訳と MOJ 法令用語グロッサリーを並列表示',
        icon: Languages,
        run: onOpenBilingualJpen,
      },
      {
        id: 'open-comparative-split',
        label: '比較法スプリットを開く',
        description: '日本法と世界各国の法令（US / EU / Germany 等）をリアルタイム比較',
        icon: Globe,
        run: onOpenComparativeSplit,
      },
      {
        id: 'open-notes',
        label: 'ノートを開く',
        description: '案件別リサーチノート・ハイライトマーカーとエクスポートを表示',
        icon: StickyNote,
        run: onOpenNotesSidebar,
      },
      {
        id: 'open-compliance',
        label: '法改正インパクトチェックを開く',
        description: '社内規程・利用規約・契約書を現行法および未施行改正と突合',
        icon: ShieldAlert,
        run: onOpenComplianceWorkbench,
      },
      {
        id: 'open-analytics',
        label: '分析ダッシュボードを開く',
        description: '条文・判例トレンド・施行予定・ランキングの横断分析を表示',
        icon: BarChart3,
        run: onOpenAnalyticsWorkbench,
      },
      {
        id: 'toggle-problems',
        label: `問題パネル切替 (⌘J)（現在: ${problemsOpen ? '表示' : '非表示'}）`,
        description: '条文複雑度 Linter と全法令の脆弱性フラグ一覧を切替',
        icon: AlertTriangle,
        run: onToggleProblems,
      },
      {
        id: 'open-mishiko-calendar',
        label: '施行予定カレンダーを開く',
        description: '未施行改正（mishiko）を月別カレンダー形式で探索',
        icon: CalendarDays,
        run: onOpenMishikoCalendar,
      },
      {
        id: 'open-caselaw',
        label: '判例一覧を開く',
        description: '最高裁・高裁・地裁などの裁判例エクスプローラーを表示',
        icon: Landmark,
        run: onOpenCaselawSidebar,
      },
      {
        id: 'toggle-blame',
        label: `Blame 表示切替（現在: ${showBlame ? 'ON' : 'OFF'}）`,
        description: '各行の最終改正法令ガターを表示/非表示',
        icon: GitCommitHorizontal,
        run: onToggleBlame,
      },
      {
        id: 'paren-dim',
        label: '括弧を薄くする（Dimモード）',
        description: '括弧書き（…）を減光表示し条文の骨格を強調',
        icon: Braces,
        run: () => onChangeParenMode('dim'),
      },
      {
        id: 'paren-collapse',
        label: '括弧を折りたたむ（Collapseモード）',
        description: '長い括弧書きをチップに折り畳んで表示',
        icon: Braces,
        run: () => onChangeParenMode('collapse'),
      },
      {
        id: 'paren-rainbow',
        label: '括弧カラー表示（Rainbowモード）',
        description: '入れ子の括弧を深さごとに色分け表示',
        icon: Braces,
        run: () => onChangeParenMode('rainbow'),
      },
      {
        id: 'paren-normal',
        label: '括弧標準表示（Normalモード）',
        description: '括弧書きの装飾をオフにする',
        icon: Braces,
        run: () => onChangeParenMode('normal'),
      },
      {
        id: 'toggle-theme',
        label:
          theme === 'dark'
            ? 'テーマ切替 → ライト（法令紙面）'
            : 'テーマ切替 → ダーク IDE',
        description: 'カラーテーマを切り替え',
        icon: theme === 'dark' ? Sun : Moon,
        run: onToggleTheme,
      },
      {
        id: 'toggle-split',
        label: `分割表示切替（現在: ${splitMode ? '分割中' : '単一'}）`,
        description: '左右2ペインで条文や判例を並べて比較',
        icon: Columns2,
        run: onToggleSplit,
      },
      {
        id: 'toggle-inspector',
        label: `右インスペクタ切替（現在: ${inspectorOpen ? '表示' : '非表示'}）`,
        description: '参照・判例・履歴・施行予定・Blameパネルを切替',
        icon: PanelRight,
        run: onToggleInspector,
      },
      {
        id: 'open-mishiko',
        label: '施行予定（mishiko）一覧を開く',
        description: '未施行の改正予定法令タイムラインを表示',
        icon: Sparkles,
        run: onOpenMishikoSidebar,
      },
      {
        id: 'open-search',
        label: '全文検索を開く（⌘⇧F）',
        description: '全法令の条文本文・判例を横断検索',
        icon: Search,
        run: onOpenSearchSidebar,
      },
      ...(onToggleZenMode
        ? [
            {
              id: 'toggle-zen',
              label: `Zen 集中リーディングモード切替 (⌘⇧Z)（現在: ${zenMode ? 'ON' : 'OFF'}）`,
              description: 'サイドバー等を隠して条文・判例の精読に集中',
              icon: Maximize2,
              run: onToggleZenMode,
            },
          ]
        : []),
      ...(onOpenHistorySidebar
        ? [
            {
              id: 'open-history',
              label: '検索・操作履歴を開く',
              description: '過去の全文検索・条文閲覧・判例閲覧・AI分析の履歴を表示',
              icon: History,
              run: onOpenHistorySidebar,
            },
          ]
        : []),
      ...(onOpenProjectManager
        ? [
            {
              id: 'open-projects',
              label: 'リサーチプロジェクト管理を開く',
              description: '案件の切替・作成・編集・複製・アーカイブ・エクスポート',
              icon: FolderKanban,
              run: onOpenProjectManager,
            },
          ]
        : []),
      ...(onOpenSecuritySettings
        ? [
            {
              id: 'open-security',
              label: 'アカウント・セキュリティ設定（2FA / YubiKey）',
              description: 'ユーザー名・パスワード・TOTP 2段階認証・セキュリティキー設定',
              icon: ShieldCheck,
              run: onOpenSecuritySettings,
            },
          ]
        : []),
      ...(onOpenShortcuts
        ? [
            {
              id: 'open-shortcuts',
              label: 'キーボードショートカット一覧 (⌘/)',
              description: 'LawIDE で使えるショートカットキーを確認',
              icon: Keyboard,
              run: onOpenShortcuts,
            },
          ]
        : []),
    ],
    [
      theme,
      showBlame,
      splitMode,
      inspectorOpen,
      aiOpen,
      problemsOpen,
      zenMode,
      onToggleTheme,
      onToggleBlame,
      onChangeParenMode,
      onToggleSplit,
      onToggleInspector,
      onToggleAi,
      onToggleProblems,
      onOpenBilingualJpen,
      onOpenComparativeSplit,
      onOpenMishikoSidebar,
      onOpenMishikoCalendar,
      onOpenNotesSidebar,
      onOpenComplianceWorkbench,
      onOpenAnalyticsWorkbench,
      onOpenCaselawSidebar,
      onOpenSearchSidebar,
      onToggleZenMode,
      onOpenHistorySidebar,
      onOpenProjectManager,
      onOpenSecuritySettings,
      onOpenShortcuts,
    ]
  );

  // Reset & focus on open
  useEffect(() => {
    if (open) {
      setInput('');
      setCases([]);
      setSelectedIndex(0);
      setTimeout(() => inputRef.current?.focus(), 10);
    }
  }, [open]);

  const parsedJump = useMemo(() => parseQuickJumpQuery(input), [input]);
  const trimmedInput = input.trim();

  // Fetch matching laws AND cases (when a query is typed)
  useEffect(() => {
    if (!open || isCommandMode) return;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      setLoading(true);
      const qLaw = parsedJump.lawQuery;
      const lawsPromise = api
        .getLaws(
          qLaw ? { q: qLaw, limit: 8 } : { featured: true, limit: 12 },
          controller.signal
        )
        .then((res) => res.items)
        .catch(() => [] as LawSummary[]);

      const casesPromise = trimmedInput
        ? api
            .getCases({ q: trimmedInput, limit: 6 }, controller.signal)
            .then((res) => res.items)
            .catch(() => [] as CaseSummary[])
        : Promise.resolve([] as CaseSummary[]);

      Promise.all([lawsPromise, casesPromise])
        .then(([lawItems, caseItems]) => {
          if (controller.signal.aborted) return;
          setLaws(lawItems);
          setCases(caseItems);
          setSelectedIndex(0);
        })
        .finally(() => {
          if (!controller.signal.aborted) setLoading(false);
        });
    }, qDelay(trimmedInput));

    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [open, isCommandMode, parsedJump.lawQuery, trimmedInput]);

  const filteredCommands = useMemo(() => {
    if (!isCommandMode) return [];
    const q = input.trim().slice(1).trim().toLowerCase();
    if (!q) return commands;
    return commands.filter(
      (c) =>
        c.label.toLowerCase().includes(q) ||
        c.description.toLowerCase().includes(q)
    );
  }, [isCommandMode, input, commands]);

  const combinedResults = useMemo<PaletteResultItem[]>(() => {
    const out: PaletteResultItem[] = [];
    for (const law of laws) out.push({ kind: 'law', law });
    for (const item of cases) out.push({ kind: 'case', item });
    return out;
  }, [laws, cases]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [isCommandMode, input]);

  const selectLaw = async (law: LawSummary) => {
    setResolving(true);
    try {
      const toc = await api.getLawToc(law.law_path);
      let targetFile = toc.articles[0]?.file || 'art-001.md';
      let targetArtNum = toc.articles[0]?.article_num;
      let targetCaption = toc.articles[0]?.caption || null;
      let hasMishiko = toc.articles[0]?.has_mishiko || false;

      if (parsedJump.articleNum) {
        const matched = matchArticleFile(parsedJump.articleNum, toc.articles);
        if (matched) {
          targetFile = matched.file;
          targetArtNum = matched.article_num;
          const fullEntry = toc.articles.find((a) => a.file === matched.file);
          targetCaption = fullEntry?.caption || null;
          hasMishiko = fullEntry?.has_mishiko || false;
        }
      }

      onOpenArticle({
        kind: 'article',
        lawPath: law.law_path,
        lawTitle: law.title,
        file: targetFile,
        articleNum: targetArtNum,
        caption: targetCaption,
        hasMishiko,
      });
      onClose();
    } catch {
      onOpenArticle({
        kind: 'article',
        lawPath: law.law_path,
        lawTitle: law.title,
        file: 'art-001.md',
      });
      onClose();
    } finally {
      setResolving(false);
    }
  };

  const selectCase = (c: CaseSummary) => {
    onOpenArticle(caseToNavLocation(c));
    onClose();
  };

  if (!open) return null;

  const itemCount = isCommandMode ? filteredCommands.length : combinedResults.length;

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
      return;
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (itemCount > 0) setSelectedIndex((i) => (i + 1) % itemCount);
      return;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (itemCount > 0) setSelectedIndex((i) => (i - 1 + itemCount) % itemCount);
      return;
    }
    if (e.key === 'Enter') {
      e.preventDefault();
      if (isCommandMode) {
        const cmd = filteredCommands[selectedIndex];
        if (cmd) {
          cmd.run();
          onClose();
        }
      } else {
        const target = combinedResults[selectedIndex];
        if (target && !resolving) {
          if (target.kind === 'law') selectLaw(target.law);
          else selectCase(target.item);
        }
      }
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-[12vh] px-4"
      style={{ backgroundColor: 'rgba(1, 4, 9, 0.58)', backdropFilter: 'blur(2px)' }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="w-full max-w-xl rounded-xl overflow-hidden flex flex-col"
        style={{
          backgroundColor: 'var(--bg-elevated)',
          boxShadow: 'var(--shadow-modal)',
        }}
      >
        {/* Input Bar */}
        <div
          className="px-3.5 py-2.5 border-b flex items-center gap-2.5"
          style={{ borderColor: 'var(--border-default)' }}
        >
          {isCommandMode ? (
            <Terminal className="w-4 h-4 shrink-0" style={{ color: 'var(--accent-def)' }} />
          ) : (
            <Search className="w-4 h-4 shrink-0" style={{ color: 'var(--accent-ref)' }} />
          )}

          <input
            ref={inputRef}
            type="text"
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={handleKeyDown}
            placeholder="法令・条文・判例へクイック移動…（例: 労働基準法 39, 民法 709, 不法行為）"
            className="flex-1 bg-transparent text-sm outline-none"
            style={{ color: 'var(--text-primary)' }}
          />

          {(loading || resolving) && (
            <Loader2 className="w-4 h-4 animate-spin shrink-0" style={{ color: 'var(--text-muted)' }} />
          )}

          <kbd
            className="font-mono-ide text-[10px] px-1.5 py-0.5 rounded border shrink-0"
            style={{
              backgroundColor: 'var(--bg-surface)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-muted)',
            }}
          >
            ESC
          </kbd>
        </div>

        {/* Results */}
        <div className="max-h-[58vh] overflow-y-auto p-1.5 space-y-0.5">
          {isCommandMode ? (
            filteredCommands.length === 0 ? (
              <div className="py-8 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
                一致する IDE コマンドがありません
              </div>
            ) : (
              filteredCommands.map((cmd, idx) => {
                const Icon = cmd.icon;
                const active = idx === selectedIndex;
                return (
                  <button
                    key={cmd.id}
                    onMouseEnter={() => setSelectedIndex(idx)}
                    onClick={() => {
                      cmd.run();
                      onClose();
                    }}
                    className="w-full text-left px-3 py-2 rounded-lg flex items-center justify-between gap-3 cursor-pointer"
                    style={{
                      backgroundColor: active ? 'var(--accent-ref-bg)' : 'transparent',
                    }}
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <Icon
                        className="w-4 h-4 shrink-0"
                        style={{
                          color: active ? 'var(--accent-ref)' : 'var(--text-secondary)',
                        }}
                      />
                      <div className="min-w-0">
                        <div
                          className="text-xs font-semibold truncate"
                          style={{ color: 'var(--text-primary)' }}
                        >
                          {cmd.label}
                        </div>
                        <div className="text-[11px] truncate" style={{ color: 'var(--text-muted)' }}>
                          {cmd.description}
                        </div>
                      </div>
                    </div>
                    {active && (
                      <CornerDownLeft
                        className="w-3.5 h-3.5 shrink-0"
                        style={{ color: 'var(--accent-ref)' }}
                      />
                    )}
                  </button>
                );
              })
            )
          ) : (
            <>
              <div
                className="px-2.5 py-1 flex items-center justify-between text-[10.5px]"
                style={{ color: 'var(--text-muted)' }}
              >
                <span>
                  {parsedJump.lawQuery
                    ? parsedJump.articleNum
                      ? `「${parsedJump.lawQuery}」の第${parsedJump.articleNum}条へジャンプ`
                      : `法令（${laws.length}件）`
                    : '主要法令（クイックジャンプ）'}
                </span>
                <button
                  onClick={() => setInput('> ')}
                  className="hover:underline cursor-pointer font-mono-ide"
                  style={{ color: 'var(--accent-def)' }}
                >
                  &gt; コマンド一覧
                </button>
              </div>

              {laws.length === 0 && cases.length === 0 && !loading ? (
                <div className="py-8 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
                  一致する法令・判例が見つかりません
                </div>
              ) : (
                <>
                  {laws.map((law, idx) => {
                    const active = idx === selectedIndex;
                    return (
                      <button
                        key={law.law_path}
                        onMouseEnter={() => setSelectedIndex(idx)}
                        onClick={() => selectLaw(law)}
                        className="w-full text-left px-3 py-2 rounded-lg flex items-center justify-between gap-2 cursor-pointer"
                        style={{
                          backgroundColor: active ? 'var(--accent-ref-bg)' : 'transparent',
                        }}
                      >
                        <div className="flex items-center gap-2.5 min-w-0">
                          <Scale
                            className="w-4 h-4 shrink-0"
                            style={{
                              color: active ? 'var(--accent-ref)' : 'var(--text-muted)',
                            }}
                          />
                          <div className="min-w-0">
                            <div className="flex items-center gap-1.5">
                              <span
                                className="text-xs font-semibold truncate"
                                style={{ color: 'var(--text-primary)' }}
                              >
                                {law.title}
                              </span>
                              {parsedJump.articleNum && (
                                <span
                                  className="px-1.5 py-0.2 rounded font-mono-ide text-[10px] font-semibold shrink-0"
                                  style={{
                                    backgroundColor: 'var(--accent-ref)',
                                    color: '#0d1117',
                                  }}
                                >
                                  第{parsedJump.articleNum}条
                                </span>
                              )}
                              {law.has_mishiko && (
                                <span
                                  className="w-1.5 h-1.5 rounded-full shrink-0"
                                  style={{ backgroundColor: 'var(--accent-mishiko)' }}
                                />
                              )}
                            </div>
                            <div
                              className="text-[10.5px] truncate font-mono-ide"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {law.law_num} · {law.law_path}
                            </div>
                          </div>
                        </div>

                        <span
                          className="text-[10.5px] shrink-0"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {law.kind_label}
                        </span>
                      </button>
                    );
                  })}

                  {cases.length > 0 && (
                    <>
                      <div
                        className="px-2.5 pt-2 pb-1 flex items-center justify-between text-[10.5px] border-t mt-1"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--accent-case)',
                        }}
                      >
                        <span className="flex items-center gap-1 font-semibold">
                          <Landmark className="w-3 h-3" />
                          <span>判例（{cases.length}件）</span>
                        </span>
                        <button
                          onClick={() => {
                            onOpenCaselawSidebar();
                            onClose();
                          }}
                          className="hover:underline cursor-pointer text-[10px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          判例一覧で探す →
                        </button>
                      </div>

                      {cases.map((c, cIdx) => {
                        const globalIdx = laws.length + cIdx;
                        const active = globalIdx === selectedIndex;
                        const badge = getCourtBadgeStyle(
                          c.court_group,
                          c.court,
                          c.court_group_label
                        );
                        const title = getCaseDisplayTitle(c);

                        return (
                          <button
                            key={c.case_id}
                            onMouseEnter={() => setSelectedIndex(globalIdx)}
                            onClick={() => selectCase(c)}
                            className="w-full text-left px-3 py-2 rounded-lg flex items-center justify-between gap-2 cursor-pointer"
                            style={{
                              backgroundColor: active ? 'var(--accent-case-bg)' : 'transparent',
                            }}
                          >
                            <div className="flex items-center gap-2.5 min-w-0">
                              <Landmark
                                className="w-4 h-4 shrink-0"
                                style={{
                                  color: active ? 'var(--accent-case)' : 'var(--text-muted)',
                                }}
                              />
                              <div className="min-w-0">
                                <div className="flex items-center gap-1.5">
                                  <span
                                    className="px-1 py-0.2 rounded border text-[9.5px] font-semibold shrink-0"
                                    style={{
                                      backgroundColor: badge.bg,
                                      borderColor: badge.border,
                                      color: badge.color,
                                    }}
                                  >
                                    {badge.label}
                                  </span>
                                  <span
                                    className="text-xs font-semibold truncate"
                                    style={{ color: 'var(--text-primary)' }}
                                  >
                                    {title}
                                  </span>
                                </div>
                                <div
                                  className="text-[10.5px] truncate font-mono-ide"
                                  style={{ color: 'var(--text-muted)' }}
                                >
                                  {[c.decision_date, c.case_no, c.case_type]
                                    .filter(Boolean)
                                    .join(' · ')}
                                </div>
                              </div>
                            </div>

                            {active && (
                              <CornerDownLeft
                                className="w-3.5 h-3.5 shrink-0"
                                style={{ color: 'var(--accent-case)' }}
                              />
                            )}
                          </button>
                        );
                      })}
                    </>
                  )}
                </>
              )}
            </>
          )}
        </div>

        {/* Footer Tips */}
        <div
          className="px-3.5 py-1.5 border-t flex items-center justify-between text-[10.5px] font-mono-ide"
          style={{
            backgroundColor: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          <span>↑↓ 選択 · ↵ 開く · &gt; コマンド</span>
          <span>⌘K / ⌘P</span>
        </div>
      </div>
    </div>
  );
}

function qDelay(q: string): number {
  return q ? 180 : 0;
}
