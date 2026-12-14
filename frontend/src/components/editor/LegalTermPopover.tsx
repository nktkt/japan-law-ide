import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { ArrowLeftRight, BookOpenCheck, Info } from 'lucide-react';
import type { LegalTermEntry } from '../../data/legalTermsUx';

export interface ActiveLegalTermHover {
  entry: LegalTermEntry;
  rect: DOMRect;
}

interface LegalTermPopoverProps {
  hover: ActiveLegalTermHover | null;
  onMouseEnterPopover: () => void;
  onMouseLeavePopover: () => void;
  onDismiss?: () => void;
}

const POPOVER_WIDTH = 360;
const EDGE_MARGIN = 12;

export function LegalTermPopover({
  hover,
  onMouseEnterPopover,
  onMouseLeavePopover,
  onDismiss,
}: LegalTermPopoverProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState<{ top: number; left: number }>({ top: -9999, left: -9999 });

  // Dismiss cleanly on Escape, click/mousedown outside popover, or page/container scroll
  useEffect(() => {
    if (!hover || !onDismiss) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onDismiss();
    };
    const handleMouseDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        onDismiss();
      }
    };
    const handleScroll = (e: Event) => {
      if (containerRef.current && containerRef.current.contains(e.target as Node)) {
        return;
      }
      onDismiss();
    };
    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('mousedown', handleMouseDown, true);
    window.addEventListener('scroll', handleScroll, true);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('mousedown', handleMouseDown, true);
      window.removeEventListener('scroll', handleScroll, true);
    };
  }, [hover, onDismiss]);

  useLayoutEffect(() => {
    if (!hover) return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const actualWidth = Math.min(POPOVER_WIDTH, vw - EDGE_MARGIN * 2);
    const measuredHeight = containerRef.current?.offsetHeight || 180;

    let left = hover.rect.left;
    if (left + actualWidth > vw - EDGE_MARGIN) {
      left = vw - actualWidth - EDGE_MARGIN;
    }
    left = Math.max(EDGE_MARGIN, left);

    const spaceBelow = vh - hover.rect.bottom - EDGE_MARGIN;
    const spaceAbove = hover.rect.top - EDGE_MARGIN;
    let top: number;
    if (spaceBelow >= measuredHeight || spaceBelow >= spaceAbove) {
      top = Math.min(hover.rect.bottom + 6, vh - measuredHeight - EDGE_MARGIN);
    } else {
      top = Math.max(EDGE_MARGIN, hover.rect.top - measuredHeight - 6);
    }
    top = Math.max(EDGE_MARGIN, top);

    setPos({ top, left });
  }, [hover]);

  if (!hover) return null;

  const { entry } = hover;

  return createPortal(
    <div
      ref={containerRef}
      data-testid="legal-term-popover"
      onMouseEnter={onMouseEnterPopover}
      onMouseLeave={onMouseLeavePopover}
      style={{
        position: 'fixed',
        top: `${pos.top}px`,
        left: `${pos.left}px`,
        width: `min(${POPOVER_WIDTH}px, calc(100vw - 24px))`,
        backgroundColor: 'var(--bg-elevated)',
        boxShadow: 'var(--shadow-popover)',
        zIndex: 45,
      }}
      className="rounded-lg overflow-hidden border"
    >
      {/* Header */}
      <div
        className="px-3 py-2 border-b flex items-center justify-between gap-2"
        style={{
          borderColor: 'var(--border-subtle)',
          backgroundColor: 'var(--accent-legal-term-bg)',
        }}
      >
        <div className="flex items-center gap-2 min-w-0">
          <BookOpenCheck className="w-3.5 h-3.5 shrink-0" style={{ color: 'var(--accent-legal-term)' }} />
          <span className="text-xs font-bold truncate" style={{ color: 'var(--text-primary)' }}>
            {entry.term}
          </span>
          <span className="text-[11px] font-mono-ide shrink-0" style={{ color: 'var(--text-secondary)' }}>
            （{entry.reading}）
          </span>
        </div>
        <span
          className="px-1.5 py-0.5 rounded text-[9.5px] font-semibold shrink-0"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            color: 'var(--accent-legal-term)',
          }}
        >
          {entry.category}
        </span>
      </div>

      {/* Body */}
      <div className="p-3 space-y-2.5 text-xs">
        <p className="leading-relaxed" style={{ color: 'var(--text-primary)' }}>
          {entry.shortSummary}
        </p>

        {entry.everydayDiff && (
          <div
            className="px-2.5 py-2 rounded-md border text-[11px] leading-relaxed flex items-start gap-1.5"
            style={{
              backgroundColor: 'var(--note-amber-bg)',
              borderColor: 'var(--note-amber-border)',
              color: 'var(--note-amber)',
            }}
          >
            <Info className="w-3.5 h-3.5 shrink-0 mt-0.5" />
            <div>
              <span className="font-semibold">日常語との違い：</span>
              <span>{entry.everydayDiff}</span>
            </div>
          </div>
        )}

        {(entry.contrastTerm || entry.example) && (
          <div
            className="pt-2 border-t space-y-1.5 text-[11px]"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            {entry.contrastTerm && (
              <div className="flex items-center gap-1.5" style={{ color: 'var(--text-secondary)' }}>
                <ArrowLeftRight className="w-3 h-3 shrink-0" style={{ color: 'var(--accent-legal-term)' }} />
                <span>対比・関連語:</span>
                <span className="font-semibold" style={{ color: 'var(--text-primary)' }}>
                  {entry.contrastTerm}
                </span>
              </div>
            )}
            {entry.example && (
              <div
                className="font-mono-ide text-[10.5px] px-2 py-1 rounded"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  color: 'var(--text-muted)',
                }}
              >
                {entry.example}
              </div>
            )}
          </div>
        )}
      </div>
    </div>,
    document.body
  );
}
