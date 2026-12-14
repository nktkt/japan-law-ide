import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Clock,
  Landmark,
  Loader2,
  RefreshCw,
  Scale,
  Search,
  Sparkles,
  Trash2,
  Wrench,
  X,
} from 'lucide-react';
import { api } from '../../api/client';
import type { ActivityLogItem, NavLocation } from '../../types/api';

interface ActivityHistoryViewProps {
  refreshSignal?: number;
  onReRunSearch: (query: string) => void;
  onOpenLocation: (loc: NavLocation, openToSide?: boolean) => void;
  onOpenAiPanel: () => void;
}

type KindFilter = 'all' | 'search' | 'article' | 'case' | 'ai';

const FILTER_PILLS: Array<{ id: KindFilter; label: string }> = [
  { id: 'all', label: 'すべて' },
  { id: 'search', label: '検索' },
  { id: 'article', label: '条文' },
  { id: 'case', label: '判例' },
  { id: 'ai', label: 'AI・分析' },
];

function getDateGroupLabel(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10) || 'その他';
  const now = new Date();
  const todayStr = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(
    now.getDate()
  ).padStart(2, '0')}`;
  const yest = new Date(now.getTime() - 86_400_000);
  const yestStr = `${yest.getFullYear()}-${String(yest.getMonth() + 1).padStart(2, '0')}-${String(
    yest.getDate()
  ).padStart(2, '0')}`;
  const itemStr = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(
    d.getDate()
  ).padStart(2, '0')}`;
  if (itemStr === todayStr) return '今日';
  if (itemStr === yestStr) return '昨日';
  return itemStr;
}

function formatTimeShort(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleTimeString('ja-JP', { hour: '2-digit', minute: '2-digit' });
}

