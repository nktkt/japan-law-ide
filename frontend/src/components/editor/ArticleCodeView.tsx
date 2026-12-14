import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  BookOpen,
  Braces,
  Check,
  Copy,
  GitCommitHorizontal,
  Highlighter,
  Link2,
  Sparkles,
  Zap,
} from 'lucide-react';
import { api } from '../../api/client';
import type { LegalTermEntry } from '../../data/legalTermsUx';
import type { WorkspaceNotesController } from '../../hooks/useWorkspaceNotes';
import type {
  AnnotationItem,
  ArticleBlameResponse,
  ArticleJunyoResponse,
  ArticleResponse,
  BlameLine,
  DefSpan,
  JunyoExpansion,
  ParenDisplayMode,
  RefSpan,
  TextSpan,
  UserPreferences,
} from '../../types/api';
import {
  buildArticlePermalink,
  formatStatuteMarkdown,
  formatStatuteParagraphCitation,
  formatStatutePlainText,
  formatStatuteShort,
  formatStatuteStandard,
} from '../../utils/citationFormatter';
import {
  formatArticleLabel,
  formatYear,
  getBlameRecencyColor,
  shortenAmendingLaw,
} from '../../utils/format';
import { getNoteColorStyle } from '../../utils/noteColors';
import { AnnotatedText } from './AnnotatedText';
import { CitationCopyMenu, type CitationCopyOption } from './CitationCopyMenu';
import { HoverPopover, type ActiveHoverState } from './HoverPopover';
import { InlineNoteEditor, InlineNotePillRow } from './InlineNoteEditor';
import { JunyoExpansionCard } from './JunyoExpansionCard';
import { LegalTermPopover, type ActiveLegalTermHover } from './LegalTermPopover';

interface ArticleCodeViewProps {
  article: ArticleResponse;
  blame: ArticleBlameResponse | null;
  blameLoading: boolean;
  showBlame: boolean;
  onToggleBlame: () => void;
  parenMode: ParenDisplayMode;
  onChangeParenMode: (mode: ParenDisplayMode) => void;
  highlightPara: number | null;
  highlightLine: number | null;
  highlightNonce?: number;
  notes?: WorkspaceNotesController;
  readerPrefs?: UserPreferences;
  onJumpRef: (span: RefSpan, openToSide: boolean) => void;
  onJumpDef: (span: DefSpan, openToSide: boolean) => void;
  onInspectBlameCommit: (commitSha: string) => void;
  onSwitchToMishiko: () => void;
}

