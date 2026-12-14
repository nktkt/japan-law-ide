import { useEffect, useMemo, useState } from 'react';
import {
  ArrowRight,
  Columns2,
  GitCommitHorizontal,
  History,
  Loader2,
  Rows2,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  ArticleDiffResponse,
  DiffSelection,
  RevisionEntry,
} from '../../types/api';
import { DiffRenderer } from './DiffRenderer';

interface ArticleDiffViewProps {
  lawPath: string;
  file: string;
  revisions: RevisionEntry[];
  historyLoading: boolean;
  initialSelection?: DiffSelection;
  diffStyle: 'split' | 'unified';
  onChangeDiffStyle: (style: 'split' | 'unified') => void;
}

export function ArticleDiffView({
  lawPath,
  file,
  revisions,
  historyLoading,
  initialSelection,
  diffStyle,
  onChangeDiffStyle,
}: ArticleDiffViewProps) {
  const [fromSha, setFromSha] = useState<string>('');
  const [toSha, setToSha] = useState<string>('');
  const [fromDate, setFromDate] = useState<string | undefined>(undefined);
  const [toDate, setToDate] = useState<string | undefined>(undefined);

  const [diff, setDiff] = useState<ArticleDiffResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Sync revision defaults or external selection (e.g. from Blame / History / Time-Travel)
  useEffect(() => {
    if (initialSelection?.fromDate || initialSelection?.toDate) {
      setFromSha('');
      setToSha('');
      setFromDate(initialSelection.fromDate);
      setToDate(initialSelection.toDate);
      return;
    }

    setFromDate(undefined);
    setToDate(undefined);

    if (initialSelection?.toSha) {
      const idx = revisions.findIndex((r) => r.commit_sha === initialSelection.toSha);
      if (initialSelection.fromSha) {
        setFromSha(initialSelection.fromSha);
        setToSha(initialSelection.toSha);
      } else if (idx >= 0 && idx + 1 < revisions.length) {
        setFromSha(revisions[idx + 1].commit_sha);
        setToSha(revisions[idx].commit_sha);
      } else {
        // Oldest revision (idx === revisions.length - 1) or commit outside history list:
        // leave fromSha empty so backend diffs "(初版以前)" -> toSha
        setFromSha('');
        setToSha(initialSelection.toSha);
      }
      return;
    }

    if (revisions.length >= 2) {
      setFromSha(revisions[1].commit_sha);
      setToSha(revisions[0].commit_sha);
    } else if (revisions.length === 1) {
      setFromSha(revisions[0].commit_sha);
      setToSha(revisions[0].commit_sha);
    } else {
      setFromSha('');
      setToSha('');
    }
  }, [lawPath, file, revisions, initialSelection]);

  // Fetch diff
  useEffect(() => {
    if (!fromSha && !toSha && !fromDate && !toDate) {
      setDiff(null);
      return;
    }

    const controller = new AbortController();
    setLoading(true);
    setError(null);

    api
      .getArticleDiff(
        {
          law: lawPath,
          file,
          from_sha: fromSha || undefined,
          to_sha: toSha || undefined,
          from_date: fromDate,
          to_date: toDate,
        },
        controller.signal
      )
      .then((res) => setDiff(res))
      .catch((err) => {
        if (err?.name !== 'AbortError') {
          setError(err?.message || '差分の取得に失敗しました');
        }
      })
      .finally(() => setLoading(false));

    return () => controller.abort();
  }, [lawPath, file, fromSha, toSha, fromDate, toDate]);

  const selectedToRevision = useMemo(
    () => revisions.find((r) => r.commit_sha === toSha) || null,
    [revisions, toSha]
  );

  const formatRevOption = (rev: RevisionEntry, idx: number) => {
    const datePart = rev.in_force || rev.promulgated || '日付不明';
    const lawPart = rev.amending_laws[0] || rev.subject || rev.author || rev.commit_sha.slice(0, 7);
    const shortLaw = Array.from(lawPart).length > 26
      ? Array.from(lawPart).slice(0, 25).join('') + '…'
      : lawPart;
    return `${idx === 0 ? '[最新] ' : ''}${datePart} — ${shortLaw}`;
  };

  if (historyLoading) {
    return (
      <div
        className="flex-1 flex items-center justify-center gap-2 text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>改正履歴を読み込み中…</span>
      </div>
    );
  }

  if (revisions.length <= 1 && !fromDate && !initialSelection?.toSha) {
    return (
      <div className="flex-1 flex flex-col items-center justify-center p-8 text-center space-y-2">
        <History className="w-8 h-8 opacity-30" style={{ color: 'var(--text-muted)' }} />
        <div className="text-sm font-semibold" style={{ color: 'var(--text-primary)' }}>
          比較可能な改正履歴がありません
        </div>
        <p className="text-xs max-w-sm" style={{ color: 'var(--text-muted)' }}>
          この条文は e-Gov 収録以降の改正コミットが1件のみ（または初期版のみ）です。
        </p>
      </div>
    );
  }

  return (
    <div className="flex flex-col h-full min-h-0">
      {/* Diff Selector Toolbar */}
      <div
        className="px-3 py-2 border-b flex items-center justify-between gap-2 flex-wrap shrink-0"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex items-center gap-1.5 flex-wrap min-w-0">
          {fromDate && (
            <span
              className="h-7 px-2.5 rounded border text-xs font-mono-ide inline-flex items-center gap-1.5"
              style={{
                backgroundColor: 'var(--accent-timetravel-bg)',
                borderColor: 'var(--accent-timetravel-border)',
                color: 'var(--accent-timetravel)',
              }}
            >
              時点比較: {fromDate} → {toDate || '現行'}
            </span>
          )}
          <select
            value={fromSha}
            onChange={(e) => {
              setFromDate(undefined);
              setToDate(undefined);
              setFromSha(e.target.value);
            }}
            className="h-7 px-2 rounded border text-xs max-w-[240px] outline-none"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-primary)',
            }}
          >
            {!fromSha && (
              <option value="">
                旧: {fromDate ? `（時点: ${fromDate}）` : '（初版以前）'}
              </option>
            )}
            {fromSha && !revisions.some((r) => r.commit_sha === fromSha) && (
              <option value={fromSha}>旧: {fromSha.slice(0, 8)}</option>
            )}
            {revisions.map((r, i) => (
              <option key={r.commit_sha} value={r.commit_sha}>
                旧: {formatRevOption(r, i)}
              </option>
            ))}
          </select>

          <ArrowRight className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--text-muted)' }} />

          <select
            value={toSha}
            onChange={(e) => {
              setFromDate(undefined);
              setToDate(undefined);
              setToSha(e.target.value);
            }}
            className="h-7 px-2 rounded border text-xs max-w-[240px] outline-none"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-primary)',
            }}
          >
            {!toSha && (
              <option value="">
                新: {toDate ? `（時点: ${toDate}）` : '（現行）'}
              </option>
            )}
            {toSha && !revisions.some((r) => r.commit_sha === toSha) && (
              <option value={toSha}>新: {toSha.slice(0, 8)}</option>
            )}
            {revisions.map((r, i) => (
              <option key={r.commit_sha} value={r.commit_sha}>
                新: {formatRevOption(r, i)}
              </option>
            ))}
          </select>

          {revisions.length >= 2 && (
            <button
              onClick={() => {
                setFromDate(undefined);
                setToDate(undefined);
                setFromSha(revisions[1].commit_sha);
                setToSha(revisions[0].commit_sha);
              }}
              className="h-7 px-2 rounded border text-[11px] cursor-pointer"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-secondary)',
              }}
            >
              直前の版との差分
            </button>
          )}
        </div>

        {/* Split / Unified toggle */}
        <div
          className="flex items-center rounded border p-0.5 text-[11px]"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            borderColor: 'var(--border-default)',
          }}
        >
          <button
            onClick={() => onChangeDiffStyle('split')}
            className="px-2 py-0.5 rounded flex items-center gap-1 cursor-pointer"
            style={{
              backgroundColor: diffStyle === 'split' ? 'var(--bg-active)' : 'transparent',
              color: diffStyle === 'split' ? 'var(--text-primary)' : 'var(--text-muted)',
            }}
          >
            <Columns2 className="w-3 h-3" />
            <span>左右</span>
          </button>
          <button
            onClick={() => onChangeDiffStyle('unified')}
            className="px-2 py-0.5 rounded flex items-center gap-1 cursor-pointer"
            style={{
              backgroundColor: diffStyle === 'unified' ? 'var(--bg-active)' : 'transparent',
              color: diffStyle === 'unified' ? 'var(--text-primary)' : 'var(--text-muted)',
            }}
          >
            <Rows2 className="w-3 h-3" />
            <span>統合</span>
          </button>
        </div>
      </div>

      {/* Commit Metadata Banner */}
      {selectedToRevision && (
        <div
          className="px-4 py-2 border-b flex items-center justify-between flex-wrap gap-2 text-xs shrink-0"
          style={{
            backgroundColor: 'var(--bg-gutter)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex items-center gap-2 min-w-0">
            <GitCommitHorizontal
              className="w-4 h-4 shrink-0"
              style={{ color: 'var(--accent-ref)' }}
            />
            <span className="font-semibold truncate" style={{ color: 'var(--text-primary)' }}>
              {selectedToRevision.amending_laws.join(' / ') ||
                selectedToRevision.subject ||
                selectedToRevision.author}
            </span>
          </div>
          <div
            className="flex items-center gap-3 font-mono-ide text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            {selectedToRevision.in_force && (
              <span>施行日: {selectedToRevision.in_force}</span>
            )}
            {selectedToRevision.promulgated && (
              <span>公布日: {selectedToRevision.promulgated}</span>
            )}
            <span>{selectedToRevision.commit_sha.slice(0, 8)}</span>
          </div>
        </div>
      )}

      {/* Diff Body */}
      <div className="flex-1 overflow-y-auto p-4">
        {loading ? (
          <div
            className="py-12 flex items-center justify-center gap-2 text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            <Loader2 className="w-4 h-4 animate-spin" />
            <span>差分を計算中…</span>
          </div>
        ) : error ? (
          <div className="p-4 rounded-md border text-xs" style={{ color: 'var(--diff-del-text)' }}>
            {error}
          </div>
        ) : diff ? (
          <DiffRenderer diff={diff} style={diffStyle} />
        ) : null}
      </div>
    </div>
  );
}
