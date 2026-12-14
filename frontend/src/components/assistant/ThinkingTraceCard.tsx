import { useState } from 'react';
import {
  Brain,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Loader2,
  Search,
  Sparkles,
  Square,
  FileSearch,
} from 'lucide-react';
import type { ThinkingStep } from '../../types/api';
import { SafeMarkdown } from './SafeMarkdown';

function renderStepIcon(phase: string, status: string) {
  if (status === 'running') {
    return (
      <Loader2
        className="w-3.5 h-3.5 animate-spin shrink-0 mt-0.5"
        style={{ color: 'var(--accent-ai)' }}
      />
    );
  }
  if (status === 'done') {
    return (
      <CheckCircle2
        className="w-3.5 h-3.5 shrink-0 mt-0.5"
        style={{ color: 'var(--diff-add-text)' }}
      />
    );
  }
  if (phase === 'search') {
    return (
      <Search
        className="w-3.5 h-3.5 shrink-0 mt-0.5"
        style={{ color: 'var(--accent-ref)' }}
      />
    );
  }
  if (phase === 'thinking') {
    return (
      <Brain
        className="w-3.5 h-3.5 shrink-0 mt-0.5"
        style={{ color: 'var(--accent-ai)' }}
      />
    );
  }
  if (phase === 'context') {
    return (
      <FileSearch
        className="w-3.5 h-3.5 shrink-0 mt-0.5"
        style={{ color: 'var(--accent-junyo)' }}
      />
    );
  }
  return (
    <Sparkles
      className="w-3.5 h-3.5 shrink-0 mt-0.5"
      style={{ color: 'var(--accent-ai)' }}
    />
  );
}

interface ThinkingTraceAccordionProps {
  steps: ThinkingStep[];
  thinkingText?: string | null;
  defaultOpen?: boolean;
}