export function ArticleCodeView({
  article,
  blame,
  blameLoading,
  showBlame,
  onToggleBlame,
  parenMode,
  onChangeParenMode,
  highlightPara,
  highlightLine,
  highlightNonce,
  notes,
  readerPrefs,
  onJumpRef,
  onJumpDef,
  onInspectBlameCommit,
  onSwitchToMishiko,
}: ArticleCodeViewProps) {
  const [selectedLine, setSelectedLine] = useState<number | null>(highlightLine);
  const [copiedParaLine, setCopiedParaLine] = useState<number | null>(null);
  const [junyo, setJunyo] = useState<ArticleJunyoResponse | null>(null);
  const [expandedJunyoIds, setExpandedJunyoIds] = useState<Set<string>>(() => new Set());
  const [readProgress, setReadProgress] = useState(0);
  const [editingNote, setEditingNote] = useState<{
    lineNo: number;
    paraNum: number | null;
    quoteText: string;
    existing: AnnotationItem | null;
  } | null>(null);

  // Debounced hover popover state (Statutory Ref/Def + Legal Term Explanation)
  const [activeHover, setActiveHover] = useState<ActiveHoverState | null>(null);
  const [activeLegalTerm, setActiveLegalTerm] = useState<ActiveLegalTermHover | null>(null);
  const openTimerRef = useRef<number | null>(null);
  const closeTimerRef = useRef<number | null>(null);
  const termOpenTimerRef = useRef<number | null>(null);
  const termCloseTimerRef = useRef<number | null>(null);
  const highlightRowRef = useRef<HTMLDivElement | null>(null);

  // Fetch /api/article/junyo in parallel for macro expansion cards
  useEffect(() => {
    const controller = new AbortController();
    setExpandedJunyoIds(new Set());
    api
      .getArticleJunyo(
        {
          law: article.law.law_path,
          file: article.file,
          date: article.as_of_date,
        },
        controller.signal
      )
      .then((res) => setJunyo(res))
      .catch(() => setJunyo(null));
    return () => controller.abort();
  }, [article.law.law_path, article.file, article.as_of_date]);

  useEffect(() => {
    setSelectedLine(highlightLine);
  }, [highlightLine, highlightNonce, article.law.law_path, article.file]);

  useEffect(() => {
    if (highlightRowRef.current) {
      highlightRowRef.current.scrollIntoView({ block: 'center', behavior: 'smooth' });
    }
  }, [highlightPara, highlightLine, highlightNonce, article.law.law_path, article.file]);

  // Close popovers & inline note editor when switching article
  useEffect(() => {
    setActiveHover(null);
    setActiveLegalTerm(null);
    setEditingNote(null);
    setReadProgress(0);
    return () => {
      if (openTimerRef.current) window.clearTimeout(openTimerRef.current);
      if (closeTimerRef.current) window.clearTimeout(closeTimerRef.current);
      if (termOpenTimerRef.current) window.clearTimeout(termOpenTimerRef.current);
      if (termCloseTimerRef.current) window.clearTimeout(termCloseTimerRef.current);
    };
  }, [article.law.law_path, article.file, article.as_of_date]);

  // Annotations for this article grouped by line_no
  const notesByLine = useMemo(() => {
    const map = new Map<number, AnnotationItem[]>();
    if (!notes) return map;
    const items = notes.getAnnotationsForTarget('article', article.law.law_path, article.file);
    for (const item of items) {
      const arr = map.get(item.line_no) || [];
      arr.push(item);
      map.set(item.line_no, arr);
    }
    return map;
  }, [notes, article.law.law_path, article.file]);

  const handleHoverSpan = useCallback(
    (span: TextSpan, rect: DOMRect) => {
      if (closeTimerRef.current) {
        window.clearTimeout(closeTimerRef.current);
        closeTimerRef.current = null;
      }
      if (openTimerRef.current) {
        window.clearTimeout(openTimerRef.current);
      }
      if (termOpenTimerRef.current) {
        window.clearTimeout(termOpenTimerRef.current);
        termOpenTimerRef.current = null;
      }
      setActiveLegalTerm(null);
      openTimerRef.current = window.setTimeout(() => {
        setActiveHover({ span, rect, asOfDate: article.as_of_date });
      }, 170);
    },
    [article.as_of_date]
  );

  const handleLeaveSpan = useCallback(() => {
    if (openTimerRef.current) {
      window.clearTimeout(openTimerRef.current);
      openTimerRef.current = null;
    }
    closeTimerRef.current = window.setTimeout(() => {
      setActiveHover(null);
    }, 180);
  }, []);

  const handleEnterPopover = useCallback(() => {
    if (closeTimerRef.current) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
  }, []);

  const handleLeavePopover = useCallback(() => {
    closeTimerRef.current = window.setTimeout(() => {
      setActiveHover(null);
    }, 150);
  }, []);

  const handleHoverLegalTerm = useCallback((entry: LegalTermEntry, rect: DOMRect) => {
    if (termCloseTimerRef.current) {
      window.clearTimeout(termCloseTimerRef.current);
      termCloseTimerRef.current = null;
    }
    if (termOpenTimerRef.current) {
      window.clearTimeout(termOpenTimerRef.current);
    }
    termOpenTimerRef.current = window.setTimeout(() => {
      setActiveHover(null);
      setActiveLegalTerm({ entry, rect });
    }, 160);
  }, []);

  const handleLeaveLegalTerm = useCallback(() => {
    if (termOpenTimerRef.current) {
      window.clearTimeout(termOpenTimerRef.current);
      termOpenTimerRef.current = null;
    }
    termCloseTimerRef.current = window.setTimeout(() => {
      setActiveLegalTerm(null);
    }, 180);
  }, []);

  const handleEnterLegalTermPopover = useCallback(() => {
    if (termCloseTimerRef.current) {
      window.clearTimeout(termCloseTimerRef.current);
      termCloseTimerRef.current = null;
    }
  }, []);

  const handleLeaveLegalTermPopover = useCallback(() => {
    termCloseTimerRef.current = window.setTimeout(() => {
      setActiveLegalTerm(null);
    }, 150);
  }, []);

  const blameByLine = useMemo(() => {
    const map = new Map<number, BlameLine>();
    if (blame?.lines) {
      for (const l of blame.lines) {
        map.set(l.line_no, l);
      }
    }
    return map;
  }, [blame]);

  const uniqueDefCount = useMemo(() => {
    const set = new Set<string>();
    for (const p of article.paragraphs) {
      for (const s of p.spans) {
        if (s.type === 'definition') set.add(s.term);
      }
    }
    return set.size;
  }, [article.paragraphs]);

  const junyoExpansions = useMemo(() => junyo?.expansions ?? [], [junyo]);

  const { junyoByLine, orphanJunyo } = useMemo(() => {
    const lineSet = new Set(article.paragraphs.map((p) => p.line_no));
    const map = new Map<number, JunyoExpansion[]>();
    const orphans: JunyoExpansion[] = [];
    for (const exp of junyoExpansions) {
      if (lineSet.has(exp.source_line_no)) {
        const list = map.get(exp.source_line_no) || [];
        list.push(exp);
        map.set(exp.source_line_no, list);
      } else {
        orphans.push(exp);
      }
    }
    return { junyoByLine: map, orphanJunyo: orphans };
  }, [junyoExpansions, article.paragraphs]);

  const allJunyoExpanded =
    junyoExpansions.length > 0 &&
    junyoExpansions.every((exp) => expandedJunyoIds.has(exp.id));

  const toggleSingleJunyo = useCallback((id: string) => {
    setExpandedJunyoIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  const toggleAllJunyo = useCallback(() => {
    setExpandedJunyoIds((prev) => {
      const everyOpen =
        junyoExpansions.length > 0 && junyoExpansions.every((e) => prev.has(e.id));
      if (everyOpen) return new Set();
      return new Set(junyoExpansions.map((e) => e.id));
    });
  }, [junyoExpansions]);

  const handleOpenJunyoTarget = useCallback(
    (
      lawPath: string,
      file: string,
      lawTitle: string,
      openToSide: boolean,
      highlightParaNum?: number | null
    ) => {
      const syntheticRef: RefSpan = {
        type: 'reference',
        start: 0,
        end: 0,
        text: lawTitle,
        target_law: lawPath,
        target_law_title: lawTitle,
        target_file: file,
        target_para: highlightParaNum ?? null,
        target_item: null,
        resolved: true,
        ref_kind: lawPath === article.law.law_path ? 'same_law' : 'cross_law',
      };
      onJumpRef(syntheticRef, openToSide);
    },
    [article.law.law_path, onJumpRef]
  );

  const handleCopyParagraphCitation = useCallback(
    async (lineNo: number, paraNum: number | null, text: string) => {
      try {
        await navigator.clipboard.writeText(
          formatStatuteParagraphCitation(article, paraNum, text)
        );
        setCopiedParaLine(lineNo);
        setTimeout(() => {
          setCopiedParaLine((curr) => (curr === lineNo ? null : curr));
        }, 1500);
      } catch {
        // ignore clipboard errors
      }
    },
    [article]
  );

  const citationOptions = useMemo<CitationCopyOption[]>(() => {
    const permalink = buildArticlePermalink({
      lawPath: article.law.law_path,
      file: article.file,
      asOfDate: article.as_of_date,
    });
    const shortCit = formatStatuteShort(article);
    return [
      {
        id: 'statute-standard',
        label: '標準引用（法令名・法令番号＋本文）',
        description: '法令名・法令番号・条見出しと条文本文',
        preview: `${article.law.title}${article.law.law_num ? `（${article.law.law_num}）` : ''} ${article.article_num}`,
        getText: () => formatStatuteStandard(article),
      },
      {
        id: 'statute-short',
        label: '略記引用（書面・メモ用）',
        description: '準備書面・メモ向けの簡潔な条文表記',
        preview: shortCit,
        getText: () => shortCit,
      },
      {
        id: 'statute-markdown',
        label: 'Markdown 引用（パーマリンク付き）',
        description: '引用ブロック＋パーマリンク付き',
        getText: () => formatStatuteMarkdown(article, permalink),
      },
      {
        id: 'statute-plain',
        label: '本文テキストのみ',
        description: '条文のMarkdown全文をそのままコピー',
        getText: () => formatStatutePlainText(article),
      },
    ];
  }, [article]);

  // Track previous commit SHA across non-blank rows to visually group consecutive identical blame lines
  let prevBlameSha: string | null = null;

  return (
    <div className="flex flex-col h-full min-h-0">
      {/* Code Reader Micro-Toolbar */}
      <div
        className="px-3 py-1.5 border-b flex items-center justify-between gap-2 flex-wrap shrink-0 select-none"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {/* Left: Blame toggle + Paren Mode segmented pills */}
        <div className="flex items-center gap-2 flex-wrap">
          <button
            onClick={onToggleBlame}
            className="h-6 px-2 rounded border text-[11px] flex items-center gap-1.5 transition-colors cursor-pointer"
            style={{
              backgroundColor: showBlame ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
              borderColor: showBlame
                ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                : 'var(--border-default)',
              color: showBlame ? 'var(--accent-ref)' : 'var(--text-secondary)',
            }}
            title="行ごとの改正根拠法令（Git Blame）を表示切替"
          >
            <GitCommitHorizontal className="w-3.5 h-3.5" />
            <span>Blame</span>
          </button>

          <div
            className="flex items-center rounded border p-0.5 text-[11px]"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
            }}
            title="括弧書き（…）のハイライト・減光・折りたたみ表示モード"
          >
            <span
              className="px-1.5 flex items-center gap-1 text-[10px]"
              style={{ color: 'var(--text-muted)' }}
            >
              <Braces className="w-3 h-3" />
              <span className="hidden sm:inline">括弧</span>
            </span>
            {(
              [
                ['normal', '標準'],
                ['rainbow', 'カラー'],
                ['dim', '薄く'],
                ['collapse', '折畳'],
              ] as const
            ).map(([mode, label]) => (
              <button
                key={mode}
                onClick={() => onChangeParenMode(mode)}
                className="px-2 py-0.5 rounded text-[11px] transition-colors cursor-pointer"
                style={{
                  backgroundColor: parenMode === mode ? 'var(--bg-active)' : 'transparent',
                  color: parenMode === mode ? 'var(--text-primary)' : 'var(--text-muted)',
                  fontWeight: parenMode === mode ? 600 : 400,
                }}
              >
                {label}
              </button>
            ))}
          </div>
          {/* Junyo Expand All Toggle Pill (when article contains 準用・読替え clauses) */}
          {junyoExpansions.length > 0 && (
            <button
              type="button"
              onClick={toggleAllJunyo}
              className="h-6 px-2 rounded border text-[11px] font-medium inline-flex items-center gap-1 transition-colors cursor-pointer"
              style={{
                backgroundColor: allJunyoExpanded
                  ? 'var(--accent-junyo-bg)'
                  : 'var(--bg-canvas)',
                borderColor: 'var(--accent-junyo-border)',
                color: 'var(--accent-junyo)',
              }}
              title={
                allJunyoExpanded
                  ? 'すべての準用・読替え展開を折りたたむ'
                  : 'この条文内の準用・読替えマクロをすべて展開'
              }
            >
              <Zap className="w-3 h-3 shrink-0" />
              <span>
                準用展開 ({junyoExpansions.length})
              </span>
            </button>
          )}
        </div>

        {/* Right: Quick Stats & Mishiko jump + Citation Copy */}
        <div className="flex items-center gap-2 text-[11px]">
          {article.has_mishiko && (
            <button
              onClick={onSwitchToMishiko}
              className="h-6 px-2 rounded border inline-flex items-center gap-1 transition-colors cursor-pointer"
              style={{
                backgroundColor: 'var(--accent-mishiko-bg)',
                borderColor: 'var(--accent-mishiko-border)',
                color: 'var(--accent-mishiko)',
              }}
              title="この条文には施行予定（mishiko）の改正があります"
            >
              <Sparkles className="w-3 h-3" />
              <span>
                施行予定あり
                {article.mishiko_summary?.in_force_date
                  ? ` (${article.mishiko_summary.in_force_date})`
                  : ''}
              </span>
            </button>
          )}

          <span
            className="hidden md:inline-flex items-center gap-1 font-mono-ide"
            style={{ color: 'var(--accent-ref)' }}
            title="この条文内の参照リンク数"
          >
            <Link2 className="w-3 h-3" />
            {article.outgoing_refs.length}
          </span>
          <span
            className="hidden md:inline-flex items-center gap-1 font-mono-ide"
            style={{ color: 'var(--accent-def)' }}
            title="この条文で使用・定義されている用語数"
          >
            <BookOpen className="w-3 h-3" />
            {uniqueDefCount}
          </span>

          <CitationCopyMenu options={citationOptions} />
        </div>
      </div>

      {/* Subtle Reading Progress Hairline */}
      <div
        className="h-[2px] w-full shrink-0 no-print"
        style={{ backgroundColor: 'var(--border-subtle)' }}
      >
        <div
          className="h-full transition-[width] duration-100"
          style={{
            width: `${readProgress}%`,
            backgroundColor: 'var(--accent-primary)',
          }}
        />
      </div>

      {/* Main Statutory Code Canvas */}
      <div
        className="flex-1 overflow-y-auto"
        style={{ backgroundColor: 'var(--bg-canvas)' }}
        onScroll={(e) => {
          const el = e.currentTarget;
          const maxScroll = el.scrollHeight - el.clientHeight;
          setReadProgress(maxScroll > 4 ? Math.min(100, (el.scrollTop / maxScroll) * 100) : 0);
          if (activeLegalTerm) setActiveLegalTerm(null);
        }}
      >
        {/* Subtle File Metadata Strip */}
        <div
          className="px-5 py-2.5 border-b flex items-center justify-between flex-wrap gap-2 text-[11px]"
          style={{
            borderColor: 'var(--border-subtle)',
            backgroundColor: 'var(--bg-gutter)',
          }}
        >
          <div className="flex items-center gap-2 min-w-0">
            <span
              className="px-1.5 py-0.5 rounded font-medium text-[10px]"
              style={{
                backgroundColor: 'var(--bg-hover)',
                color: 'var(--text-secondary)',
              }}
            >
              {article.law.kind_label}
            </span>
            <span className="font-semibold" style={{ color: 'var(--text-primary)' }}>
              {article.law.title}
            </span>
            <span style={{ color: 'var(--text-muted)' }}>
              {article.law.law_num}
            </span>
          </div>

          <div
            className="flex items-center gap-3 font-mono-ide text-[10.5px]"
            style={{ color: 'var(--text-muted)' }}
          >
            {article.in_force_date && <span>施行日: {article.in_force_date}</span>}
            {article.commit_sha && (
              <span title={`Commit ${article.commit_sha}`}>
                @{article.commit_sha.slice(0, 7)}
              </span>
            )}
          </div>
        </div>

        {/* Statutory Lines */}
        <div className="py-3 pb-16">
          {article.paragraphs.map((para) => {
            const blameInfo = blameByLine.get(para.line_no);
            const isSameCommitAsPrev =
              blameInfo !== undefined && blameInfo.commit_sha === prevBlameSha;
            if (blameInfo && para.kind !== 'blank') {
              prevBlameSha = blameInfo.commit_sha;
            }

            const isHighlighted =
              (highlightLine !== null && para.line_no === highlightLine) ||
              (highlightPara !== null && para.para_num === highlightPara && para.kind === 'paragraph') ||
              (selectedLine !== null && para.line_no === selectedLine);

            const isHeading = para.kind === 'heading';
            const isBlank = para.kind === 'blank';

            // Visually strip Markdown `# ` / `## ` prefix on chapter/section headings
            // while shifting span/paren offsets safely in code-point space if any exist
            const mdHeadingMatch = isHeading ? para.text.match(/^(#{1,6}\s+)(.*)$/) : null;
            const isChapterHeading = Boolean(mdHeadingMatch);
            let displayText = para.text;
            let displaySpans = para.spans;
            let displayParens = para.parens;
            if (mdHeadingMatch) {
              const prefixLen = Array.from(mdHeadingMatch[1]).length;
              displayText = mdHeadingMatch[2];
              if (para.spans.length > 0) {
                displaySpans = para.spans
                  .filter((s) => s.start >= prefixLen)
                  .map((s) => ({ ...s, start: s.start - prefixLen, end: s.end - prefixLen }));
              }
              if (para.parens.length > 0) {
                displayParens = para.parens
                  .filter((p) => p.start >= prefixLen)
                  .map((p) => ({ ...p, start: p.start - prefixLen, end: p.end - prefixLen }));
              }
            }

            const lineExpansions = junyoByLine.get(para.line_no) || [];
            const lineNotes = notesByLine.get(para.line_no) || [];
            const primaryNoteStyle = lineNotes.length > 0 ? getNoteColorStyle(lineNotes[0].color) : null;
            const isEditingThisLine = editingNote?.lineNo === para.line_no;
            const canCopyPara = !isBlank && !isChapterHeading && !isHeading;
            const canAnnotate = Boolean(notes) && !isBlank;
            const isParaCopied = copiedParaLine === para.line_no;

            return (
              <div key={para.line_no}>
                <div
                  ref={
                    (highlightLine !== null && para.line_no === highlightLine) ||
                    (highlightPara !== null &&
                      para.para_num === highlightPara &&
                      para.kind === 'paragraph')
                      ? highlightRowRef
                      : null
                  }
                  className="flex items-stretch group transition-colors"
                  style={{
                    backgroundColor: primaryNoteStyle
                      ? primaryNoteStyle.bg
                      : isHighlighted
                        ? 'var(--line-highlight)'
                        : 'transparent',
                    borderLeft: primaryNoteStyle
                      ? `3px solid ${primaryNoteStyle.color}`
                      : isHighlighted
                        ? '2.5px solid var(--line-highlight-border)'
                        : '2.5px solid transparent',
                  }}
                >
                {/* Inline Git Blame Gutter */}
                {showBlame && !article.as_of_date && (
                  <div
                    className="w-[168px] shrink-0 border-r flex items-stretch select-none"
                    style={{
                      backgroundColor: 'var(--bg-gutter)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    {isBlank ? (
                      <div className="w-full" />
                    ) : blameInfo ? (
                      <button
                        type="button"
                        onClick={() => onInspectBlameCommit(blameInfo.commit_sha)}
                        title={
                          `${blameInfo.amending_laws.join(' / ') || blameInfo.summary || blameInfo.author}\n` +
                          `施行日: ${blameInfo.in_force || '不明'}\n` +
                          `公布日: ${blameInfo.promulgated || '不明'}\n` +
                          `SHA: ${blameInfo.commit_sha.slice(0, 10)}\nクリックでこの改正の差分を見る`
                        }
                        className="w-full flex items-center gap-1.5 pr-2 text-left transition-colors cursor-pointer hover:bg-white/5"
                      >
                        <span
                          className="w-[3px] self-stretch shrink-0"
                          style={{
                            backgroundColor: getBlameRecencyColor(
                              blameInfo.in_force,
                              blameInfo.is_initial_egov
                            ),
                            opacity: isSameCommitAsPrev ? 0.45 : 1,
                          }}
                        />
                        {!isSameCommitAsPrev ? (
                          <div className="flex items-center justify-between gap-1.5 flex-1 min-w-0 py-1 font-mono-ide text-[10.5px]">
                            <span
                              className="shrink-0"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {formatYear(blameInfo.in_force)}
                            </span>
                            <span
                              className="truncate"
                              style={{
                                color: blameInfo.is_initial_egov
                                  ? 'var(--text-muted)'
                                  : 'var(--text-secondary)',
                              }}
                            >
                              {shortenAmendingLaw(blameInfo)}
                            </span>
                          </div>
                        ) : (
                          <div
                            className="flex-1 py-1 font-mono-ide text-[10px] opacity-25 pl-1"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            │
                          </div>
                        )}
                      </button>
                    ) : (
                      <div
                        className="w-full px-2 py-1 font-mono-ide text-[10px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {blameLoading ? '…' : ''}
                      </div>
                    )}
                  </div>
                )}

                {/* Line Number Gutter */}
                <button
                  type="button"
                  onClick={() =>
                    setSelectedLine((prev) => (prev === para.line_no ? null : para.line_no))
                  }
                  className="w-11 shrink-0 pr-2.5 pl-1 py-1 text-right font-mono-ide text-[11px] select-none border-r cursor-pointer"
                  style={{
                    backgroundColor: 'var(--bg-gutter)',
                    borderColor: 'var(--border-subtle)',
                    color: isHighlighted ? 'var(--accent-ref)' : 'var(--text-muted)',
                  }}
                >
                  {para.line_no}
                </button>

                {/* Statutory Prose Column */}
                <div
                  className={`relative flex-1 min-w-0 pr-16 ${
                    isBlank ? 'py-1.5' : isHeading ? 'pt-3 pb-2' : 'py-1'
                  }`}
                  style={{
                    paddingLeft: `${1.25 + Math.min(para.indent_level, 4) * 1.4}rem`,
                  }}
                >
                  {(canAnnotate || canCopyPara) && (
                    <div className="absolute right-2 top-1.5 flex items-center gap-1">
                      {canAnnotate && (
                        <button
                          type="button"
                          onClick={() =>
                            setEditingNote((curr) =>
                              curr?.lineNo === para.line_no
                                ? null
                                : {
                                    lineNo: para.line_no,
                                    paraNum: para.para_num,
                                    quoteText: displayText.slice(0, 240),
                                    existing: lineNotes[0] ?? null,
                                  }
                            )
                          }
                          aria-label={
                            lineNotes.length > 0 ? 'メモ・マーカーを編集' : 'メモ・マーカーを追加'
                          }
                          title={
                            lineNotes.length > 0
                              ? 'この行のメモ・マーカーを編集'
                              : 'この行にハイライトマーカー・メモを追加'
                          }
                          className={`p-1 rounded border transition-opacity cursor-pointer ${
                            lineNotes.length > 0 || isEditingThisLine
                              ? 'opacity-100'
                              : 'opacity-0 group-hover:opacity-100 focus:opacity-100'
                          }`}
                          style={{
                            backgroundColor: primaryNoteStyle
                              ? primaryNoteStyle.bg
                              : 'var(--bg-elevated)',
                            borderColor: primaryNoteStyle
                              ? primaryNoteStyle.border
                              : 'var(--border-default)',
                            color: primaryNoteStyle ? primaryNoteStyle.color : 'var(--text-muted)',
                          }}
                        >
                          <Highlighter className="w-3 h-3" />
                        </button>
                      )}
                      {canCopyPara && (
                        <button
                          type="button"
                          onClick={() =>
                            handleCopyParagraphCitation(para.line_no, para.para_num, displayText)
                          }
                          title={
                            isParaCopied
                              ? '項引用をコピーしました'
                              : para.para_num
                                ? `第${para.para_num}項を引用コピー`
                                : 'この行を引用コピー'
                          }
                          className={`p-1 rounded border transition-opacity cursor-pointer ${
                            isParaCopied
                              ? 'opacity-100'
                              : 'opacity-0 group-hover:opacity-100 focus:opacity-100'
                          }`}
                          style={{
                            backgroundColor: 'var(--bg-elevated)',
                            borderColor: isParaCopied
                              ? 'color-mix(in srgb, var(--diff-add-text) 55%, transparent)'
                              : 'var(--border-default)',
                            color: isParaCopied ? 'var(--diff-add-text)' : 'var(--text-muted)',
                          }}
                        >
                          {isParaCopied ? (
                            <Check className="w-3 h-3" />
                          ) : (
                            <Copy className="w-3 h-3" />
                          )}
                        </button>
                      )}
                    </div>
                  )}
                  {isBlank ? (
                    <div className="h-2" />
                  ) : isChapterHeading ? (
                    <div
                      className="max-w-[82ch] flex items-center gap-2 pb-1.5 mb-0.5 border-b"
                      style={{
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <span
                        className="font-mono-ide text-[10px] px-1.5 py-0.5 rounded shrink-0 select-none"
                        style={{
                          backgroundColor: 'var(--bg-hover)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        章節
                      </span>
                      <span
                        className="legal-prose text-[13.5px] font-semibold tracking-wide"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        <AnnotatedText
                          text={displayText}
                          spans={displaySpans}
                          parens={displayParens}
                          parenMode="normal"
                          onHoverSpan={handleHoverSpan}
                          onLeaveSpan={handleLeaveSpan}
                          onClickRef={(span, toSide) => {
                            setActiveHover(null);
                            onJumpRef(span, toSide);
                          }}
                          onClickDef={(span, toSide) => {
                            setActiveHover(null);
                            onJumpDef(span, toSide);
                          }}
                        />
                      </span>
                    </div>
                  ) : (
                    <div
                      className={
                        isHeading
                          ? 'legal-prose-reader-heading font-bold tracking-tight'
                          : 'legal-prose-reader'
                      }
                      style={{ color: 'var(--text-primary)' }}
                    >
                      {para.kind === 'paragraph' &&
                        para.para_num !== null &&
                        para.para_num >= 2 && (
                          <span
                            className="inline-block mr-2 px-1.5 py-0 rounded font-mono-ide text-[10.5px] align-middle select-none"
                            style={{
                              backgroundColor: 'var(--bg-hover)',
                              color: 'var(--text-muted)',
                            }}
                          >
                            §{para.para_num}
                          </span>
                        )}
                      <AnnotatedText
                        text={displayText}
                        spans={displaySpans}
                        parens={displayParens}
                        parenMode={isHeading ? 'normal' : parenMode}
                        okuriganaMode={readerPrefs?.okurigana_mode ?? 'original'}
                        legalTermsGuide={
                          !isHeading && Boolean(readerPrefs?.legal_terms_guide)
                        }
                        onHoverSpan={handleHoverSpan}
                        onLeaveSpan={handleLeaveSpan}
                        onHoverLegalTerm={handleHoverLegalTerm}
                        onLeaveLegalTerm={handleLeaveLegalTerm}
                        onClickRef={(span, toSide) => {
                          setActiveHover(null);
                          setActiveLegalTerm(null);
                          onJumpRef(span, toSide);
                        }}
                        onClickDef={(span, toSide) => {
                          setActiveHover(null);
                          setActiveLegalTerm(null);
                          onJumpDef(span, toSide);
                        }}
                      />
                    </div>
                  )}
                </div>
                </div>

                {/* Inline Highlight Memo Pills & Editor directly below paragraph */}
                {notes && (lineNotes.length > 0 || isEditingThisLine) && (
                  <div className="flex items-stretch">
                    {showBlame && !article.as_of_date && (
                      <div
                        className="w-[168px] shrink-0 border-r"
                        style={{
                          backgroundColor: 'var(--bg-gutter)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      />
                    )}
                    <div
                      className="w-11 shrink-0 border-r"
                      style={{
                        backgroundColor: 'var(--bg-gutter)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    />
                    <div className="flex-1 min-w-0 pl-5 pr-6">
                      {!isEditingThisLine && lineNotes.length > 0 && (
                        <InlineNotePillRow
                          notes={lineNotes}
                          onEdit={(note) =>
                            setEditingNote({
                              lineNo: para.line_no,
                              paraNum: para.para_num,
                              quoteText: displayText.slice(0, 240),
                              existing: note,
                            })
                          }
                        />
                      )}
                      {isEditingThisLine && editingNote && (
                        <InlineNoteEditor
                          existing={editingNote.existing}
                          projects={notes.projects}
                          defaultProjectId={notes.activeProjectId}
                          lineNo={para.line_no}
                          paraNum={para.para_num}
                          quoteText={editingNote.quoteText}
                          onSave={async (draft) => {
                            if (editingNote.existing) {
                              await notes.updateAnnotation(editingNote.existing.id, {
                                project_id: draft.projectId,
                                color: draft.color,
                                memo: draft.memo,
                                tags: draft.tags,
                              });
                            } else {
                              const artLabel = formatArticleLabel(
                                article.article_num,
                                article.file
                              );
                              await notes.createAnnotation({
                                project_id: draft.projectId,
                                target_kind: 'article',
                                law_path: article.law.law_path,
                                file: article.file,
                                target_title: `${article.law.title} ${artLabel}`,
                                line_no: para.line_no,
                                para_num: para.para_num,
                                quote_text: editingNote.quoteText,
                                memo: draft.memo,
                                color: draft.color,
                                tags: draft.tags,
                              });
                            }
                            setEditingNote(null);
                          }}
                          onDelete={
                            editingNote.existing
                              ? async (id) => {
                                  await notes.deleteAnnotation(id);
                                  setEditingNote(null);
                                }
                              : undefined
                          }
                          onCancel={() => setEditingNote(null)}
                        />
                      )}
                    </div>
                  </div>
                )}

                {/* Inline Junyo Macro Expansion Cards directly below source paragraph */}
                {lineExpansions.length > 0 && (
                  <div className="flex items-stretch">
                    {showBlame && !article.as_of_date && (
                      <div
                        className="w-[168px] shrink-0 border-r"
                        style={{
                          backgroundColor: 'var(--bg-gutter)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      />
                    )}
                    <div
                      className="w-11 shrink-0 border-r"
                      style={{
                        backgroundColor: 'var(--bg-gutter)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    />
                    <div className="flex-1 min-w-0 pl-5 pr-6 py-1 space-y-1.5">
                      {lineExpansions.map((exp) => (
                        <JunyoExpansionCard
                          key={exp.id}
                          expansion={exp}
                          expanded={expandedJunyoIds.has(exp.id)}
                          onToggle={() => toggleSingleJunyo(exp.id)}
                          onOpenTarget={handleOpenJunyoTarget}
                        />
                      ))}
                    </div>
                  </div>
                )}
              </div>
            );
          })}

          {/* Fallback for any expansions whose line_no did not match a rendered paragraph */}
          {orphanJunyo.length > 0 && (
            <div className="px-6 pt-3 space-y-2">
              {orphanJunyo.map((exp) => (
                <JunyoExpansionCard
                  key={exp.id}
                  expansion={exp}
                  expanded={expandedJunyoIds.has(exp.id)}
                  onToggle={() => toggleSingleJunyo(exp.id)}
                  onOpenTarget={handleOpenJunyoTarget}
                />
              ))}
            </div>
          )}
        </div>
      </div>

      {/* Floating Reference / Definition Hover Popover */}
      <HoverPopover
        hover={activeHover}
        onMouseEnterPopover={handleEnterPopover}
        onMouseLeavePopover={handleLeavePopover}
        onJumpRef={(span, toSide) => {
          setActiveHover(null);
          onJumpRef(span, toSide);
        }}
        onJumpDef={(span, toSide) => {
          setActiveHover(null);
          onJumpDef(span, toSide);
        }}
      />

      {/* Floating Legal Term Explanation Popover */}
      <LegalTermPopover
        hover={activeLegalTerm}
        onMouseEnterPopover={handleEnterLegalTermPopover}
        onMouseLeavePopover={handleLeaveLegalTermPopover}
        onDismiss={() => {
          if (termOpenTimerRef.current) {
            window.clearTimeout(termOpenTimerRef.current);
            termOpenTimerRef.current = null;
          }
          setActiveLegalTerm(null);
        }}
      />
    </div>
  );
}
