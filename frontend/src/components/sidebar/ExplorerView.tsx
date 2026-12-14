import { useEffect, useMemo, useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronRight,
  FileText,
  Filter,
  Loader2,
  Scale,
  Search,
  Sparkles,
  Star,
  X,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  LawKindCount,
  LawSummary,
  LawTocResponse,
  NavLocation,
} from '../../types/api';
import { formatArticleLabel, formatNumber } from '../../utils/format';

interface ExplorerViewProps {
  activeLawPath: string | null;
  activeFile: string | null;
  activeToc: LawTocResponse | null;
  activeTocLoading: boolean;
  onSelectLaw: (law: LawSummary) => void;
  onOpenArticle: (loc: NavLocation) => void;
}

const KIND_ORDER = [
  'constitution',
  'act',
  'cabinet-order',
  'ministerial-ordinance',
  'rule',
];

export function ExplorerView({
  activeLawPath,
  activeFile,
  activeToc,
  activeTocLoading,
  onSelectLaw,
  onOpenArticle,
}: ExplorerViewProps) {
  const [query, setQuery] = useState('');
  const [debouncedQuery, setDebouncedQuery] = useState('');
  const [selectedKind, setSelectedKind] = useState<string>('');
  const [onlyMishiko, setOnlyMishiko] = useState(false);

  const [featuredLaws, setFeaturedLaws] = useState<LawSummary[]>([]);
  const [featuredOpen, setFeaturedOpen] = useState(true);

  const [laws, setLaws] = useState<LawSummary[]>([]);
  const [totalLaws, setTotalLaws] = useState(0);
  const [kinds, setKinds] = useState<LawKindCount[]>([]);
  const [loadingLaws, setLoadingLaws] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);

  // Outline / TOC state
  const [tocExpanded, setTocExpanded] = useState(true);
  const [tocFilter, setTocFilter] = useState('');
  const [collapsedChapters, setCollapsedChapters] = useState<Record<string, boolean>>({});
  const activeArticleRef = useRef<HTMLButtonElement | null>(null);

  // Debounce search query
  useEffect(() => {
    const t = setTimeout(() => setDebouncedQuery(query.trim()), 200);
    return () => clearTimeout(t);
  }, [query]);

  // Fetch featured laws once
  useEffect(() => {
    const controller = new AbortController();
    api
      .getLaws({ featured: true, limit: 30 }, controller.signal)
      .then((res) => setFeaturedLaws(res.items))
      .catch(() => {});
    return () => controller.abort();
  }, []);

  // Fetch filtered law list
  useEffect(() => {
    const controller = new AbortController();
    setLoadingLaws(true);
    api
      .getLaws(
        {
          q: debouncedQuery || undefined,
          kind: selectedKind || undefined,
          has_mishiko: onlyMishiko || undefined,
          limit: 60,
          offset: 0,
        },
        controller.signal
      )
      .then((res) => {
        setLaws(res.items);
        setTotalLaws(res.total);
        if (res.kinds.length > 0) {
          setKinds(res.kinds);
        }
      })
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setLaws([]);
        }
      })
      .finally(() => setLoadingLaws(false));

    return () => controller.abort();
  }, [debouncedQuery, selectedKind, onlyMishiko]);

  const loadMore = async () => {
    if (loadingMore || laws.length >= totalLaws) return;
    setLoadingMore(true);
    try {
      const res = await api.getLaws({
        q: debouncedQuery || undefined,
        kind: selectedKind || undefined,
        has_mishiko: onlyMishiko || undefined,
        limit: 60,
        offset: laws.length,
      });
      setLaws((prev) => [...prev, ...res.items]);
      setTotalLaws(res.total);
    } finally {
      setLoadingMore(false);
    }
  };

  // Scroll active TOC item into view when file changes
  useEffect(() => {
    if (activeArticleRef.current) {
      activeArticleRef.current.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
    }
  }, [activeFile, activeToc?.law.law_path]);

  // Reset TOC filter when switching law
  useEffect(() => {
    setTocFilter('');
    setCollapsedChapters({});
  }, [activeLawPath]);

  const orderedKinds = useMemo(() => {
    const map = new Map(kinds.map((k) => [k.kind, k]));
    const result: LawKindCount[] = [];
    for (const k of KIND_ORDER) {
      const item = map.get(k);
      if (item && item.count > 0) result.push(item);
    }
    for (const item of kinds) {
      if (!KIND_ORDER.includes(item.kind) && item.count > 0) {
        result.push(item);
      }
    }
    return result;
  }, [kinds]);

  // Build grouped TOC entries
  const tocStructure = useMemo(() => {
    if (!activeToc) return null;
    const filterLower = tocFilter.trim().toLowerCase();
    const articleMap = new Map(activeToc.articles.map((a) => [a.file, a]));

    const matchesFilter = (a: (typeof activeToc.articles)[number]) => {
      if (!filterLower) return true;
      return (
        a.article_num.toLowerCase().includes(filterLower) ||
        a.article_key.toLowerCase().includes(filterLower) ||
        (a.caption || '').toLowerCase().includes(filterLower) ||
        a.file.toLowerCase().includes(filterLower) ||
        (a.chapter || '').toLowerCase().includes(filterLower)
      );
    };

    if (activeToc.chapters.length > 0 && !filterLower) {
      const usedFiles = new Set<string>();
      const groups = activeToc.chapters
        .map((ch) => {
          const items = ch.articles
            .map((f) => articleMap.get(f))
            .filter((x): x is NonNullable<typeof x> => Boolean(x));
          items.forEach((it) => usedFiles.add(it.file));
          return { title: ch.title, items };
        })
        .filter((g) => g.items.length > 0);

      // Any remaining articles (e.g. 附則, 別表 not listed in chapters)
      const leftovers = activeToc.articles.filter((a) => !usedFiles.has(a.file));
      if (leftovers.length > 0) {
        const suppls = leftovers.filter((a) => a.section_type === 'suppl');
        const appdx = leftovers.filter((a) => a.section_type === 'appdx');
        const others = leftovers.filter(
          (a) => a.section_type !== 'suppl' && a.section_type !== 'appdx'
        );
        if (others.length > 0) groups.push({ title: '本則', items: others });
        if (suppls.length > 0) groups.push({ title: '附則', items: suppls });
        if (appdx.length > 0) groups.push({ title: '別表', items: appdx });
      }
      return { grouped: true as const, groups };
    }

    const filtered = activeToc.articles.filter(matchesFilter);
    return { grouped: false as const, items: filtered };
  }, [activeToc, tocFilter]);

  const isFiltering = Boolean(debouncedQuery || selectedKind || onlyMishiko);

  return (
    <div className="flex flex-col h-full min-h-0">
      {/* Top half: Law Explorer */}
      <div
        className="flex flex-col min-h-0"
        style={{ flex: tocExpanded && activeToc ? '1 1 48%' : '1 1 100%' }}
      >
        {/* Filter Input + Category Pills */}
        <div
          className="px-2.5 pt-2 pb-2 border-b space-y-2 shrink-0"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div className="relative">
            <Search
              className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
              style={{ color: 'var(--text-muted)' }}
            />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="法令名・法令番号で絞込…"
              className="w-full h-7 pl-8 pr-7 rounded-md border text-xs outline-none transition-colors"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            />
            {query && (
              <button
                onClick={() => setQuery('')}
                className="absolute right-2 top-1/2 -translate-y-1/2 cursor-pointer"
                style={{ color: 'var(--text-muted)' }}
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>

          <div className="flex flex-wrap gap-1">
            <button
              onClick={() => {
                setSelectedKind('');
                setOnlyMishiko(false);
              }}
              className="px-2 py-0.5 rounded text-[11px] border transition-colors cursor-pointer"
              style={{
                backgroundColor:
                  !selectedKind && !onlyMishiko ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
                borderColor:
                  !selectedKind && !onlyMishiko
                    ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                    : 'var(--border-subtle)',
                color:
                  !selectedKind && !onlyMishiko ? 'var(--accent-ref)' : 'var(--text-secondary)',
              }}
            >
              すべて
            </button>

            {orderedKinds.slice(0, 5).map((k) => {
              const active = selectedKind === k.kind;
              return (
                <button
                  key={k.kind}
                  onClick={() => setSelectedKind(active ? '' : k.kind)}
                  className="px-2 py-0.5 rounded text-[11px] border transition-colors cursor-pointer"
                  style={{
                    backgroundColor: active ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
                    borderColor: active
                      ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                      : 'var(--border-subtle)',
                    color: active ? 'var(--accent-ref)' : 'var(--text-secondary)',
                  }}
                >
                  {k.label}
                </button>
              );
            })}

            <button
              onClick={() => setOnlyMishiko((v) => !v)}
              className="px-2 py-0.5 rounded text-[11px] border inline-flex items-center gap-1 transition-colors cursor-pointer"
              style={{
                backgroundColor: onlyMishiko ? 'var(--accent-mishiko-bg)' : 'var(--bg-canvas)',
                borderColor: onlyMishiko ? 'var(--accent-mishiko-border)' : 'var(--border-subtle)',
                color: onlyMishiko ? 'var(--accent-mishiko)' : 'var(--text-secondary)',
              }}
            >
              <Sparkles className="w-2.5 h-2.5" />
              未施行あり
            </button>
          </div>
        </div>

        {/* Scrollable Law Lists */}
        <div className="flex-1 overflow-y-auto px-1.5 py-1.5 space-y-2">
          {/* Featured Laws Accordion */}
          {!isFiltering && featuredLaws.length > 0 && (
            <div>
              <button
                onClick={() => setFeaturedOpen((v) => !v)}
                className="w-full px-1.5 py-1 flex items-center justify-between text-[11px] font-semibold tracking-wide uppercase rounded hover:opacity-90 cursor-pointer"
                style={{ color: 'var(--text-secondary)' }}
              >
                <span className="flex items-center gap-1">
                  {featuredOpen ? (
                    <ChevronDown className="w-3.5 h-3.5" />
                  ) : (
                    <ChevronRight className="w-3.5 h-3.5" />
                  )}
                  <Star className="w-3 h-3" style={{ color: 'var(--accent-def)' }} />
                  主要法令（クイックアクセス）
                </span>
                <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
                  {featuredLaws.length}
                </span>
              </button>

              {featuredOpen && (
                <div className="mt-0.5 space-y-0.5">
                  {featuredLaws.map((law) => {
                    const isActive = law.law_path === activeLawPath;
                    return (
                      <button
                        key={law.law_path}
                        onClick={() => onSelectLaw(law)}
                        className="w-full text-left px-2 py-1.5 rounded-md flex items-center justify-between gap-2 transition-colors cursor-pointer group"
                        style={{
                          backgroundColor: isActive ? 'var(--bg-active)' : 'transparent',
                          color: isActive ? 'var(--text-primary)' : 'var(--text-secondary)',
                        }}
                      >
                        <div className="min-w-0 flex items-center gap-1.5">
                          <Scale
                            className="w-3.5 h-3.5 shrink-0"
                            style={{
                              color: isActive ? 'var(--accent-ref)' : 'var(--text-muted)',
                            }}
                          />
                          <span className="text-xs truncate font-medium">{law.title}</span>
                        </div>
                        <div className="flex items-center gap-1.5 shrink-0">
                          {law.has_mishiko && (
                            <span
                              className="w-2 h-2 rounded-full"
                              style={{ backgroundColor: 'var(--accent-mishiko)' }}
                              title={`施行予定あり (${law.mishiko_article_count}件)`}
                            />
                          )}
                          <span
                            className="font-mono-ide text-[10px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {law.year || ''}
                          </span>
                        </div>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          {/* All / Filtered Laws List */}
          <div>
            <div
              className="px-1.5 py-1 flex items-center justify-between text-[11px] font-semibold"
              style={{ color: 'var(--text-secondary)' }}
            >
              <span className="flex items-center gap-1">
                <Filter className="w-3 h-3" />
                {isFiltering ? '絞り込み結果' : '全法令カタログ'}
              </span>
              <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
                {formatNumber(totalLaws)}件
              </span>
            </div>

            {loadingLaws ? (
              <div
                className="py-6 flex items-center justify-center gap-2 text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                <Loader2 className="w-4 h-4 animate-spin" />
                <span>読み込み中…</span>
              </div>
            ) : laws.length === 0 ? (
              <div
                className="py-6 text-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                該当する法令が見つかりません
              </div>
            ) : (
              <div className="space-y-0.5">
                {laws.map((law) => {
                  const isActive = law.law_path === activeLawPath;
                  return (
                    <button
                      key={law.law_path}
                      onClick={() => onSelectLaw(law)}
                      className="w-full text-left px-2 py-1.5 rounded-md transition-colors cursor-pointer"
                      style={{
                        backgroundColor: isActive ? 'var(--bg-active)' : 'transparent',
                        color: isActive ? 'var(--text-primary)' : 'var(--text-secondary)',
                      }}
                    >
                      <div className="flex items-center justify-between gap-1.5">
                        <span className="text-xs font-medium truncate">{law.title}</span>
                        {law.has_mishiko && (
                          <span
                            className="shrink-0 inline-flex items-center gap-0.5 px-1 py-0.2 rounded text-[9px] font-mono-ide"
                            style={{
                              backgroundColor: 'var(--accent-mishiko-bg)',
                              color: 'var(--accent-mishiko)',
                            }}
                          >
                            +{law.mishiko_article_count}
                          </span>
                        )}
                      </div>
                      <div
                        className="flex items-center justify-between gap-2 text-[10px] mt-0.5"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        <span className="truncate">{law.law_num || law.law_path}</span>
                        <span className="shrink-0">{law.kind_label}</span>
                      </div>
                    </button>
                  );
                })}

                {laws.length < totalLaws && (
                  <button
                    onClick={loadMore}
                    disabled={loadingMore}
                    className="w-full mt-1.5 py-1.5 rounded-md border text-xs flex items-center justify-center gap-1.5 transition-colors cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-canvas)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    {loadingMore && <Loader2 className="w-3 h-3 animate-spin" />}
                    <span>
                      さらに読み込む（{laws.length} / {formatNumber(totalLaws)}）
                    </span>
                  </button>
                )}
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Bottom half: Active Law Outline / TOC */}
      {activeLawPath && (
        <div
          className="flex flex-col min-h-0 border-t"
          style={{
            borderColor: 'var(--border-default)',
            flex: tocExpanded ? '1 1 52%' : '0 0 auto',
          }}
        >
          <button
            onClick={() => setTocExpanded((v) => !v)}
            className="h-8 px-2.5 flex items-center justify-between text-[11px] font-semibold shrink-0 cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-elevated)',
              color: 'var(--text-primary)',
            }}
          >
            <span className="flex items-center gap-1.5 min-w-0">
              {tocExpanded ? (
                <ChevronDown className="w-3.5 h-3.5 shrink-0" />
              ) : (
                <ChevronRight className="w-3.5 h-3.5 shrink-0" />
              )}
              <span className="truncate">
                目次: {activeToc?.law.title || activeLawPath}
              </span>
            </span>
            {activeToc && (
              <span
                className="font-mono-ide text-[10px] shrink-0 ml-1"
                style={{ color: 'var(--text-muted)' }}
              >
                {activeToc.articles.length}条
              </span>
            )}
          </button>

          {tocExpanded && (
            <>
              <div
                className="px-2 py-1.5 border-b shrink-0"
                style={{ borderColor: 'var(--border-subtle)' }}
              >
                <input
                  type="text"
                  value={tocFilter}
                  onChange={(e) => setTocFilter(e.target.value)}
                  placeholder="条番号・見出しで目次を絞込… (例: 39, 休暇)"
                  className="w-full h-6 px-2 rounded border text-[11px] outline-none"
                  style={{
                    backgroundColor: 'var(--bg-input)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-primary)',
                  }}
                />
              </div>

              <div className="flex-1 overflow-y-auto px-1.5 py-1">
                {activeTocLoading ? (
                  <div
                    className="py-6 flex items-center justify-center gap-2 text-xs"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    <span>目次を読み込み中…</span>
                  </div>
                ) : !tocStructure ? (
                  <div
                    className="py-4 text-center text-xs"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    目次情報がありません
                  </div>
                ) : tocStructure.grouped ? (
                  <div className="space-y-1">
                    {tocStructure.groups.map((group) => {
                      const isCollapsed = Boolean(collapsedChapters[group.title]);
                      return (
                        <div key={group.title}>
                          <button
                            onClick={() =>
                              setCollapsedChapters((prev) => ({
                                ...prev,
                                [group.title]: !prev[group.title],
                              }))
                            }
                            className="w-full px-1.5 py-1 flex items-center gap-1 text-[11px] font-semibold rounded text-left cursor-pointer"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            {isCollapsed ? (
                              <ChevronRight className="w-3 h-3 shrink-0" />
                            ) : (
                              <ChevronDown className="w-3 h-3 shrink-0" />
                            )}
                            <span className="truncate">{group.title}</span>
                            <span
                              className="ml-auto font-mono-ide text-[10px]"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {group.items.length}
                            </span>
                          </button>

                          {!isCollapsed && (
                            <div className="pl-2 space-y-0.5 mt-0.5">
                              {group.items.map((art) => {
                                const isCurrent = art.file === activeFile;
                                return (
                                  <button
                                    key={art.file}
                                    ref={isCurrent ? activeArticleRef : null}
                                    onClick={() =>
                                      onOpenArticle({
                                        lawPath: activeToc!.law.law_path,
                                        lawTitle: activeToc!.law.title,
                                        file: art.file,
                                        articleNum: art.article_num,
                                        caption: art.caption || null,
                                        hasMishiko: art.has_mishiko,
                                      })
                                    }
                                    className="w-full text-left px-2 py-1 rounded flex items-center justify-between gap-1.5 text-xs transition-colors cursor-pointer"
                                    style={{
                                      backgroundColor: isCurrent
                                        ? 'var(--accent-ref-bg)'
                                        : 'transparent',
                                      color: isCurrent
                                        ? 'var(--accent-ref)'
                                        : 'var(--text-secondary)',
                                    }}
                                  >
                                    <div className="min-w-0 flex items-center gap-1.5">
                                      <FileText className="w-3 h-3 shrink-0 opacity-65" />
                                      <span className="font-medium shrink-0">
                                        {formatArticleLabel(art.article_num, art.file)}
                                      </span>
                                      {art.caption && (
                                        <span
                                          className="truncate text-[11px]"
                                          style={{ color: 'var(--text-muted)' }}
                                        >
                                          {art.caption}
                                        </span>
                                      )}
                                    </div>
                                    {art.has_mishiko && (
                                      <span
                                        className="w-2 h-2 rounded-full shrink-0"
                                        style={{ backgroundColor: 'var(--accent-mishiko)' }}
                                        title="施行予定（mishiko）変更あり"
                                      />
                                    )}
                                  </button>
                                );
                              })}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                ) : (
                  <div className="space-y-0.5">
                    {tocStructure.items.map((art) => {
                      const isCurrent = art.file === activeFile;
                      return (
                        <button
                          key={art.file}
                          ref={isCurrent ? activeArticleRef : null}
                          onClick={() =>
                            onOpenArticle({
                              lawPath: activeToc!.law.law_path,
                              lawTitle: activeToc!.law.title,
                              file: art.file,
                              articleNum: art.article_num,
                              caption: art.caption || null,
                              hasMishiko: art.has_mishiko,
                            })
                          }
                          className="w-full text-left px-2 py-1 rounded flex items-center justify-between gap-1.5 text-xs transition-colors cursor-pointer"
                          style={{
                            backgroundColor: isCurrent ? 'var(--accent-ref-bg)' : 'transparent',
                            color: isCurrent ? 'var(--accent-ref)' : 'var(--text-secondary)',
                          }}
                        >
                          <div className="min-w-0 flex items-center gap-1.5">
                            <FileText className="w-3 h-3 shrink-0 opacity-65" />
                            <span className="font-medium shrink-0">
                              {formatArticleLabel(art.article_num, art.file)}
                            </span>
                            {art.caption && (
                              <span
                                className="truncate text-[11px]"
                                style={{ color: 'var(--text-muted)' }}
                              >
                                {art.caption}
                              </span>
                            )}
                          </div>
                          {art.has_mishiko && (
                            <span
                              className="w-2 h-2 rounded-full shrink-0"
                              style={{ backgroundColor: 'var(--accent-mishiko)' }}
                              title="施行予定（mishiko）変更あり"
                            />
                          )}
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}