export function ActivityHistoryView({
  refreshSignal = 0,
  onReRunSearch,
  onOpenLocation,
  onOpenAiPanel,
}: ActivityHistoryViewProps) {
  const [kindFilter, setKindFilter] = useState<KindFilter>('all');
  const [keyword, setKeyword] = useState('');
  const [items, setItems] = useState<ActivityLogItem[]>([]);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [clearing, setClearing] = useState(false);

  const loadHistory = useCallback(
    async (signal?: AbortSignal) => {
      setLoading(true);
      setError(null);
      try {
        const res = await api.getActivityHistory(
          {
            kind: kindFilter === 'all' ? undefined : kindFilter,
            q: keyword.trim() || undefined,
            limit: 120,
          },
          signal
        );
        setItems(res.items);
        setTotal(res.total);
      } catch (err) {
        if ((err as Error)?.name !== 'AbortError') {
          setError(err instanceof Error ? err.message : '履歴の読み込みに失敗しました');
        }
      } finally {
        if (!signal?.aborted) setLoading(false);
      }
    },
    [kindFilter, keyword]
  );

  useEffect(() => {
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      loadHistory(controller.signal);
    }, keyword.trim() ? 200 : 0);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [loadHistory, refreshSignal, keyword]);

  const grouped = useMemo(() => {
    const groups: Array<{ label: string; items: ActivityLogItem[] }> = [];
    const map = new Map<string, ActivityLogItem[]>();
    for (const item of items) {
      const label = getDateGroupLabel(item.created_at);
      let list = map.get(label);
      if (!list) {
        list = [];
        map.set(label, list);
        groups.push({ label, items: list });
      }
      list.push(item);
    }
    return groups;
  }, [items]);

  const handleDeleteOne = async (id: number) => {
    setItems((prev) => prev.filter((item) => item.id !== id));
    setTotal((prev) => Math.max(0, prev - 1));
    try {
      await api.deleteActivityItem(id);
    } catch {
      // ignore
    }
  };

  const handleClearAll = async () => {
    setClearing(true);
    try {
      await api.clearActivityHistory(kindFilter === 'all' ? undefined : kindFilter);
      setItems([]);
      setTotal(0);
      setConfirmClear(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : '履歴のクリアに失敗しました');
    } finally {
      setClearing(false);
    }
  };

  const handleActivateItem = (item: ActivityLogItem, openToSide = false) => {
    if (item.kind === 'search' && item.query_text) {
      onReRunSearch(item.query_text);
      return;
    }
    if (item.case_id && (item.kind === 'case' || item.target_kind === 'case')) {
      onOpenLocation(
        {
          kind: 'case',
          caseId: item.case_id,
          caseTitle: item.title || undefined,
        },
        openToSide
      );
      return;
    }
    if (item.law_path && item.file) {
      onOpenLocation(
        {
          kind: 'article',
          lawPath: item.law_path,
          file: item.file,
          mode: 'code',
        },
        openToSide
      );
      if (item.kind === 'ai') {
        onOpenAiPanel();
      }
      return;
    }
    if (item.kind === 'ai') {
      onOpenAiPanel();
    }
  };

  const renderKindIcon = (kind: string) => {
    switch (kind) {
      case 'search':
        return <Search className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-primary)' }} />;
      case 'article':
        return <Scale className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-ref)' }} />;
      case 'case':
        return <Landmark className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-case)' }} />;
      case 'ai':
        return <Sparkles className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-ai)' }} />;
      default:
        return <Wrench className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--text-muted)' }} />;
    }
  };

  return (
    <div className="flex flex-col h-full min-h-0" data-testid="activity-history-view">
      {/* Header Filters */}
      <div
        className="p-2.5 border-b space-y-2 shrink-0"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        {/* Filter Pills */}
        <div className="flex items-center gap-1 flex-wrap">
          {FILTER_PILLS.map((pill) => {
            const active = kindFilter === pill.id;
            return (
              <button
                key={pill.id}
                type="button"
                onClick={() => {
                  setKindFilter(pill.id);
                  setConfirmClear(false);
                }}
                className="px-2 py-0.5 rounded text-[10.5px] border transition-colors cursor-pointer"
                style={{
                  backgroundColor: active ? 'var(--accent-ref-bg)' : 'var(--bg-canvas)',
                  borderColor: active
                    ? 'color-mix(in srgb, var(--accent-ref) 45%, transparent)'
                    : 'var(--border-subtle)',
                  color: active ? 'var(--accent-ref)' : 'var(--text-secondary)',
                  fontWeight: active ? 600 : 400,
                }}
              >
                {pill.label}
              </button>
            );
          })}
        </div>

        {/* Keyword Input + Actions */}
        <div className="flex items-center gap-1.5">
          <div className="relative flex-1 min-w-0">
            <Search
              className="w-3.5 h-3.5 absolute left-2 top-1/2 -translate-y-1/2 pointer-events-none"
              style={{ color: 'var(--text-muted)' }}
            />
            <input
              type="text"
              value={keyword}
              onChange={(e) => setKeyword(e.target.value)}
              placeholder="履歴をキーワードで絞込…"
              className="w-full h-7 pl-7 pr-6 rounded-md border text-xs outline-none"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            />
            {keyword && (
              <button
                type="button"
                onClick={() => setKeyword('')}
                className="absolute right-1.5 top-1/2 -translate-y-1/2 cursor-pointer"
                style={{ color: 'var(--text-muted)' }}
              >
                <X className="w-3 h-3" />
              </button>
            )}
          </div>

          <button
            type="button"
            onClick={() => loadHistory()}
            title="最新の履歴を取得"
            className="h-7 w-7 rounded-md border flex items-center justify-center shrink-0 cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </div>

        {/* Count & Clear All Row */}
        <div className="flex items-center justify-between text-[10.5px]">
          <span className="font-mono-ide" style={{ color: 'var(--text-muted)' }}>
            {total.toLocaleString('ja-JP')}件の履歴
          </span>

          {items.length > 0 && !confirmClear && (
            <button
              type="button"
              onClick={() => setConfirmClear(true)}
              className="inline-flex items-center gap-1 hover:underline cursor-pointer"
              style={{ color: 'var(--text-muted)' }}
            >
              <Trash2 className="w-3 h-3" />
              <span>すべてクリア</span>
            </button>
          )}

          {confirmClear && (
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => setConfirmClear(false)}
                className="px-1.5 py-0.5 rounded border text-[10px] cursor-pointer"
                style={{
                  borderColor: 'var(--border-default)',
                  color: 'var(--text-secondary)',
                }}
              >
                キャンセル
              </button>
              <button
                type="button"
                onClick={handleClearAll}
                disabled={clearing}
                className="px-2 py-0.5 rounded text-[10px] font-semibold cursor-pointer disabled:opacity-50"
                style={{
                  backgroundColor: 'var(--diff-del-text)',
                  color: '#ffffff',
                }}
              >
                {clearing ? '削除中…' : '削除を実行'}
              </button>
            </div>
          )}
        </div>
      </div>

      {/* Grouped Timeline List */}
      <div className="flex-1 overflow-y-auto p-2 space-y-3">
        {loading && items.length === 0 ? (
          <div
            className="py-10 flex items-center justify-center gap-2 text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            <Loader2 className="w-4 h-4 animate-spin" />
            <span>履歴を読み込み中…</span>
          </div>
        ) : error ? (
          <div
            className="p-3 rounded-md border text-xs"
            style={{
              backgroundColor: 'var(--diff-del-bg)',
              borderColor: 'color-mix(in srgb, var(--diff-del-text) 40%, transparent)',
              color: 'var(--diff-del-text)',
            }}
          >
            {error}
          </div>
        ) : grouped.length === 0 ? (
          <div className="py-10 px-4 text-center space-y-2">
            <Clock className="w-7 h-7 mx-auto opacity-40" style={{ color: 'var(--text-muted)' }} />
            <div className="text-xs font-medium" style={{ color: 'var(--text-secondary)' }}>
              該当する履歴がありません
            </div>
            <p className="text-[11px] leading-relaxed" style={{ color: 'var(--text-muted)' }}>
              全文検索・条文や判例の閲覧・AI 分析を行うと、自動的にここへ時系列で記録されます。
            </p>
          </div>
        ) : (
          grouped.map((group) => (
            <div key={group.label} className="space-y-1">
              <div
                className="px-1.5 py-0.5 text-[10.5px] font-semibold font-mono-ide sticky top-0 z-10"
                style={{
                  color: 'var(--text-muted)',
                  backgroundColor: 'var(--bg-surface)',
                }}
              >
                {group.label}
              </div>

              {group.items.map((item) => {
                const displayTitle =
                  item.kind === 'search'
                    ? item.query_text || item.title || '検索'
                    : item.title || item.query_text || item.action;
                const subText =
                  item.kind === 'search'
                    ? '全文検索を再実行'
                    : item.law_path && item.file
                      ? `${item.law_path}/${item.file}`
                      : item.case_id
                        ? `判例 #${item.case_id}`
                        : item.action;

                return (
                  <div
                    key={item.id}
                    className="group rounded-md border px-2.5 py-2 transition-colors flex items-start gap-2 cursor-pointer hover:border-sky-500/40"
                    style={{
                      backgroundColor: 'var(--bg-canvas)',
                      borderColor: 'var(--border-subtle)',
                    }}
                    onClick={(e) => handleActivateItem(item, e.metaKey || e.ctrlKey)}
                    role="button"
                    tabIndex={0}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') handleActivateItem(item, e.metaKey || e.ctrlKey);
                    }}
                  >
                    <div className="mt-0.5">{renderKindIcon(item.kind)}</div>
                    <div className="flex-1 min-w-0">
                      <div
                        className="text-xs font-medium truncate"
                        style={{ color: 'var(--text-primary)' }}
                        title={displayTitle}
                      >
                        {displayTitle}
                      </div>
                      <div className="flex items-center justify-between gap-2 mt-0.5">
                        <span
                          className="text-[10px] font-mono-ide truncate"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {subText}
                        </span>
                        <span
                          className="text-[10px] font-mono-ide shrink-0"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {formatTimeShort(item.created_at)}
                        </span>
                      </div>
                    </div>

                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        handleDeleteOne(item.id);
                      }}
                      title="この履歴を削除"
                      className="p-1 rounded opacity-0 group-hover:opacity-100 hover:bg-white/10 transition-opacity cursor-pointer shrink-0"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <Trash2 className="w-3 h-3" />
                    </button>
                  </div>
                );
              })}
            </div>
          ))
        )}
      </div>
    </div>
  );
}
