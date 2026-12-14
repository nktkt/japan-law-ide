import { useEffect, useRef, useState } from 'react';
import { Check, ChevronDown, Copy } from 'lucide-react';

export interface CitationCopyOption {
  id: string;
  label: string;
  description?: string;
  preview?: string;
  getText: () => string;
}

interface CitationCopyMenuProps {
  options: CitationCopyOption[];
  buttonLabel?: string;
  align?: 'left' | 'right';
}

export function CitationCopyMenu({
  options,
  buttonLabel = '引用コピー',
  align = 'right',
}: CitationCopyMenuProps) {
  const [open, setOpen] = useState(false);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current) window.clearTimeout(timerRef.current);
    };
  }, []);

  useEffect(() => {
    if (!open) return;
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    window.addEventListener('keydown', handleKey);
    return () => window.removeEventListener('keydown', handleKey);
  }, [open]);

  const copyOption = async (opt: CitationCopyOption) => {
    try {
      await navigator.clipboard.writeText(opt.getText());
      setCopiedId(opt.id);
      if (timerRef.current) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => setCopiedId(null), 1700);
    } catch {
      // ignore clipboard errors in restricted environments
    }
    setOpen(false);
  };

  const defaultOption = options[0];
  const isCopied = copiedId !== null;

  return (
    <div ref={menuRef} className="relative inline-flex items-center">
      <div
        className="h-6 rounded border inline-flex items-stretch overflow-hidden text-[11px]"
        style={{
          backgroundColor: 'var(--bg-canvas)',
          borderColor: open
            ? 'var(--accent-primary)'
            : isCopied
              ? 'color-mix(in srgb, var(--diff-add-text) 55%, transparent)'
              : 'var(--border-default)',
          color: isCopied ? 'var(--diff-add-text)' : 'var(--text-secondary)',
        }}
      >
        {/* Primary quick-copy button (copies default citation format) */}
        <button
          type="button"
          data-testid="citation-copy-quick"
          onClick={() => {
            if (defaultOption) copyOption(defaultOption);
          }}
          className="px-2 inline-flex items-center gap-1 hover:bg-white/5 transition-colors cursor-pointer"
          title={
            defaultOption
              ? `クリックで「${defaultOption.label}」を即コピー`
              : '引用をコピー'
          }
        >
          {isCopied ? (
            <Check className="w-3 h-3 shrink-0" style={{ color: 'var(--diff-add-text)' }} />
          ) : (
            <Copy className="w-3 h-3 shrink-0" />
          )}
          <span className="hidden sm:inline whitespace-nowrap">
            {isCopied ? 'コピー済' : buttonLabel}
          </span>
        </button>

        {/* Dropdown caret button */}
        <button
          type="button"
          data-testid="citation-copy-dropdown"
          aria-label="引用形式を選択"
          aria-expanded={open}
          aria-haspopup="menu"
          onClick={() => setOpen((v) => !v)}
          className="px-1.5 border-l inline-flex items-center justify-center hover:bg-white/5 transition-colors cursor-pointer"
          style={{
            borderColor: 'var(--border-subtle)',
            color: open ? 'var(--accent-primary)' : 'var(--text-muted)',
          }}
          title="引用フォーマットを選択（4形式）"
        >
          <ChevronDown className="w-3 h-3" />
        </button>
      </div>

      {open && (
        <>
          <div className="fixed inset-0 z-40" onClick={() => setOpen(false)} />
          <div
            role="menu"
            className={`absolute top-full mt-1.5 w-72 rounded-lg border py-1 z-50 ${
              align === 'right' ? 'right-0' : 'left-0'
            }`}
            style={{
              backgroundColor: 'var(--bg-elevated)',
              borderColor: 'var(--border-default)',
              boxShadow: 'var(--shadow-popover)',
            }}
          >
            <div
              className="px-2.5 py-1 border-b text-[10px] font-semibold flex items-center justify-between"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-muted)',
              }}
            >
              <span>引用フォーマットを選択してコピー</span>
              <span className="font-mono-ide">{options.length}形式</span>
            </div>
            <div className="py-0.5">
              {options.map((opt, idx) => {
                const activeCopied = copiedId === opt.id;
                return (
                  <button
                    key={opt.id}
                    role="menuitem"
                    type="button"
                    onClick={() => copyOption(opt)}
                    className="w-full text-left px-2.5 py-1.5 flex items-start justify-between gap-2 hover:bg-white/5 transition-colors cursor-pointer"
                  >
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <div className="flex items-center gap-1.5">
                        <span
                          className="text-[11.5px] font-medium truncate"
                          style={{ color: 'var(--text-primary)' }}
                        >
                          {opt.label}
                        </span>
                        {idx === 0 && (
                          <span
                            className="px-1 py-0 rounded text-[9px] font-mono-ide shrink-0"
                            style={{
                              backgroundColor: 'var(--accent-ref-bg)',
                              color: 'var(--accent-ref)',
                            }}
                          >
                            既定
                          </span>
                        )}
                      </div>
                      {opt.description && (
                        <div
                          className="text-[10px] truncate"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {opt.description}
                        </div>
                      )}
                      {opt.preview && (
                        <div
                          className="text-[10px] font-mono-ide truncate px-1.5 py-0.5 rounded mt-0.5"
                          style={{
                            backgroundColor: 'var(--bg-canvas)',
                            color: 'var(--text-secondary)',
                          }}
                        >
                          {opt.preview}
                        </div>
                      )}
                    </div>
                    <span className="pt-0.5 shrink-0" style={{ color: 'var(--text-muted)' }}>
                      {activeCopied ? (
                        <Check className="w-3.5 h-3.5" style={{ color: 'var(--diff-add-text)' }} />
                      ) : (
                        <Copy className="w-3 h-3 opacity-60" />
                      )}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        </>
      )}
    </div>
  );
}
