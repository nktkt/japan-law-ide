import { useEffect, useMemo, useRef, useState } from 'react';
import { ArrowDownToLine, UnfoldVertical } from 'lucide-react';
import type { ArticleDiffResponse, DiffRow, DiffSegment } from '../../types/api';

interface DiffRendererProps {
  diff: ArticleDiffResponse;
  style: 'split' | 'unified';
  compact?: boolean;
}

const CONTEXT_LINES = 3;

type DisplayEntry =
  | { kind: 'row'; row: DiffRow; originalIndex: number; isFirstChange: boolean }
  | { kind: 'collapsed'; omittedCount: number; startIdx: number; endIdx: number };

function renderSegments(segments: DiffSegment[], side: 'old' | 'new') {
  return segments.map((seg, idx) => {
    if (seg.op === 'delete' && side === 'old') {
      return (
        <span key={idx} className="diff-seg-del">
          {seg.text}
        </span>
      );
    }
    if (seg.op === 'insert' && side === 'new') {
      return (
        <span key={idx} className="diff-seg-add">
          {seg.text}
        </span>
      );
    }
    return <span key={idx}>{seg.text}</span>;
  });
}

export function DiffRenderer({ diff, style, compact = false }: DiffRendererProps) {
  const firstChangeIndex = useMemo(
    () => diff.rows.findIndex((r) => r.type !== 'equal'),
    [diff.rows]
  );

  const hasLongUnchangedRun = useMemo(() => {
    if (firstChangeIndex === -1) return false;
    return diff.rows.length > 12;
  }, [diff.rows.length, firstChangeIndex]);

  // Default to focused hunk view (±3 lines) on long articles with changes so users immediately see the diff
  const [changesOnly, setChangesOnly] = useState<boolean>(hasLongUnchangedRun);
  const firstChangeRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    setChangesOnly(hasLongUnchangedRun);
  }, [diff.law_path, diff.file, diff.from_sha, diff.to_sha, hasLongUnchangedRun]);

  const { entries, hunkCount, hasOmittedRows } = useMemo(() => {
    const rows = diff.rows;
    const n = rows.length;
    if (n === 0) {
      return { entries: [] as DisplayEntry[], hunkCount: 0, hasOmittedRows: false };
    }

    // Count contiguous changed hunks
    let hunks = 0;
    let inChange = false;
    for (let i = 0; i < n; i++) {
      const changed = rows[i].type !== 'equal';
      if (changed && !inChange) {
        hunks++;
        inChange = true;
      } else if (!changed) {
        inChange = false;
      }
    }

    if (!changesOnly || firstChangeIndex === -1) {
      return {
        entries: rows.map(
          (row, idx): DisplayEntry => ({
            kind: 'row',
            row,
            originalIndex: idx,
            isFirstChange: idx === firstChangeIndex,
          })
        ),
        hunkCount: hunks,
        hasOmittedRows: false,
      };
    }

    // Mark visible indices within ±CONTEXT_LINES of any changed row
    const visible = new Array<boolean>(n).fill(false);
    for (let i = 0; i < n; i++) {
      if (rows[i].type !== 'equal') {
        const start = Math.max(0, i - CONTEXT_LINES);
        const end = Math.min(n - 1, i + CONTEXT_LINES);
        for (let j = start; j <= end; j++) {
          visible[j] = true;
        }
      }
    }

    const result: DisplayEntry[] = [];
    let omittedAny = false;
    let i = 0;
    while (i < n) {
      if (visible[i]) {
        result.push({
          kind: 'row',
          row: rows[i],
          originalIndex: i,
          isFirstChange: i === firstChangeIndex,
        });
        i++;
      } else {
        const startIdx = i;
        while (i < n && !visible[i]) i++;
        const count = i - startIdx;
        // Don't collapse tiny 1-2 line gaps; just show them directly
        if (count <= 2) {
          for (let j = startIdx; j < i; j++) {
            result.push({
              kind: 'row',
              row: rows[j],
              originalIndex: j,
              isFirstChange: j === firstChangeIndex,
            });
          }
        } else {
          omittedAny = true;
          result.push({
            kind: 'collapsed',
            omittedCount: count,
            startIdx,
            endIdx: i - 1,
          });
        }
      }
    }

    return { entries: result, hunkCount: hunks, hasOmittedRows: omittedAny };
  }, [diff.rows, changesOnly, firstChangeIndex]);

  const jumpToFirstChange = () => {
    firstChangeRef.current?.scrollIntoView({ behavior: 'smooth', block: 'center' });
  };

  if (diff.rows.length === 0) {
    return (
      <div className="py-10 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
        差分はありません（内容が同一です）
      </div>
    );
  }

  const fontSize = compact ? 'text-[12px]' : 'text-[13.5px]';

  // Shared top diff controls bar (context filter + jump to first change)
  const renderControlsBar = () => {
    if (firstChangeIndex === -1) return null;
    return (
      <div
        className="px-3 py-1.5 border-b flex items-center justify-between gap-2 flex-wrap text-[11px]"
        style={{
          backgroundColor: 'var(--bg-elevated)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex items-center gap-2">
          <div
            className="flex items-center rounded border p-0.5 text-[10.5px]"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
            }}
          >
            <button
              type="button"
              onClick={() => setChangesOnly(true)}
              className="px-2 py-0.5 rounded transition-colors cursor-pointer"
              style={{
                backgroundColor: changesOnly ? 'var(--bg-active)' : 'transparent',
                color: changesOnly ? 'var(--text-primary)' : 'var(--text-muted)',
                fontWeight: changesOnly ? 600 : 400,
              }}
            >
              変更箇所のみ (±{CONTEXT_LINES}行)
            </button>
            <button
              type="button"
              onClick={() => setChangesOnly(false)}
              className="px-2 py-0.5 rounded transition-colors cursor-pointer"
              style={{
                backgroundColor: !changesOnly ? 'var(--bg-active)' : 'transparent',
                color: !changesOnly ? 'var(--text-primary)' : 'var(--text-muted)',
                fontWeight: !changesOnly ? 600 : 400,
              }}
            >
              全行 ({diff.rows.length}行)
            </button>
          </div>

          <span className="font-mono-ide text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
            {hunkCount}箇所の変更
          </span>
        </div>

        <button
          type="button"
          onClick={jumpToFirstChange}
          className="px-2 py-0.5 rounded border text-[10.5px] inline-flex items-center gap-1 transition-colors cursor-pointer hover:opacity-90"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            borderColor: 'var(--border-default)',
            color: 'var(--accent-ref)',
          }}
        >
          <ArrowDownToLine className="w-3 h-3" />
          <span>最初の変更へ</span>
        </button>
      </div>
    );
  };

  const renderCollapsedBanner = (entry: Extract<DisplayEntry, { kind: 'collapsed' }>) => (
    <button
      key={`collapsed-${entry.startIdx}`}
      type="button"
      onClick={() => setChangesOnly(false)}
      className="w-full py-1.5 px-3 flex items-center justify-center gap-1.5 text-[11px] font-mono-ide transition-colors cursor-pointer hover:opacity-90"
      style={{
        backgroundColor: 'var(--bg-surface)',
        color: 'var(--text-muted)',
      }}
    >
      <UnfoldVertical className="w-3.5 h-3.5 opacity-75" />
      <span>変更のない {entry.omittedCount} 行を省略（クリックで全行を表示）</span>
    </button>
  );

  if (style === 'unified') {
    return (
      <div
        className="rounded-md border overflow-hidden"
        style={{ borderColor: 'var(--border-default)' }}
      >
        {renderControlsBar()}
        <div
          className="px-3 py-1.5 border-b flex items-center justify-between text-[11px] font-mono-ide"
          style={{
            backgroundColor: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <span className="truncate">
            {diff.from_label} → {diff.to_label}
          </span>
          <span className="shrink-0 flex items-center gap-2 ml-2">
            <span style={{ color: 'var(--diff-add-text)' }}>+{diff.stats.added}</span>
            <span style={{ color: 'var(--diff-del-text)' }}>-{diff.stats.deleted}</span>
          </span>
        </div>

        <div className="divide-y" style={{ borderColor: 'var(--border-subtle)' }}>
          {entries.map((entry) => {
            if (entry.kind === 'collapsed') {
              return renderCollapsedBanner(entry);
            }
            const { row, originalIndex, isFirstChange } = entry;
            if (row.type === 'equal') {
              return (
                <div
                  key={originalIndex}
                  className={`flex items-stretch ${fontSize}`}
                  style={{ backgroundColor: 'var(--bg-canvas)' }}
                >
                  <span
                    className="w-10 shrink-0 px-2 py-1 text-right font-mono-ide text-[11px] select-none border-r"
                    style={{
                      color: 'var(--text-muted)',
                      borderColor: 'var(--border-subtle)',
                      backgroundColor: 'var(--bg-gutter)',
                    }}
                  >
                    {row.old_line_no ?? ''}
                  </span>
                  <span
                    className="w-10 shrink-0 px-2 py-1 text-right font-mono-ide text-[11px] select-none border-r"
                    style={{
                      color: 'var(--text-muted)',
                      borderColor: 'var(--border-subtle)',
                      backgroundColor: 'var(--bg-gutter)',
                    }}
                  >
                    {row.new_line_no ?? ''}
                  </span>
                  <span
                    className="w-5 shrink-0 py-1 text-center font-mono-ide text-[11px] select-none"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    &nbsp;
                  </span>
                  <div className="flex-1 px-2.5 py-1 legal-prose whitespace-pre-wrap">
                    {renderSegments(
                      row.new_segments.length ? row.new_segments : row.old_segments,
                      'new'
                    )}
                  </div>
                </div>
              );
            }

            return (
              <div key={originalIndex} ref={isFirstChange ? firstChangeRef : null}>
                {(row.type === 'delete' || row.type === 'replace') && (
                  <div
                    className={`flex items-stretch ${fontSize}`}
                    style={{ backgroundColor: 'var(--diff-del-bg)' }}
                  >
                    <span
                      className="w-10 shrink-0 px-2 py-1 text-right font-mono-ide text-[11px] select-none border-r"
                      style={{
                        color: 'var(--diff-del-text)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      {row.old_line_no ?? ''}
                    </span>
                    <span
                      className="w-10 shrink-0 px-2 py-1 text-right font-mono-ide text-[11px] select-none border-r"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    />
                    <span
                      className="w-5 shrink-0 py-1 text-center font-mono-ide font-bold text-[11px] select-none"
                      style={{ color: 'var(--diff-del-text)' }}
                    >
                      -
                    </span>
                    <div className="flex-1 px-2.5 py-1 legal-prose whitespace-pre-wrap">
                      {renderSegments(row.old_segments, 'old')}
                    </div>
                  </div>
                )}

                {(row.type === 'insert' || row.type === 'replace') && (
                  <div
                    className={`flex items-stretch ${fontSize}`}
                    style={{ backgroundColor: 'var(--diff-add-bg)' }}
                  >
                    <span
                      className="w-10 shrink-0 px-2 py-1 text-right font-mono-ide text-[11px] select-none border-r"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    />
                    <span
                      className="w-10 shrink-0 px-2 py-1 text-right font-mono-ide text-[11px] select-none border-r"
                      style={{
                        color: 'var(--diff-add-text)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      {row.new_line_no ?? ''}
                    </span>
                    <span
                      className="w-5 shrink-0 py-1 text-center font-mono-ide font-bold text-[11px] select-none"
                      style={{ color: 'var(--diff-add-text)' }}
                    >
                      +
                    </span>
                    <div className="flex-1 px-2.5 py-1 legal-prose whitespace-pre-wrap">
                      {renderSegments(row.new_segments, 'new')}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
        {hasOmittedRows && (
          <div
            className="px-3 py-1 border-t text-center text-[10.5px]"
            style={{
              backgroundColor: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            変更箇所の前後 {CONTEXT_LINES} 行のみを表示中
          </div>
        )}
      </div>
    );
  }

  // Side-by-Side Split Diff
  return (
    <div
      className="rounded-md border overflow-hidden"
      style={{ borderColor: 'var(--border-default)' }}
    >
      {renderControlsBar()}
      {/* Header Row */}
      <div
        className="grid grid-cols-2 border-b text-[11px] font-mono-ide"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderColor: 'var(--border-default)',
        }}
      >
        <div
          className="px-3 py-1.5 border-r flex items-center justify-between gap-2 min-w-0"
          style={{ borderColor: 'var(--border-default)' }}
        >
          <span className="truncate" style={{ color: 'var(--text-secondary)' }}>
            旧: {diff.from_label}
          </span>
          <span className="shrink-0" style={{ color: 'var(--diff-del-text)' }}>
            -{diff.stats.deleted}
          </span>
        </div>
        <div className="px-3 py-1.5 flex items-center justify-between gap-2 min-w-0">
          <span className="truncate" style={{ color: 'var(--text-secondary)' }}>
            新: {diff.to_label}
          </span>
          <span className="shrink-0" style={{ color: 'var(--diff-add-text)' }}>
            +{diff.stats.added}
          </span>
        </div>
      </div>

      {/* Diff Rows */}
      <div className="divide-y" style={{ borderColor: 'var(--border-subtle)' }}>
        {entries.map((entry) => {
          if (entry.kind === 'collapsed') {
            return renderCollapsedBanner(entry);
          }

          const { row, originalIndex, isFirstChange } = entry;
          const oldBg =
            row.type === 'delete' || row.type === 'replace'
              ? 'var(--diff-del-bg)'
              : row.type === 'insert'
                ? 'var(--bg-gutter)'
                : 'var(--bg-canvas)';
          const newBg =
            row.type === 'insert' || row.type === 'replace'
              ? 'var(--diff-add-bg)'
              : row.type === 'delete'
                ? 'var(--bg-gutter)'
                : 'var(--bg-canvas)';

          return (
            <div
              key={originalIndex}
              ref={isFirstChange ? firstChangeRef : null}
              className={`grid grid-cols-2 ${fontSize}`}
            >
              {/* Old (Left) */}
              <div
                className="flex items-stretch border-r min-w-0"
                style={{
                  backgroundColor: oldBg,
                  borderColor: 'var(--border-default)',
                }}
              >
                <span
                  className="w-10 shrink-0 px-2 py-1 text-right font-mono-ide text-[11px] select-none border-r"
                  style={{
                    color:
                      row.type === 'delete' || row.type === 'replace'
                        ? 'var(--diff-del-text)'
                        : 'var(--text-muted)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  {row.old_line_no ?? ''}
                </span>
                <div className="flex-1 px-2.5 py-1 legal-prose whitespace-pre-wrap min-w-0">
                  {row.type !== 'insert' ? renderSegments(row.old_segments, 'old') : null}
                </div>
              </div>

              {/* New (Right) */}
              <div className="flex items-stretch min-w-0" style={{ backgroundColor: newBg }}>
                <span
                  className="w-10 shrink-0 px-2 py-1 text-right font-mono-ide text-[11px] select-none border-r"
                  style={{
                    color:
                      row.type === 'insert' || row.type === 'replace'
                        ? 'var(--diff-add-text)'
                        : 'var(--text-muted)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  {row.new_line_no ?? ''}
                </span>
                <div className="flex-1 px-2.5 py-1 legal-prose whitespace-pre-wrap min-w-0">
                  {row.type !== 'delete' ? renderSegments(row.new_segments, 'new') : null}
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
