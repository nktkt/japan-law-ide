import { useState } from 'react';
import {
  ArrowRight,
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronUp,
  Columns2,
  Copy,
  Info,
  Zap,
} from 'lucide-react';
import type { JunyoExpansion } from '../../types/api';
import { formatArticleLabel } from '../../utils/format';

interface JunyoExpansionCardProps {
  expansion: JunyoExpansion;
  expanded: boolean;
  onToggle: () => void;
  onOpenTarget: (
    lawPath: string,
    file: string,
    lawTitle: string,
    openToSide: boolean,
    highlightPara?: number | null
  ) => void;
}

export function JunyoExpansionCard({
  expansion,
  expanded,
  onToggle,
  onOpenTarget,
}: JunyoExpansionCardProps) {
  const [viewMode, setViewMode] = useState<'highlight' | 'final'>('highlight');
  const [copied, setCopied] = useState(false);

  const targetArticleLabel = formatArticleLabel(
    expansion.target_article_num,
    expansion.target_file
  );
  const paraSuffix =
    expansion.target_paras && expansion.target_paras.length > 0
      ? ` 第${expansion.target_paras.join('・')}項`
      : '';
  const subCount = expansion.substitutions.length;
  const firstPara =
    expansion.target_paras && expansion.target_paras.length > 0
      ? expansion.target_paras[0]
      : null;

  const handleCopyExpanded = async () => {
    const header = `${expansion.target_law_title} ${targetArticleLabel}${paraSuffix}（準用・読替え展開）`;
    const body =
      expansion.expanded_paragraphs.length > 0
        ? expansion.expanded_paragraphs.map((p) => p.expanded_text).join('\n')
        : expansion.expanded_text;
    try {
      await navigator.clipboard.writeText(`${header}\n${body}`);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  if (!expanded) {
    return (
      <div className="max-w-[82ch] my-1">
        <button
          type="button"
          onClick={onToggle}
          className="w-full px-2.5 py-1.5 rounded-md border flex items-center justify-between gap-2 text-left transition-colors cursor-pointer hover:opacity-95"
          style={{
            backgroundColor: 'var(--accent-junyo-bg)',
            borderColor: 'var(--accent-junyo-border)',
            color: 'var(--accent-junyo)',
          }}
          title="クリックして準用・読替えマクロを展開"
        >
          <span className="flex items-center gap-1.5 min-w-0 text-[11.5px] font-medium">
            <Zap className="w-3.5 h-3.5 shrink-0" />
            <span className="truncate">
              準用・読替えを展開:{' '}
              <strong className="font-semibold">
                {expansion.target_law_title} {targetArticleLabel}
                {paraSuffix}
              </strong>
              {subCount > 0 ? `（読替え ${subCount}件）` : '（準用）'}
            </span>
          </span>
          <span className="inline-flex items-center gap-1 text-[10.5px] shrink-0 opacity-85">
            <span>展開</span>
            <ChevronDown className="w-3.5 h-3.5" />
          </span>
        </button>
      </div>
    );
  }

  return (
    <div
      className="max-w-[82ch] my-2 rounded-lg border overflow-hidden"
      style={{
        backgroundColor: 'var(--bg-elevated)',
        borderColor: 'var(--accent-junyo-border)',
        borderLeftWidth: '3px',
        borderLeftColor: 'var(--accent-junyo)',
      }}
    >
      {/* Header Bar */}
      <div
        className="px-3 py-2 border-b flex items-center justify-between gap-2 flex-wrap select-none"
        style={{
          backgroundColor: 'var(--accent-junyo-bg)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {/* Target Title + Badges */}
        <div className="flex items-center gap-1.5 min-w-0 flex-wrap">
          <Zap className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-junyo)' }} />
          <span
            className="text-xs font-bold truncate"
            style={{ color: 'var(--text-primary)' }}
          >
            {expansion.target_law_title} {targetArticleLabel}
            {paraSuffix}
          </span>
          {expansion.target_caption && (
            <span
              className="text-[11px] truncate"
              style={{ color: 'var(--text-secondary)' }}
            >
              {expansion.target_caption}
            </span>
          )}
          <span
            className="px-1.5 py-0.5 rounded font-mono-ide text-[10px] font-semibold shrink-0"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              color: 'var(--accent-junyo)',
              border: '1px solid var(--accent-junyo-border)',
            }}
          >
            {subCount > 0 ? `読替え ${subCount}件` : '準用'}
          </span>
        </div>

        {/* Mode Toggle + Quick Actions */}
        <div className="flex items-center gap-1.5 flex-wrap shrink-0">
          {/* 読替えハイライト | 完成文 segmented toggle */}
          <div
            className="inline-flex items-center rounded border p-0.5 text-[10.5px]"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
            }}
          >
            <button
              type="button"
              onClick={() => setViewMode('highlight')}
              className="px-2 py-0.5 rounded transition-colors cursor-pointer"
              style={{
                backgroundColor:
                  viewMode === 'highlight' ? 'var(--accent-junyo-bg)' : 'transparent',
                color:
                  viewMode === 'highlight' ? 'var(--accent-junyo)' : 'var(--text-muted)',
                fontWeight: viewMode === 'highlight' ? 600 : 400,
              }}
            >
              読替えハイライト
            </button>
            <button
              type="button"
              onClick={() => setViewMode('final')}
              className="px-2 py-0.5 rounded transition-colors cursor-pointer"
              style={{
                backgroundColor: viewMode === 'final' ? 'var(--bg-active)' : 'transparent',
                color: viewMode === 'final' ? 'var(--text-primary)' : 'var(--text-muted)',
                fontWeight: viewMode === 'final' ? 600 : 400,
              }}
            >
              完成文
            </button>
          </div>

          <button
            type="button"
            onClick={handleCopyExpanded}
            className="h-6 px-2 rounded border text-[10.5px] inline-flex items-center gap-1 transition-colors cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: copied ? 'var(--diff-add-text)' : 'var(--text-secondary)',
            }}
            title="読替え後の完成文をコピー"
          >
            {copied ? (
              <Check className="w-3 h-3" style={{ color: 'var(--diff-add-text)' }} />
            ) : (
              <Copy className="w-3 h-3" />
            )}
            <span>{copied ? 'コピー済' : '完成文をコピー'}</span>
          </button>

          <button
            type="button"
            onClick={() =>
              onOpenTarget(
                expansion.target_law,
                expansion.target_file,
                expansion.target_law_title,
                false,
                firstPara
              )
            }
            className="h-6 px-2 rounded border text-[10.5px] inline-flex items-center gap-1 transition-colors cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--accent-ref)',
            }}
            title="準用元の条文へ移動"
          >
            <ArrowUpRight className="w-3 h-3" />
            <span>元条文へ</span>
          </button>

          <button
            type="button"
            onClick={() =>
              onOpenTarget(
                expansion.target_law,
                expansion.target_file,
                expansion.target_law_title,
                true,
                firstPara
              )
            }
            className="h-6 px-2 rounded border text-[10.5px] inline-flex items-center gap-1 transition-colors cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
            title="準用元の条文を分割ペインで開く"
          >
            <Columns2 className="w-3 h-3" />
            <span>分割で開く</span>
          </button>

          <button
            type="button"
            onClick={onToggle}
            className="h-6 w-6 rounded border inline-flex items-center justify-center transition-colors cursor-pointer hover:bg-white/5"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-muted)',
            }}
            title="折りたたむ"
          >
            <ChevronUp className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Substitution Rules Table / Pill Strip */}
      {subCount > 0 && (
        <div
          className="px-3 py-2 border-b space-y-1.5"
          style={{
            backgroundColor: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div
            className="text-[10px] font-semibold tracking-wide flex items-center justify-between"
            style={{ color: 'var(--text-muted)' }}
          >
            <span>適用された読替えルール</span>
            <span className="font-mono-ide">{subCount}件</span>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {expansion.substitutions.map((sub, idx) => (
              <div
                key={`${sub.old_text}-${sub.new_text}-${idx}`}
                className="max-w-full px-2 py-1 rounded border text-[11px] inline-flex items-center gap-1.5 flex-wrap break-words"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                {sub.scope_note && (
                  <span
                    className="px-1 py-0 rounded text-[9.5px] font-mono-ide"
                    style={{
                      backgroundColor: 'var(--bg-hover)',
                      color: 'var(--text-muted)',
                    }}
                  >
                    {sub.scope_note}
                  </span>
                )}
                <span className="junyo-seg-del text-[11px]">「{sub.old_text}」</span>
                <ArrowRight className="w-3 h-3 shrink-0" style={{ color: 'var(--text-muted)' }} />
                <span className="junyo-seg-ins text-[11px]">「{sub.new_text}」</span>
                {sub.applied_count > 0 && (
                  <span
                    className="font-mono-ide text-[9.5px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    ×{sub.applied_count}
                  </span>
                )}
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Expanded Statutory Paragraphs */}
      <div
        className="px-3.5 py-2.5 space-y-2"
        style={{ backgroundColor: 'var(--bg-canvas)' }}
      >
        {expansion.expanded_paragraphs.length > 0 ? (
          expansion.expanded_paragraphs.map((para, pIdx) => (
            <div
              key={`${para.para_num ?? 'p'}-${pIdx}`}
              className="legal-prose text-[13.5px] leading-relaxed"
              style={{ color: 'var(--text-primary)' }}
            >
              {para.para_num !== null && para.para_num !== undefined && para.para_num >= 1 && (
                <span
                  className="inline-block mr-2 px-1.5 py-0 rounded font-mono-ide text-[10px] align-middle select-none"
                  style={{
                    backgroundColor: 'var(--bg-hover)',
                    color: 'var(--text-muted)',
                  }}
                >
                  §{para.para_num}
                </span>
              )}
              {viewMode === 'highlight' && para.segments.length > 0 ? (
                para.segments.map((seg, sIdx) => {
                  if (seg.op === 'delete') {
                    return (
                      <del key={sIdx} className="junyo-seg-del">
                        {seg.text}
                      </del>
                    );
                  }
                  if (seg.op === 'insert') {
                    return (
                      <ins key={sIdx} className="junyo-seg-ins no-underline">
                        {seg.text}
                      </ins>
                    );
                  }
                  return <span key={sIdx}>{seg.text}</span>;
                })
              ) : (
                <span>{para.expanded_text}</span>
              )}
            </div>
          ))
        ) : (
          <div
            className="legal-prose text-[13.5px] whitespace-pre-wrap"
            style={{ color: 'var(--text-primary)' }}
          >
            {expansion.expanded_text}
          </div>
        )}
      </div>

      {/* Optional Nested Junyo Info Note */}
      {expansion.nested_junyo_note && (
        <div
          className="px-3 py-1.5 border-t flex items-center gap-1.5 text-[11px]"
          style={{
            backgroundColor: 'var(--bg-gutter)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <Info className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-junyo)' }} />
          <span>{expansion.nested_junyo_note}</span>
        </div>
      )}
    </div>
  );
}