export function ThinkingTraceAccordion({
  steps,
  thinkingText,
  defaultOpen = false,
}: ThinkingTraceAccordionProps) {
  const [open, setOpen] = useState(defaultOpen);
  const hasSteps = steps.length > 0;
  const hasThinking = Boolean(thinkingText && thinkingText.trim());
  if (!hasSteps && !hasThinking) return null;

  const totalStepMs = steps.reduce((acc, s) => acc + (s.duration_ms || 0), 0);

  return (
    <div
      className="rounded-lg border overflow-hidden"
      style={{
        backgroundColor: 'var(--bg-canvas)',
        borderColor: 'color-mix(in srgb, var(--accent-ai) 32%, var(--border-subtle))',
      }}
      data-testid="thinking-trace-accordion"
    >
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        data-testid="thinking-trace-toggle"
        className="w-full px-2.5 py-1.5 flex items-center justify-between gap-2 text-left text-[11px] font-medium cursor-pointer transition-colors hover:opacity-90"
        style={{
          backgroundColor: 'color-mix(in srgb, var(--accent-ai-bg) 55%, transparent)',
          color: 'var(--accent-ai)',
        }}
      >
        <span className="flex items-center gap-1.5 min-w-0">
          {open ? (
            <ChevronDown className="w-3.5 h-3.5 shrink-0" />
          ) : (
            <ChevronRight className="w-3.5 h-3.5 shrink-0" />
          )}
          <Brain className="w-3.5 h-3.5 shrink-0" />
          <span className="truncate">
            思考プロセス・参照検索ステップを見る
            {hasSteps ? ` (${steps.length}ステップ)` : ''}
          </span>
        </span>
        {totalStepMs > 0 && (
          <span
            className="font-mono-ide text-[10px] shrink-0 opacity-80"
            style={{ color: 'var(--text-muted)' }}
          >
            {totalStepMs}ms
          </span>
        )}
      </button>

      {open && (
        <div
          className="px-3 py-2.5 border-t space-y-2.5 text-[11px]"
          style={{ borderColor: 'var(--border-subtle)' }}
          data-testid="thinking-trace-body"
        >
          {/* Steps Timeline */}
          {hasSteps && (
            <div className="space-y-1.5">
              {steps.map((step, idx) => (
                <div
                  key={`${step.phase}-${idx}`}
                  className="flex items-start justify-between gap-2"
                >
                  <div className="flex items-start gap-2 min-w-0">
                    {renderStepIcon(step.phase, step.status)}
                    <div className="min-w-0">
                      <div
                        className="font-medium leading-snug"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {step.label}
                      </div>
                      {step.detail && (
                        <div
                          className="text-[10.5px] leading-snug mt-0.5 break-words"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {step.detail}
                        </div>
                      )}
                    </div>
                  </div>
                  {step.duration_ms !== null && step.duration_ms !== undefined && (
                    <span
                      className="font-mono-ide text-[10px] shrink-0"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {step.duration_ms}ms
                    </span>
                  )}
                </div>
              ))}
            </div>
          )}

          {/* Model Thinking / Reasoning Trace */}
          {hasThinking && (
            <div
              className="p-2.5 rounded-md border space-y-1"
              style={{
                backgroundColor: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="text-[10px] font-semibold uppercase tracking-wider flex items-center gap-1"
                style={{ color: 'var(--accent-ai)' }}
              >
                <Brain className="w-3 h-3" />
                <span>推論トレース</span>
              </div>
              <div
                className="text-[11px] leading-relaxed whitespace-pre-wrap break-words max-h-60 overflow-y-auto"
                style={{ color: 'var(--text-secondary)' }}
              >
                {thinkingText}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

interface LiveThinkingStreamCardProps {
  steps: ThinkingStep[];
  thinkingText: string;
  answerMarkdown: string;
  thinkingMode: string;
  onStop?: () => void;
}

export function LiveThinkingStreamCard({
  steps,
  thinkingText,
  answerMarkdown,
  thinkingMode,
  onStop,
}: LiveThinkingStreamCardProps) {
  return (
    <div
      className="rounded-xl rounded-tl-sm border p-3 space-y-2.5"
      style={{
        backgroundColor: 'var(--bg-elevated)',
        borderColor: 'var(--accent-ai-border)',
      }}
      data-testid="live-thinking-stream"
    >
      {/* Live Header */}
      <div className="flex items-center justify-between gap-2">
        <div
          className="flex items-center gap-2 text-xs font-semibold"
          style={{ color: 'var(--accent-ai)' }}
        >
          <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
          <span>
            {thinkingMode === 'deep'
              ? 'じっくり思考・深層検索を実行中…'
              : '一次法源を検索・分析中…'}
          </span>
        </div>
        {onStop && (
          <button
            type="button"
            onClick={onStop}
            className="h-6 px-2 rounded border text-[10.5px] flex items-center gap-1 cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-secondary)',
            }}
          >
            <Square className="w-2.5 h-2.5 fill-current" />
            <span>停止</span>
          </button>
        )}
      </div>

      {/* Animated Step Timeline */}
      {steps.length > 0 && (
        <div
          className="p-2.5 rounded-lg border space-y-1.5 text-[11px]"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          {steps.map((step, idx) => (
            <div
              key={`${step.phase}-${idx}`}
              className="flex items-start justify-between gap-2"
            >
              <div className="flex items-start gap-2 min-w-0">
                {renderStepIcon(step.phase, step.status)}
                <div className="min-w-0">
                  <div
                    className="font-medium leading-snug"
                    style={{
                      color:
                        step.status === 'running'
                          ? 'var(--text-primary)'
                          : 'var(--text-secondary)',
                    }}
                  >
                    {step.label}
                  </div>
                  {step.detail && (
                    <div
                      className="text-[10px] leading-snug"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {step.detail}
                    </div>
                  )}
                </div>
              </div>
              {step.duration_ms !== null && step.duration_ms !== undefined && (
                <span
                  className="font-mono-ide text-[10px] shrink-0"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {step.duration_ms}ms
                </span>
              )}
            </div>
          ))}
        </div>
      )}

      {/* Live Streaming Thinking Excerpt */}
      {thinkingText && (
        <div
          className="p-2.5 rounded-lg border space-y-1"
          style={{
            backgroundColor: 'color-mix(in srgb, var(--accent-ai-bg) 35%, var(--bg-canvas))',
            borderColor: 'color-mix(in srgb, var(--accent-ai) 30%, transparent)',
          }}
        >
          <div
            className="text-[10px] font-semibold flex items-center gap-1"
            style={{ color: 'var(--accent-ai)' }}
          >
            <Brain className="w-3 h-3" />
            <span>思考中…</span>
          </div>
          <div
            className="text-[11px] leading-relaxed whitespace-pre-wrap break-words max-h-36 overflow-y-auto"
            style={{ color: 'var(--text-secondary)' }}
          >
            {thinkingText}
          </div>
        </div>
      )}

      {/* Live Streaming Markdown Answer */}
      {answerMarkdown && (
        <div
          className="pt-2 border-t"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <SafeMarkdown markdown={answerMarkdown} />
        </div>
      )}
    </div>
  );
}
