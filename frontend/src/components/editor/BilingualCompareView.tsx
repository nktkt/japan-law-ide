import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  BookOpen,
  Check,
  Copy,
  Database,
  ExternalLink,
  FileCode2,
  Globe,
  Languages,
  Loader2,
  Scale,
  Search,
  Sparkles,
  X,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  ArticleResponse,
  BilingualArticleResponse,
  BilingualGlossaryTerm,
  BilingualSubMode,
  ComparativeJurisdiction,
  ComparativePreset,
  ComparativeProvisionResponse,
  ComparativeSearchHit,
  NavLocation,
} from '../../types/api';
import { formatArticleLabel, safeHttpUrl } from '../../utils/format';

interface BilingualCompareViewProps {
  lawPath: string;
  lawTitle: string;
  file: string;
  article: ArticleResponse | null;
  initialSubMode?: BilingualSubMode;
  subModeSignal?: number;
  onOpenArticle: (loc: NavLocation, targetPane?: 'current' | 'side') => void;
  onSwitchToCode: () => void;
  onAskAiTranslate?: () => void;
}

async function copyToClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // fallback
  }
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

function escapeRegExp(str: string): string {
  return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function renderJapaneseWithGlossary(
  text: string,
  terms: BilingualGlossaryTerm[],
  activeTermJa: string | null,
  onHoverTerm: (ja: string | null) => void,
  onClickTerm: (ja: string) => void
): React.ReactNode {
  if (!text || terms.length === 0) return text;

  // Build non-overlapping longest-first regex from top matched terms
  const candidates = terms
    .filter((t) => t.ja && t.ja.length >= 2)
    .slice(0, 45)
    .sort((a, b) => b.ja.length - a.ja.length);

  if (candidates.length === 0) return text;

  const termMap = new Map<string, BilingualGlossaryTerm>();
  for (const t of candidates) {
    if (!termMap.has(t.ja)) termMap.set(t.ja, t);
  }

  const pattern = new RegExp(
    `(${Array.from(termMap.keys()).map(escapeRegExp).join('|')})`,
    'g'
  );

  const parts = text.split(pattern);
  if (parts.length === 1) return text;

  return parts.map((part, idx) => {
    const matched = termMap.get(part);
    if (!matched) {
      return <React.Fragment key={idx}>{part}</React.Fragment>;
    }
    const isActive = activeTermJa === matched.ja;
    return (
      <mark
        key={idx}
        onMouseEnter={() => onHoverTerm(matched.ja)}
        onMouseLeave={() => onHoverTerm(null)}
        onClick={() => onClickTerm(matched.ja)}
        title={`${matched.ja} → ${matched.en}${matched.category ? ` [${matched.category}]` : ''}`}
        className={`cursor-pointer ${isActive ? 'glossary-mark-active' : 'glossary-mark'}`}
      >
        {part}
      </mark>
    );
  });
}

function getJurisdictionFlag(
  jurisdictionId: string,
  jurisdictions: ComparativeJurisdiction[]
): string {
  const found = jurisdictions.find((j) => j.id === jurisdictionId);
  if (found?.flag) return found.flag;
  const fallbacks: Record<string, string> = {
    'united-states': '🇺🇸',
    'european-union': '🇪🇺',
    germany: '🇩🇪',
    'united-kingdom': '🇬🇧',
    france: '🇫🇷',
    'south-korea': '🇰🇷',
    singapore: '🇸🇬',
    japan: '🇯🇵',
    canada: '🇨🇦',
    australia: '🇦🇺',
  };
  return fallbacks[jurisdictionId] || '🌐';
}

export function BilingualCompareView({
  lawPath,
  lawTitle,
  file,
  article,
  initialSubMode = 'jpen',
  subModeSignal = 0,
  onOpenArticle,
  onSwitchToCode,
  onAskAiTranslate,
}: BilingualCompareViewProps) {
  const [subMode, setSubMode] = useState<BilingualSubMode>(initialSubMode);

  // Sync subMode when Command Palette explicitly triggers a subMode switch
  const lastSignalRef = useRef(subModeSignal);
  useEffect(() => {
    if (subModeSignal !== lastSignalRef.current) {
      lastSignalRef.current = subModeSignal;
      setSubMode(initialSubMode);
    }
  }, [subModeSignal, initialSubMode]);

  // --- Sub-Mode 1: Bilingual JP/EN state ---
  const [bilingual, setBilingual] = useState<BilingualArticleResponse | null>(null);
  const [bilingualLoading, setBilingualLoading] = useState(false);
  const [bilingualError, setBilingualError] = useState<string | null>(null);
  const [glossaryFilter, setGlossaryFilter] = useState('');
  const [hoveredTermJa, setHoveredTermJa] = useState<string | null>(null);
  const [pinnedTermJa, setPinnedTermJa] = useState<string | null>(null);
  const [copiedTermJa, setCopiedTermJa] = useState<string | null>(null);

  const activeHighlightTerm = hoveredTermJa || pinnedTermJa;

  // Fetch bilingual data for active article
  useEffect(() => {
    const controller = new AbortController();
    setBilingualLoading(true);
    setBilingualError(null);
    setHoveredTermJa(null);
    setPinnedTermJa(null);

    api
      .getBilingualArticle(lawPath, file, controller.signal)
      .then((res) => setBilingual(res))
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setBilingualError(err?.message || '日英対訳データの取得に失敗しました');
          setBilingual(null);
        }
      })
      .finally(() => {
        if (!controller.signal.aborted) setBilingualLoading(false);
      });

    return () => controller.abort();
  }, [lawPath, file]);

  const filteredGlossary = useMemo(() => {
    const terms = bilingual?.glossary_terms || [];
    const q = glossaryFilter.trim().toLowerCase();
    if (!q) return terms;
    return terms.filter(
      (t) =>
        t.ja.toLowerCase().includes(q) ||
        t.en.toLowerCase().includes(q) ||
        (t.reading && t.reading.toLowerCase().includes(q)) ||
        (t.category && t.category.toLowerCase().includes(q))
    );
  }, [bilingual, glossaryFilter]);

  // --- Sub-Mode 2: Comparative Global Law state ---
  const [presets, setPresets] = useState<ComparativePreset[]>([]);
  const [presetsLoading, setPresetsLoading] = useState(false);
  const [jurisdictions, setJurisdictions] = useState<ComparativeJurisdiction[]>([]);
  const [selectedJurisdiction, setSelectedJurisdiction] = useState('');
  const [searchQuery, setSearchQuery] = useState('');
  const [searchHits, setSearchHits] = useState<ComparativeSearchHit[]>([]);
  const [searchSummary, setSearchSummary] = useState('');
  const [searchLoading, setSearchLoading] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [showSearchHits, setShowSearchHits] = useState(false);

  const [activePreset, setActivePreset] = useState<ComparativePreset | null>(null);
  const [provision, setProvision] = useState<ComparativeProvisionResponse | null>(null);
  const [provisionLoading, setProvisionLoading] = useState(false);
  const [provisionError, setProvisionError] = useState<string | null>(null);
  const [copiedForeign, setCopiedForeign] = useState(false);
  const [showNotes, setShowNotes] = useState(true);

  // Load comparative presets & jurisdictions once comparative tab is entered
  useEffect(() => {
    if (subMode !== 'comparative') return;
    let cancelled = false;

    if (presets.length === 0) {
      setPresetsLoading(true);
      api
        .getComparativePresets()
        .then((res) => {
          if (!cancelled) setPresets(res.presets || []);
        })
        .catch(() => {})
        .finally(() => {
          if (!cancelled) setPresetsLoading(false);
        });
    }

    if (jurisdictions.length === 0) {
      api
        .getComparativeJurisdictions()
        .then((res) => {
          if (!cancelled) setJurisdictions(res.jurisdictions || []);
        })
        .catch(() => {});
    }

    return () => {
      cancelled = true;
    };
  }, [subMode, presets.length, jurisdictions.length]);

  const loadProvision = useCallback(async (path: string) => {
    if (!path) return;
    setProvisionLoading(true);
    setProvisionError(null);
    setShowSearchHits(false);
    try {
      const res = await api.getComparativeProvision({ path });
      setProvision(res);
    } catch (err) {
      setProvisionError(
        err instanceof Error ? err.message : '外国法条文の取得に失敗しました'
      );
      setProvision(null);
    } finally {
      setProvisionLoading(false);
    }
  }, []);

  // Auto-match preset when entering comparative mode if active JP article matches a preset and no provision is loaded yet
  useEffect(() => {
    if (subMode !== 'comparative' || presets.length === 0 || provision || provisionLoading) {
      return;
    }
    const matching = presets.find((p) => p.jp_law_path === lawPath && p.jp_file === file);
    if (matching) {
      setActivePreset(matching);
      setSelectedJurisdiction(matching.foreign_jurisdiction);
      loadProvision(matching.foreign_provision_path);
    }
  }, [subMode, presets, lawPath, file, provision, provisionLoading, loadProvision]);

  const handleSelectPreset = (preset: ComparativePreset) => {
    setActivePreset(preset);
    setShowNotes(true);
    setSelectedJurisdiction(preset.foreign_jurisdiction);
    loadProvision(preset.foreign_provision_path);

    if (preset.jp_law_path !== lawPath || preset.jp_file !== file) {
      onOpenArticle(
        {
          kind: 'article',
          lawPath: preset.jp_law_path,
          lawTitle: preset.jp_label.split(/\s+/)[0] || undefined,
          file: preset.jp_file,
          mode: 'bilingual',
        },
        'current'
      );
    }
  };

  const handleSearchComparative = async (e?: React.FormEvent) => {
    if (e) e.preventDefault();
    const q = searchQuery.trim();
    if (!q) return;
    setSearchLoading(true);
    setSearchError(null);
    setShowSearchHits(true);
    try {
      const res = await api.searchComparative({
        q,
        jurisdiction: selectedJurisdiction || undefined,
        limit: 25,
      });
      setSearchHits(res.items || []);
      setSearchSummary(res.summary || '');
      if (res.offline_error) {
        setSearchError(res.offline_error);
      }
    } catch (err) {
      setSearchError(err instanceof Error ? err.message : '外国法の検索に失敗しました');
      setSearchHits([]);
    } finally {
      setSearchLoading(false);
    }
  };

  const handleCopyForeign = async () => {
    if (!provision?.raw_text) return;
    const ok = await copyToClipboard(provision.raw_text);
    if (ok) {
      setCopiedForeign(true);
      window.setTimeout(() => setCopiedForeign(false), 1800);
    }
  };

  const handleCopyTerm = async (term: BilingualGlossaryTerm) => {
    const ok = await copyToClipboard(`${term.ja} (${term.en})`);
    if (ok) {
      setCopiedTermJa(term.ja);
      window.setTimeout(() => {
        setCopiedTermJa((cur) => (cur === term.ja ? null : cur));
      }, 1500);
    }
  };

  const nonEmptyPairs = useMemo(() => {
    if (!bilingual?.pairs) return [];
    return bilingual.pairs.filter(
      (p) => p.ja_text.trim().length > 0 || Boolean(p.en_text && p.en_text.trim().length > 0)
    );
  }, [bilingual]);

  const jpLines = useMemo(() => {
    if (article?.paragraphs && article.paragraphs.length > 0) {
      return article.paragraphs.map((p) => ({
        line_no: p.line_no,
        para_num: p.para_num,
        text: p.text,
        kind: p.kind,
      }));
    }
    if (bilingual?.pairs && bilingual.pairs.length > 0) {
      return bilingual.pairs.map((p) => ({
        line_no: p.line_no,
        para_num: p.para_num ?? null,
        text: p.ja_text,
        kind: p.para_num === null || p.para_num === undefined ? 'heading' : 'paragraph',
      }));
    }
    return [];
  }, [article, bilingual]);

  const foreignLines = useMemo(() => {
    if (!provision) return [];
    if (provision.lines && provision.lines.length > 0) return provision.lines;
    return provision.raw_text ? provision.raw_text.split('\n') : [];
  }, [provision]);

  const displayArtLabel = formatArticleLabel(
    bilingual?.article_num || article?.article_num || '',
    file
  );

  return (
    <div
      className="flex-1 min-h-0 flex flex-col overflow-hidden"
      style={{ backgroundColor: 'var(--bg-canvas)' }}
      data-testid="bilingual-compare-view"
    >
      {/* Top Sub-Mode Switcher Bar */}
      <div
        className="px-4 py-2 border-b flex items-center justify-between gap-2 flex-wrap shrink-0 select-none"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderColor: 'var(--border-default)',
        }}
      >
        <div className="flex items-center gap-2 min-w-0">
          <div
            className="inline-flex items-center rounded-lg border p-0.5 text-xs"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
            }}
          >
            <button
              type="button"
              onClick={() => setSubMode('jpen')}
              className="px-2.5 py-1 rounded-md flex items-center gap-1.5 whitespace-nowrap cursor-pointer transition-colors"
              style={{
                backgroundColor:
                  subMode === 'jpen' ? 'var(--accent-bilingual-bg)' : 'transparent',
                color: subMode === 'jpen' ? 'var(--accent-bilingual)' : 'var(--text-muted)',
                fontWeight: subMode === 'jpen' ? 600 : 400,
              }}
            >
              <Languages className="w-3.5 h-3.5" />
              <span>日英対訳 (JP / EN)</span>
            </button>

            <button
              type="button"
              onClick={() => setSubMode('comparative')}
              className="px-2.5 py-1 rounded-md flex items-center gap-1.5 whitespace-nowrap cursor-pointer transition-colors"
              style={{
                backgroundColor:
                  subMode === 'comparative' ? 'var(--accent-bilingual-bg)' : 'transparent',
                color:
                  subMode === 'comparative' ? 'var(--accent-bilingual)' : 'var(--text-muted)',
                fontWeight: subMode === 'comparative' ? 600 : 400,
              }}
            >
              <Globe className="w-3.5 h-3.5" />
              <span>比較法スプリット (Global Law)</span>
            </button>
          </div>
        </div>

        {/* Right Action Controls */}
        <div className="flex items-center gap-1.5 shrink-0">
          {subMode === 'jpen' && (
            <>
              {onAskAiTranslate && (
                <button
                  type="button"
                  onClick={onAskAiTranslate}
                  className="h-7 px-2.5 rounded-md border text-[11.5px] font-semibold flex items-center gap-1.5 cursor-pointer transition-colors whitespace-nowrap"
                  style={{
                    backgroundColor: 'var(--accent-ai-bg)',
                    borderColor: 'var(--accent-ai-border)',
                    color: 'var(--accent-ai)',
                  }}
                >
                  <Sparkles className="w-3.5 h-3.5" />
                  <span>AI で全文英訳</span>
                </button>
              )}
              {bilingual?.jlt_search_url && (
                <a
                  href={bilingual.jlt_search_url}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="h-7 px-2.5 rounded-md border text-[11.5px] font-medium flex items-center gap-1.5 hover:opacity-85 whitespace-nowrap"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-secondary)',
                  }}
                  title="法務省 日本法令外国語訳データベースシステム (JLT) で検索"
                >
                  <ExternalLink className="w-3 h-3" />
                  <span>日本法令外国語訳 (JLT)</span>
                </a>
              )}
            </>
          )}

          <button
            type="button"
            onClick={onSwitchToCode}
            className="h-7 px-2 rounded-md border text-[11px] flex items-center gap-1 cursor-pointer hover:opacity-85 whitespace-nowrap"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
            title="通常の条文コードビューへ戻る"
          >
            <FileCode2 className="w-3 h-3" />
            <span>本文ビュー</span>
          </button>
        </div>
      </div>

      {/* ================================================================= */}
      {/* SUB-MODE 1: 日英対訳 (JP / EN)                                     */}
      {/* ================================================================= */}
      {subMode === 'jpen' ? (
        <div className="flex-1 min-h-0 overflow-y-auto">
          {bilingualLoading ? (
            <div
              className="h-full flex items-center justify-center gap-2 text-xs py-16"
              style={{ color: 'var(--text-muted)' }}
            >
              <Loader2 className="w-4 h-4 animate-spin" />
              <span>日英対訳・MOJ 法令用語グロッサリーを読み込み中…</span>
            </div>
          ) : bilingualError ? (
            <div className="p-8 text-center space-y-2">
              <div className="text-sm font-semibold" style={{ color: 'var(--diff-del-text)' }}>
                対訳データを読み込めませんでした
              </div>
              <p className="text-xs" style={{ color: 'var(--text-muted)' }}>
                {bilingualError}
              </p>
            </div>
          ) : bilingual ? (
            <div className="max-w-6xl mx-auto p-4 sm:p-5 space-y-5">
              {/* Article Bilingual Header Card */}
              <div
                className="rounded-xl border p-4 space-y-2.5"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <div className="flex items-start justify-between gap-3 flex-wrap">
                  <div className="space-y-1 min-w-0">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span
                        className="px-2 py-0.5 rounded-full border text-[10.5px] font-semibold"
                        style={
                          bilingual.has_official_translation
                            ? {
                                backgroundColor: 'var(--note-emerald-bg)',
                                borderColor: 'var(--note-emerald-border)',
                                color: 'var(--note-emerald)',
                              }
                            : {
                                backgroundColor: 'var(--accent-bilingual-bg)',
                                borderColor: 'var(--accent-bilingual-border)',
                                color: 'var(--accent-bilingual)',
                              }
                        }
                      >
                        {bilingual.has_official_translation
                          ? '公式対訳収録'
                          : '法令用語グロッサリー対訳'}
                      </span>
                      {bilingual.translation_source && (
                        <span
                          className="text-[11px] font-mono-ide"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {bilingual.translation_source}
                        </span>
                      )}
                    </div>

                    <div className="flex items-baseline gap-2 flex-wrap">
                      <h2
                        className="text-base font-bold tracking-tight"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {bilingual.law_title} {displayArtLabel}
                      </h2>
                      {bilingual.caption && (
                        <span className="text-xs" style={{ color: 'var(--text-secondary)' }}>
                          {bilingual.caption}
                        </span>
                      )}
                    </div>

                    {(bilingual.law_title_en || bilingual.article_num_en || bilingual.caption_en) && (
                      <div
                        className="legal-prose-en text-[14.5px] flex items-baseline gap-2 flex-wrap"
                        style={{ color: 'var(--accent-bilingual)' }}
                      >
                        <span className="font-semibold">
                          {[bilingual.law_title_en, bilingual.article_num_en]
                            .filter(Boolean)
                            .join(' — ')}
                        </span>
                        {bilingual.caption_en && (
                          <span
                            className="text-[13px] italic"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            ({bilingual.caption_en})
                          </span>
                        )}
                      </div>
                    )}
                  </div>

                  <div className="flex items-center gap-2 text-[11px] font-mono-ide shrink-0">
                    <span
                      className="px-2 py-1 rounded-md border"
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      {bilingual.pairs.length} 行
                    </span>
                    <span
                      className="px-2 py-1 rounded-md border"
                      style={{
                        backgroundColor: 'var(--accent-def-bg)',
                        borderColor: 'color-mix(in srgb, var(--accent-def) 35%, transparent)',
                        color: 'var(--accent-def)',
                      }}
                    >
                      用語 {bilingual.glossary_terms.length} 件
                    </span>
                  </div>
                </div>
              </div>

              {/* Paragraph-by-Paragraph Aligned 2-Column Split */}
              <div
                className="rounded-xl border overflow-hidden"
                style={{
                  backgroundColor: 'var(--bg-elevated)',
                  borderColor: 'var(--border-default)',
                }}
              >
                {/* Sticky Header Row */}
                <div
                  className="grid grid-cols-1 lg:grid-cols-2 border-b text-[11px] font-semibold"
                  style={{
                    backgroundColor: 'var(--bg-surface)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  <div className="px-4 py-2 flex items-center justify-between lg:border-r" style={{ borderColor: 'var(--border-subtle)' }}>
                    <span className="flex items-center gap-1.5">
                      <span>🇯🇵</span>
                      <span>日本語原文（法令用語ホバー対応）</span>
                    </span>
                    {activeHighlightTerm && (
                      <span
                        className="text-[10.5px] px-1.5 py-0.5 rounded font-medium"
                        style={{
                          backgroundColor: 'var(--accent-def-bg)',
                          color: 'var(--accent-def)',
                        }}
                      >
                        ハイライト: {activeHighlightTerm}
                      </span>
                    )}
                  </div>
                  <div className="px-4 py-2 flex items-center justify-between border-t lg:border-t-0" style={{ borderColor: 'var(--border-subtle)' }}>
                    <span className="flex items-center gap-1.5">
                      <span>🇬🇧</span>
                      <span>
                        {bilingual.has_official_translation
                          ? 'English Translation（項対応対訳）'
                          : 'English Translation & Legal Glossary'}
                      </span>
                    </span>
                  </div>
                </div>

                {bilingual.has_official_translation ? (
                  <div className="divide-y" style={{ borderColor: 'var(--border-subtle)' }}>
                    {nonEmptyPairs.map((pair, idx) => {
                      const isHeading =
                        pair.ja_text.trim().startsWith('#') ||
                        (pair.para_num === null && idx === 0);
                      const cleanJa = pair.ja_text.replace(/^#{1,6}\s+/, '');
                      return (
                        <div
                          key={`${pair.line_no}-${idx}`}
                          className="grid grid-cols-1 lg:grid-cols-2"
                          style={{ borderColor: 'var(--border-subtle)' }}
                        >
                          {/* Japanese cell */}
                          <div
                            className="px-4 py-3 flex gap-3 lg:border-r"
                            style={{ borderColor: 'var(--border-subtle)' }}
                          >
                            <span
                              className="w-7 shrink-0 text-right font-mono-ide text-[11px] pt-1 select-none"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {pair.para_num !== null && pair.para_num !== undefined
                                ? `§${pair.para_num}`
                                : pair.line_no}
                            </span>
                            <div
                              className={`flex-1 min-w-0 legal-prose ${
                                isHeading ? 'text-[14px] font-bold' : 'text-[13.5px]'
                              }`}
                              style={{ color: 'var(--text-primary)' }}
                            >
                              {renderJapaneseWithGlossary(
                                cleanJa,
                                bilingual.glossary_terms,
                                activeHighlightTerm,
                                setHoveredTermJa,
                                (ja) => setPinnedTermJa((cur) => (cur === ja ? null : ja))
                              )}
                            </div>
                          </div>

                          {/* English cell */}
                          <div
                            className="px-4 py-3 flex gap-3 border-t lg:border-t-0"
                            style={{
                              borderColor: 'var(--border-subtle)',
                              backgroundColor: 'color-mix(in srgb, var(--bg-canvas) 45%, transparent)',
                            }}
                          >
                            <span
                              className="w-7 shrink-0 text-right font-mono-ide text-[11px] pt-1 select-none"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {pair.para_num !== null && pair.para_num !== undefined
                                ? `(${pair.para_num})`
                                : ''}
                            </span>
                            <div
                              className={`flex-1 min-w-0 legal-prose-en ${
                                isHeading ? 'text-[14px] font-semibold' : 'text-[14px]'
                              }`}
                              style={{
                                color: pair.en_text
                                  ? 'var(--text-primary)'
                                  : 'var(--text-muted)',
                              }}
                            >
                              {pair.en_text || '—'}
                            </div>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                ) : (
                  /* Non-curated article: full JP text on left + structured AI translate & inline glossary card on right */
                  <div className="grid grid-cols-1 lg:grid-cols-2">
                    <div
                      className="p-4 space-y-2.5 lg:border-r"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    >
                      {nonEmptyPairs.map((pair, idx) => {
                        const cleanJa = pair.ja_text.replace(/^#{1,6}\s+/, '');
                        return (
                          <div key={`${pair.line_no}-${idx}`} className="flex gap-3">
                            <span
                              className="w-7 shrink-0 text-right font-mono-ide text-[11px] pt-1 select-none"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {pair.para_num !== null && pair.para_num !== undefined
                                ? `§${pair.para_num}`
                                : pair.line_no}
                            </span>
                            <div
                              className="flex-1 min-w-0 legal-prose text-[13.5px]"
                              style={{ color: 'var(--text-primary)' }}
                            >
                              {renderJapaneseWithGlossary(
                                cleanJa,
                                bilingual.glossary_terms,
                                activeHighlightTerm,
                                setHoveredTermJa,
                                (ja) => setPinnedTermJa((cur) => (cur === ja ? null : ja))
                              )}
                            </div>
                          </div>
                        );
                      })}
                    </div>

                    <div
                      className="p-5 border-t lg:border-t-0 flex flex-col gap-4"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        backgroundColor: 'color-mix(in srgb, var(--bg-canvas) 55%, transparent)',
                      }}
                    >
                      <div
                        className="rounded-lg border p-4 space-y-3"
                        style={{
                          backgroundColor: 'var(--bg-surface)',
                          borderColor: 'var(--border-default)',
                        }}
                      >
                        <div className="flex items-center gap-2">
                          <Languages
                            className="w-4 h-4 shrink-0"
                            style={{ color: 'var(--accent-bilingual)' }}
                          />
                          <h3
                            className="text-xs font-bold"
                            style={{ color: 'var(--text-primary)' }}
                          >
                            この条文の全文英訳を生成 / 公式訳を確認
                          </h3>
                        </div>
                        <p
                          className="text-xs leading-relaxed"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          この条文は組み込み公式対訳セット外のため、法務省標準法令用語辞書（
                          {bilingual.glossary_terms.length}語一致）をベースに表示しています。
                          AI アシスタントで用語辞書準拠の英訳解説を生成するか、JLT 公式データベースを参照できます。
                        </p>
                        <div className="flex items-center gap-2 flex-wrap">
                          {onAskAiTranslate && (
                            <button
                              type="button"
                              onClick={onAskAiTranslate}
                              className="h-8 px-3 rounded-md text-xs font-semibold flex items-center gap-1.5 cursor-pointer hover:opacity-90"
                              style={{
                                backgroundColor: 'var(--accent-ai)',
                                color: '#ffffff',
                              }}
                            >
                              <Sparkles className="w-3.5 h-3.5" />
                              <span>AI でこの条文を英訳する</span>
                            </button>
                          )}
                          <a
                            href={bilingual.jlt_search_url}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="h-8 px-3 rounded-md border text-xs font-medium flex items-center gap-1.5 hover:opacity-85"
                            style={{
                              backgroundColor: 'var(--bg-canvas)',
                              borderColor: 'var(--border-default)',
                              color: 'var(--text-primary)',
                            }}
                          >
                            <ExternalLink className="w-3.5 h-3.5" />
                            <span>JLT で検索</span>
                          </a>
                        </div>
                      </div>

                      {bilingual.glossary_terms.length > 0 && (
                        <div className="space-y-2">
                          <div
                            className="text-[11px] font-semibold"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            検出された主要法令用語（ホバーで左本文をハイライト）
                          </div>
                          <div className="space-y-1">
                            {bilingual.glossary_terms.slice(0, 10).map((t) => {
                              const active = activeHighlightTerm === t.ja;
                              return (
                                <button
                                  key={t.ja}
                                  type="button"
                                  onMouseEnter={() => setHoveredTermJa(t.ja)}
                                  onMouseLeave={() => setHoveredTermJa(null)}
                                  onClick={() =>
                                    setPinnedTermJa((cur) => (cur === t.ja ? null : t.ja))
                                  }
                                  className="w-full text-left px-2.5 py-1.5 rounded-md border flex items-center justify-between gap-2 text-xs cursor-pointer transition-colors"
                                  style={{
                                    backgroundColor: active
                                      ? 'var(--accent-def-bg)'
                                      : 'var(--bg-surface)',
                                    borderColor: active
                                      ? 'var(--accent-def)'
                                      : 'var(--border-subtle)',
                                  }}
                                >
                                  <span
                                    className="font-semibold shrink-0"
                                    style={{ color: 'var(--text-primary)' }}
                                  >
                                    {t.ja}
                                  </span>
                                  <span
                                    className="legal-prose-en text-[12.5px] truncate"
                                    style={{ color: 'var(--accent-bilingual)' }}
                                  >
                                    {t.en}
                                  </span>
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      )}
                    </div>
                  </div>
                )}
              </div>

              {/* MOJ Standard Legal Glossary Section */}
              <div
                className="rounded-xl border p-4 space-y-3"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <div className="flex items-center justify-between gap-3 flex-wrap">
                  <div className="flex items-center gap-2">
                    <BookOpen className="w-4 h-4" style={{ color: 'var(--accent-def)' }} />
                    <h3
                      className="text-xs font-bold"
                      style={{ color: 'var(--text-primary)' }}
                    >
                      MOJ 法令用語日英対訳グロッサリー
                    </h3>
                    <span
                      className="font-mono-ide text-[10.5px] px-1.5 py-0.5 rounded"
                      style={{
                        backgroundColor: 'var(--accent-def-bg)',
                        color: 'var(--accent-def)',
                      }}
                    >
                      {filteredGlossary.length} / {bilingual.glossary_terms.length} 語
                    </span>
                    {pinnedTermJa && (
                      <button
                        type="button"
                        onClick={() => setPinnedTermJa(null)}
                        className="text-[10.5px] px-2 py-0.5 rounded-full border inline-flex items-center gap-1 cursor-pointer"
                        style={{
                          backgroundColor: 'var(--accent-def-bg)',
                          borderColor: 'var(--accent-def)',
                          color: 'var(--accent-def)',
                        }}
                      >
                        <span>固定中: {pinnedTermJa}</span>
                        <X className="w-3 h-3" />
                      </button>
                    )}
                  </div>

                  <div className="relative w-56 max-w-full">
                    <Search
                      className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
                      style={{ color: 'var(--text-muted)' }}
                    />
                    <input
                      type="text"
                      value={glossaryFilter}
                      onChange={(e) => setGlossaryFilter(e.target.value)}
                      placeholder="用語・英訳を絞り込み…"
                      className="w-full h-7 pl-8 pr-2.5 rounded-md border text-xs outline-none"
                      style={{
                        backgroundColor: 'var(--bg-input)',
                        borderColor: 'var(--border-default)',
                        color: 'var(--text-primary)',
                      }}
                    />
                  </div>
                </div>

                {filteredGlossary.length === 0 ? (
                  <div
                    className="py-6 text-center text-xs"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    一致する法令用語が見つかりませんでした
                  </div>
                ) : (
                  <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 gap-2">
                    {filteredGlossary.map((term) => {
                      const isActive = activeHighlightTerm === term.ja;
                      const isPinned = pinnedTermJa === term.ja;
                      return (
                        <div
                          key={term.ja}
                          onMouseEnter={() => setHoveredTermJa(term.ja)}
                          onMouseLeave={() => setHoveredTermJa(null)}
                          onClick={() =>
                            setPinnedTermJa((cur) => (cur === term.ja ? null : term.ja))
                          }
                          className="p-2.5 rounded-lg border transition-colors cursor-pointer space-y-1"
                          style={{
                            backgroundColor: isActive
                              ? 'var(--accent-def-bg)'
                              : 'var(--bg-elevated)',
                            borderColor: isPinned
                              ? 'var(--accent-def)'
                              : isActive
                                ? 'color-mix(in srgb, var(--accent-def) 55%, transparent)'
                                : 'var(--border-subtle)',
                          }}
                        >
                          <div className="flex items-start justify-between gap-2">
                            <div className="min-w-0">
                              <div className="flex items-baseline gap-1.5 flex-wrap">
                                <span
                                  className="text-xs font-bold"
                                  style={{ color: 'var(--text-primary)' }}
                                >
                                  {term.ja}
                                </span>
                                {term.reading && (
                                  <span
                                    className="text-[10px]"
                                    style={{ color: 'var(--text-muted)' }}
                                  >
                                    ({term.reading})
                                  </span>
                                )}
                              </div>
                              <div
                                className="legal-prose-en text-[13px] font-semibold mt-0.5"
                                style={{ color: 'var(--accent-bilingual)' }}
                              >
                                → {term.en}
                              </div>
                            </div>

                            <div className="flex items-center gap-1 shrink-0">
                              <span
                                className="font-mono-ide text-[10px] px-1.5 py-0.5 rounded"
                                style={{
                                  backgroundColor: 'var(--bg-canvas)',
                                  color: 'var(--text-muted)',
                                }}
                                title="条文中の出現回数"
                              >
                                ×{term.occurrences}
                              </span>
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  handleCopyTerm(term);
                                }}
                                title="日英用語ペアをコピー"
                                className="p-1 rounded hover:opacity-80 cursor-pointer"
                                style={{
                                  color:
                                    copiedTermJa === term.ja
                                      ? 'var(--diff-add-text)'
                                      : 'var(--text-muted)',
                                }}
                              >
                                {copiedTermJa === term.ja ? (
                                  <Check className="w-3 h-3" />
                                ) : (
                                  <Copy className="w-3 h-3" />
                                )}
                              </button>
                            </div>
                          </div>

                          {(term.category || term.note) && (
                            <div className="flex items-center gap-1.5 flex-wrap pt-0.5">
                              {term.category && (
                                <span
                                  className="text-[10px] px-1.5 py-0.5 rounded border"
                                  style={{
                                    backgroundColor: 'var(--bg-canvas)',
                                    borderColor: 'var(--border-subtle)',
                                    color: 'var(--text-secondary)',
                                  }}
                                >
                                  {term.category}
                                </span>
                              )}
                              {term.note && (
                                <span
                                  className="text-[10.5px] truncate"
                                  style={{ color: 'var(--text-muted)' }}
                                  title={term.note}
                                >
                                  {term.note}
                                </span>
                              )}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>
          ) : null}
        </div>
      ) : (
        /* ================================================================= */
        /* SUB-MODE 2: 比較法スプリット (Global Law)                           */
        /* ================================================================= */
        <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
          {/* Flagship 1-Click Comparative Presets Bar */}
          <div
            className="px-4 py-2 border-b shrink-0 space-y-2"
            style={{
              backgroundColor: 'var(--bg-elevated)',
              borderColor: 'var(--border-default)',
            }}
          >
            <div className="flex items-center justify-between gap-2">
              <span
                className="text-[11px] font-semibold flex items-center gap-1.5"
                style={{ color: 'var(--text-secondary)' }}
              >
                <Globe className="w-3.5 h-3.5" style={{ color: 'var(--accent-bilingual)' }} />
                <span>主要比較法プリセット（ワンクリックで日本法 ⇄ 外国法を並列表示）</span>
              </span>
              {presetsLoading && (
                <Loader2 className="w-3.5 h-3.5 animate-spin" style={{ color: 'var(--text-muted)' }} />
              )}
            </div>

            <div className="flex items-center gap-1.5 overflow-x-auto pb-0.5">
              {presets.map((preset) => {
                const isSelected = activePreset?.id === preset.id;
                return (
                  <button
                    key={preset.id}
                    type="button"
                    onClick={() => handleSelectPreset(preset)}
                    title={preset.description}
                    className="px-2.5 py-1.5 rounded-lg border text-left transition-colors shrink-0 cursor-pointer flex items-center gap-2"
                    style={{
                      backgroundColor: isSelected
                        ? 'var(--accent-bilingual-bg)'
                        : 'var(--bg-surface)',
                      borderColor: isSelected
                        ? 'var(--accent-bilingual-border)'
                        : 'var(--border-default)',
                    }}
                  >
                    <div className="space-y-0.5">
                      <div
                        className="text-[11.5px] font-semibold whitespace-nowrap flex items-center gap-1"
                        style={{
                          color: isSelected ? 'var(--accent-bilingual)' : 'var(--text-primary)',
                        }}
                      >
                        <span>🇯🇵 {preset.jp_label}</span>
                        <span className="opacity-60">⇄</span>
                        <span>
                          {preset.foreign_flag} {preset.foreign_label}
                        </span>
                      </div>
                      <div className="text-[10px] whitespace-nowrap" style={{ color: 'var(--text-muted)' }}>
                        {preset.topic}
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>

            {/* Active Preset Comparison Notes */}
            {activePreset && activePreset.comparison_notes.length > 0 && showNotes && (
              <div
                className="rounded-lg border px-3 py-2 text-xs space-y-1"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--accent-bilingual-border)',
                }}
              >
                <div className="flex items-center justify-between gap-2">
                  <span
                    className="text-[11px] font-bold flex items-center gap-1.5"
                    style={{ color: 'var(--accent-bilingual)' }}
                  >
                    <Scale className="w-3.5 h-3.5" />
                    <span>比較のポイント — {activePreset.title}</span>
                  </span>
                  <button
                    type="button"
                    onClick={() => setShowNotes(false)}
                    className="p-0.5 rounded hover:opacity-75 cursor-pointer"
                    style={{ color: 'var(--text-muted)' }}
                    title="比較ポイントを折りたたむ"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                </div>
                <ul className="pl-4 list-disc space-y-0.5 text-[11.5px]" style={{ color: 'var(--text-secondary)' }}>
                  {activePreset.comparison_notes.map((note, idx) => (
                    <li key={idx}>{note}</li>
                  ))}
                </ul>
              </div>
            )}
          </div>

          {/* Side-by-Side Comparative Split Workspace */}
          <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-2 overflow-hidden">
            {/* LEFT PANE: Active Japanese Statute */}
            <div
              className="flex flex-col min-h-0 lg:border-r overflow-hidden"
              style={{ borderColor: 'var(--border-default)' }}
            >
              <div
                className="px-3.5 py-2 border-b flex items-center justify-between gap-2 shrink-0"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div className="flex items-center gap-2 min-w-0">
                  <span
                    className="px-1.5 py-0.5 rounded text-[10.5px] font-semibold shrink-0"
                    style={{
                      backgroundColor: 'var(--accent-ref-bg)',
                      color: 'var(--accent-ref)',
                    }}
                  >
                    🇯🇵 日本法
                  </span>
                  <span
                    className="text-xs font-bold truncate"
                    style={{ color: 'var(--text-primary)' }}
                  >
                    {lawTitle} {displayArtLabel}
                  </span>
                  {(article?.caption || bilingual?.caption) && (
                    <span
                      className="text-[11px] truncate hidden xl:inline"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {article?.caption || bilingual?.caption}
                    </span>
                  )}
                </div>

                <button
                  type="button"
                  onClick={onSwitchToCode}
                  className="text-[11px] px-2 py-0.5 rounded border shrink-0 cursor-pointer hover:opacity-85"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  本文で開く
                </button>
              </div>

              <div className="flex-1 min-h-0 overflow-y-auto p-4 space-y-1.5">
                {jpLines.length === 0 ? (
                  <div
                    className="py-12 text-center text-xs"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    条文本文を読み込み中…
                  </div>
                ) : (
                  jpLines.map((line) => (
                    <div key={line.line_no} className="flex gap-3 items-baseline">
                      <span
                        className="w-7 shrink-0 text-right font-mono-ide text-[11px] select-none"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {line.line_no}
                      </span>
                      <div
                        className={`flex-1 min-w-0 legal-prose ${
                          line.kind === 'heading'
                            ? 'text-[14px] font-bold pb-1'
                            : 'text-[13.5px]'
                        }`}
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {line.text.replace(/^#{1,6}\s+/, '')}
                      </div>
                    </div>
                  ))
                )}
              </div>
            </div>

            {/* RIGHT PANE: Global Law Explorer & Provision Reader */}
            <div className="flex flex-col min-h-0 overflow-hidden border-t lg:border-t-0" style={{ borderColor: 'var(--border-default)' }}>
              {/* Jurisdiction Selector + Keyword Search Bar */}
              <form
                onSubmit={handleSearchComparative}
                className="px-3 py-2 border-b flex items-center gap-1.5 shrink-0 flex-wrap"
                style={{
                  backgroundColor: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <select
                  value={selectedJurisdiction}
                  onChange={(e) => setSelectedJurisdiction(e.target.value)}
                  aria-label="比較対象の法域を選択"
                  className="h-7 px-2 rounded-md border text-[11.5px] outline-none cursor-pointer max-w-[155px]"
                  style={{
                    backgroundColor: 'var(--bg-input)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-primary)',
                  }}
                >
                  <option value="">🌐 全法域 (Global)</option>
                  {jurisdictions.map((j) => (
                    <option key={j.id} value={j.id}>
                      {j.flag} {j.label_ja}
                      {j.corpus_count > 0 ? ` (${j.corpus_count})` : ''}
                    </option>
                  ))}
                </select>

                <div className="relative flex-1 min-w-[140px]">
                  <Search
                    className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
                    style={{ color: 'var(--text-muted)' }}
                  />
                  <input
                    type="text"
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    placeholder="外国法キーワード検索（例: copyright, privacy, tort）"
                    className="w-full h-7 pl-8 pr-2 rounded-md border text-xs outline-none"
                    style={{
                      backgroundColor: 'var(--bg-input)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-primary)',
                    }}
                  />
                </div>

                <button
                  type="submit"
                  disabled={!searchQuery.trim() || searchLoading}
                  className="h-7 px-2.5 rounded-md text-xs font-semibold flex items-center gap-1 cursor-pointer disabled:opacity-50 shrink-0"
                  style={{
                    backgroundColor: 'var(--accent-bilingual)',
                    color: '#ffffff',
                  }}
                >
                  {searchLoading ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Search className="w-3.5 h-3.5" />
                  )}
                  <span>検索</span>
                </button>

                {searchHits.length > 0 && (
                  <button
                    type="button"
                    onClick={() => setShowSearchHits((v) => !v)}
                    className="h-7 px-2 rounded-md border text-[11px] cursor-pointer shrink-0"
                    style={{
                      backgroundColor: showSearchHits
                        ? 'var(--accent-bilingual-bg)'
                        : 'var(--bg-canvas)',
                      borderColor: 'var(--border-default)',
                      color: showSearchHits
                        ? 'var(--accent-bilingual)'
                        : 'var(--text-secondary)',
                    }}
                  >
                    結果 ({searchHits.length})
                  </button>
                )}
              </form>

              {/* Collapsible Search Results Drawer */}
              {showSearchHits && (
                <div
                  className="max-h-56 overflow-y-auto border-b p-2 space-y-1 shrink-0"
                  style={{
                    backgroundColor: 'var(--bg-elevated)',
                    borderColor: 'var(--border-default)',
                  }}
                >
                  {searchError && (
                    <div
                      className="px-2.5 py-1.5 rounded border text-[11px] flex items-center gap-1.5"
                      style={{
                        backgroundColor: 'var(--note-amber-bg)',
                        borderColor: 'var(--note-amber-border)',
                        color: 'var(--note-amber)',
                      }}
                    >
                      <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                      <span>{searchError}</span>
                    </div>
                  )}
                  {searchSummary && (
                    <div className="px-1.5 text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
                      {searchSummary}
                    </div>
                  )}
                  {searchHits.length === 0 && !searchLoading ? (
                    <div
                      className="py-4 text-center text-xs"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      一致する外国法条文がありません
                    </div>
                  ) : (
                    searchHits.map((hit) => (
                      <button
                        key={hit.path}
                        type="button"
                        onClick={() => {
                          setActivePreset(null);
                          loadProvision(hit.path);
                        }}
                        className="w-full text-left px-2.5 py-2 rounded-md border transition-colors cursor-pointer space-y-0.5 hover:border-sky-500/50"
                        style={{
                          backgroundColor:
                            provision?.path === hit.path
                              ? 'var(--accent-bilingual-bg)'
                              : 'var(--bg-surface)',
                          borderColor:
                            provision?.path === hit.path
                              ? 'var(--accent-bilingual-border)'
                              : 'var(--border-subtle)',
                        }}
                      >
                        <div className="flex items-center justify-between gap-2">
                          <span
                            className="text-xs font-semibold truncate"
                            style={{ color: 'var(--text-primary)' }}
                          >
                            {getJurisdictionFlag(hit.jurisdiction, jurisdictions)} {hit.title}
                          </span>
                          <span
                            className="font-mono-ide text-[10px] shrink-0"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {hit.jurisdiction}
                          </span>
                        </div>
                        <div
                          className="font-mono-ide text-[10px] truncate"
                          style={{ color: 'var(--accent-bilingual)' }}
                        >
                          {hit.path}
                        </div>
                        {hit.snippet && (
                          <p
                            className="text-[11px] line-clamp-2 m-0"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            {hit.snippet}
                          </p>
                        )}
                      </button>
                    ))
                  )}
                </div>
              )}

              {/* Provision Reader Area */}
              <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
                {provisionLoading ? (
                  <div
                    className="flex-1 flex items-center justify-center gap-2 text-xs"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    <Loader2 className="w-4 h-4 animate-spin" />
                    <span>Global Law 条文を取得中…</span>
                  </div>
                ) : provisionError ? (
                  <div className="flex-1 flex flex-col items-center justify-center p-6 text-center space-y-2">
                    <AlertTriangle
                      className="w-6 h-6"
                      style={{ color: 'var(--note-amber)' }}
                    />
                    <div
                      className="text-xs font-semibold"
                      style={{ color: 'var(--text-primary)' }}
                    >
                      外国法条文を取得できませんでした
                    </div>
                    <p className="text-[11.5px] max-w-sm" style={{ color: 'var(--text-muted)' }}>
                      {provisionError}
                    </p>
                  </div>
                ) : provision ? (
                  <>
                    {/* Foreign Provision Metadata Header */}
                    <div
                      className="px-3.5 py-2 border-b flex items-center justify-between gap-2 shrink-0 flex-wrap"
                      style={{
                        backgroundColor: 'var(--bg-elevated)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span
                          className="px-1.5 py-0.5 rounded text-[10.5px] font-semibold shrink-0"
                          style={{
                            backgroundColor: 'var(--accent-bilingual-bg)',
                            color: 'var(--accent-bilingual)',
                          }}
                        >
                          {getJurisdictionFlag(provision.jurisdiction, jurisdictions)}{' '}
                          {provision.jurisdiction_label_ja || provision.jurisdiction}
                        </span>
                        <span
                          className="text-xs font-bold truncate"
                          style={{ color: 'var(--text-primary)' }}
                          title={provision.title}
                        >
                          {provision.title}
                        </span>
                        {provision.date && (
                          <span
                            className="font-mono-ide text-[10px] shrink-0"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            ({provision.date})
                          </span>
                        )}
                        {provision.cached && (
                          <span
                            className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded text-[10px] font-mono-ide shrink-0"
                            style={{
                              backgroundColor: 'var(--diff-add-bg)',
                              color: 'var(--diff-add-text)',
                            }}
                            title="ローカル SQLite キャッシュから即時取得"
                          >
                            <Database className="w-2.5 h-2.5" />
                            <span>cached</span>
                          </span>
                        )}
                      </div>

                      <div className="flex items-center gap-1.5 shrink-0">
                        <button
                          type="button"
                          onClick={handleCopyForeign}
                          className="h-6 px-2 rounded border text-[11px] flex items-center gap-1 cursor-pointer hover:opacity-85"
                          style={{
                            backgroundColor: 'var(--bg-canvas)',
                            borderColor: 'var(--border-default)',
                            color: copiedForeign
                              ? 'var(--diff-add-text)'
                              : 'var(--text-secondary)',
                          }}
                        >
                          {copiedForeign ? (
                            <>
                              <Check className="w-3 h-3" />
                              <span>コピー済</span>
                            </>
                          ) : (
                            <>
                              <Copy className="w-3 h-3" />
                              <span>コピー</span>
                            </>
                          )}
                        </button>

                        {safeHttpUrl(provision.source_url) && (
                          <a
                            href={safeHttpUrl(provision.source_url) ?? undefined}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="h-6 px-2 rounded border text-[11px] flex items-center gap-1 hover:opacity-85"
                            style={{
                              backgroundColor: 'var(--bg-canvas)',
                              borderColor: 'var(--border-default)',
                              color: 'var(--accent-bilingual)',
                            }}
                            title="Lexifina Global Law / 原典ソースを開く"
                          >
                            <ExternalLink className="w-3 h-3" />
                            <span>原典</span>
                          </a>
                        )}
                      </div>
                    </div>

                    {provision.offline_error && (
                      <div
                        className="px-3.5 py-2 border-b text-[11px] flex items-center gap-2 shrink-0"
                        style={{
                          backgroundColor: 'var(--note-amber-bg)',
                          borderColor: 'var(--note-amber-border)',
                          color: 'var(--note-amber)',
                        }}
                      >
                        <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                        <span>{provision.offline_error}</span>
                      </div>
                    )}

                    {/* Foreign Provision Body with Line Numbers */}
                    <div className="flex-1 min-h-0 overflow-y-auto p-4 space-y-1">
                      <div
                        className="pb-2 mb-2 border-b font-mono-ide text-[10.5px] truncate"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        {provision.path}
                      </div>
                      {foreignLines.map((line, idx) => (
                        <div key={idx} className="flex gap-3 items-baseline">
                          <span
                            className="w-7 shrink-0 text-right font-mono-ide text-[11px] select-none"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {idx + 1}
                          </span>
                          <div
                            className={`flex-1 min-w-0 legal-prose-en text-[13.5px] whitespace-pre-wrap ${
                              line.trim().startsWith('#') ? 'font-bold text-[14.5px] pt-1' : ''
                            }`}
                            style={{ color: 'var(--text-primary)' }}
                          >
                            {line.trim() ? line.replace(/^#{1,6}\s+/, '') : '\u00A0'}
                          </div>
                        </div>
                      ))}
                    </div>
                  </>
                ) : (
                  /* Empty state inviting user to click a preset or search */
                  <div className="flex-1 overflow-y-auto p-6 flex flex-col items-center justify-center text-center space-y-4">
                    <div
                      className="w-11 h-11 rounded-xl border flex items-center justify-center"
                      style={{
                        backgroundColor: 'var(--accent-bilingual-bg)',
                        borderColor: 'var(--accent-bilingual-border)',
                        color: 'var(--accent-bilingual)',
                      }}
                    >
                      <Globe className="w-5 h-5" />
                    </div>
                    <div className="space-y-1 max-w-sm">
                      <h3
                        className="text-sm font-bold"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        外国法条文を並べて比較（Global Law）
                      </h3>
                      <p className="text-xs leading-relaxed" style={{ color: 'var(--text-muted)' }}>
                        上の主要プリセットをクリックするか、法域とキーワードを選んで世界の法令条文（US / EU / Germany / UK / France / Korea 等）をリアルタイム取得できます。
                      </p>
                    </div>
                    {presets.length > 0 && (
                      <div className="grid grid-cols-1 gap-1.5 w-full max-w-md text-left">
                        {presets.slice(0, 4).map((p) => (
                          <button
                            key={p.id}
                            type="button"
                            onClick={() => handleSelectPreset(p)}
                            className="px-3 py-2 rounded-lg border transition-colors cursor-pointer flex items-center justify-between gap-2 hover:border-sky-500/50"
                            style={{
                              backgroundColor: 'var(--bg-surface)',
                              borderColor: 'var(--border-default)',
                            }}
                          >
                            <div className="min-w-0">
                              <div
                                className="text-xs font-semibold truncate"
                                style={{ color: 'var(--text-primary)' }}
                              >
                                🇯🇵 {p.jp_label} ⇄ {p.foreign_flag} {p.foreign_label}
                              </div>
                              <div
                                className="text-[11px] truncate"
                                style={{ color: 'var(--text-muted)' }}
                              >
                                {p.description}
                              </div>
                            </div>
                            <span
                              className="text-[10px] px-1.5 py-0.5 rounded shrink-0"
                              style={{
                                backgroundColor: 'var(--accent-bilingual-bg)',
                                color: 'var(--accent-bilingual)',
                              }}
                            >
                              比較
                            </span>
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                )}
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
