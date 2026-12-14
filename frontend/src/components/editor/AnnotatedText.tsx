import { useMemo, useState } from 'react';
import {
  splitLegalTermSegments,
  tokenizeDisplayEnhancements,
  type LegalTermEntry,
} from '../../data/legalTermsUx';
import type {
  DefSpan,
  OkuriganaMode,
  ParenDisplayMode,
  ParenRange,
  RefSpan,
  TextSpan,
} from '../../types/api';
import { buildAnnotatedTree, type AnnotatedNode } from '../../utils/text';

interface AnnotatedTextProps {
  text: string;
  spans: TextSpan[];
  parens: ParenRange[];
  parenMode: ParenDisplayMode;
  okuriganaMode?: OkuriganaMode | string;
  legalTermsGuide?: boolean;
  onHoverSpan: (span: TextSpan, rect: DOMRect) => void;
  onLeaveSpan: () => void;
  onHoverLegalTerm?: (entry: LegalTermEntry, rect: DOMRect) => void;
  onLeaveLegalTerm?: () => void;
  onClickRef: (span: RefSpan, openToSide: boolean) => void;
  onClickDef: (span: DefSpan, openToSide: boolean) => void;
}

function renderEnhancedText(
  text: string,
  keyPrefix: string,
  enableOkurigana: boolean,
  enableRuby: boolean
): React.ReactNode {
  if (!enableOkurigana && !enableRuby) return text;
  const tokens = tokenizeDisplayEnhancements(text, enableOkurigana, enableRuby);
  if (tokens.length === 1 && tokens[0].kind === 'plain') {
    return text;
  }
  return tokens.map((tok, i) => {
    const k = `${keyPrefix}-e-${i}`;
    if (tok.kind === 'plain') {
      return <span key={k}>{tok.text}</span>;
    }
    if (tok.kind === 'okurigana') {
      return (
        <span key={k} title={`原文表記: ${tok.raw}`}>
          {tok.segments.map((seg, j) =>
            seg.hint ? (
              <span key={`${k}-h-${j}`} className="okurigana-hint" aria-hidden="true">
                [{seg.text}]
              </span>
            ) : (
              <span key={`${k}-t-${j}`}>{seg.text}</span>
            )
          )}
        </span>
      );
    }
    return (
      <ruby key={k} className="legal-ruby">
        {tok.text}
        <rt>{tok.reading}</rt>
      </ruby>
    );
  });
}

export function AnnotatedText({
  text,
  spans,
  parens,
  parenMode,
  okuriganaMode = 'original',
  legalTermsGuide = false,
  onHoverSpan,
  onLeaveSpan,
  onHoverLegalTerm,
  onLeaveLegalTerm,
  onClickRef,
  onClickDef,
}: AnnotatedTextProps) {
  const [expandedParens, setExpandedParens] = useState<Record<string, boolean>>({});

  const tree = useMemo(
    () => buildAnnotatedTree(text, spans, parens),
    [text, spans, parens]
  );

  const enableOkurigana = okuriganaMode === 'modern' || okuriganaMode === 'both';
  const enableRuby = okuriganaMode === 'ruby' || okuriganaMode === 'both';

  const toggleParen = (key: string) => {
    setExpandedParens((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const renderNodes = (nodes: AnnotatedNode[]): React.ReactNode => {
    return nodes.map((node, idx) => {
      const key = `${node.kind}-${node.start}-${node.end}-${idx}`;

      if (node.kind === 'text') {
        const useGuide = Boolean(legalTermsGuide && onHoverLegalTerm);
        if (!useGuide && !enableOkurigana && !enableRuby) {
          return <span key={key}>{node.text}</span>;
        }
        const segments = splitLegalTermSegments(node.text, useGuide);
        return (
          <span key={key}>
            {segments.map((seg, sIdx) => {
              const sk = `${key}-s-${sIdx}`;
              if (seg.kind === 'plain') {
                return (
                  <span key={sk}>
                    {renderEnhancedText(seg.text, sk, enableOkurigana, enableRuby)}
                  </span>
                );
              }
              return (
                <span
                  key={sk}
                  className="span-legal-term"
                  data-legal-term={seg.entry.term}
                  onMouseEnter={(e) =>
                    onHoverLegalTerm?.(seg.entry, e.currentTarget.getBoundingClientRect())
                  }
                  onMouseLeave={() => onLeaveLegalTerm?.()}
                >
                  {renderEnhancedText(seg.text, sk, enableOkurigana, enableRuby)}
                </span>
              );
            })}
          </span>
        );
      }

      if (node.kind === 'span') {
        const span = node.span;
        if (span.type === 'reference') {
          return (
            <span
              key={key}
              role="button"
              tabIndex={0}
              className={span.resolved ? 'span-ref' : 'span-ref-unresolved'}
              onMouseEnter={(e) => onHoverSpan(span, e.currentTarget.getBoundingClientRect())}
              onMouseLeave={onLeaveSpan}
              onClick={(e) => {
                e.stopPropagation();
                if (span.resolved) {
                  onClickRef(span, e.metaKey || e.ctrlKey);
                } else {
                  onHoverSpan(span, e.currentTarget.getBoundingClientRect());
                }
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && span.resolved) {
                  onClickRef(span, e.metaKey || e.ctrlKey);
                }
              }}
            >
              {node.text}
            </span>
          );
        }

        // Definition span
        return (
          <span
            key={key}
            role="button"
            tabIndex={0}
            className="span-def"
            onMouseEnter={(e) => onHoverSpan(span, e.currentTarget.getBoundingClientRect())}
            onMouseLeave={onLeaveSpan}
            onClick={(e) => {
              e.stopPropagation();
              onClickDef(span, e.metaKey || e.ctrlKey);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                onClickDef(span, e.metaKey || e.ctrlKey);
              }
            }}
          >
            {node.text}
          </span>
        );
      }

      // Paren node
      const parenKey = `${node.start}-${node.end}`;
      const isCollapsible = parenMode === 'collapse' && node.depth === 1 && node.charLength >= 10;
      const isExpanded = Boolean(expandedParens[parenKey]);

      if (isCollapsible && !isExpanded) {
        return (
          <button
            key={key}
            type="button"
            className="paren-chip font-mono-ide"
            title={node.previewText}
            onClick={(e) => {
              e.stopPropagation();
              toggleParen(parenKey);
            }}
          >
            <span>（…</span>
            <span className="opacity-70">{node.charLength}字）</span>
          </button>
        );
      }

      let className = '';
      if (parenMode === 'dim' && node.depth === 1) {
        className = 'paren-dim';
      } else if (parenMode === 'rainbow') {
        const depthIdx = ((node.depth - 1) % 4) + 1;
        className = `paren-rainbow-${depthIdx}`;
      }

      return (
        <span key={key} className={className}>
          {renderNodes(node.children)}
          {isCollapsible && isExpanded && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                toggleParen(parenKey);
              }}
              title="括弧を折りたたむ"
              className="ml-0.5 px-1 rounded text-[10px] font-mono-ide opacity-60 hover:opacity-100 cursor-pointer"
              style={{
                backgroundColor: 'var(--bg-hover)',
                color: 'var(--text-secondary)',
              }}
            >
              ×
            </button>
          )}
        </span>
      );
    });
  };

  return <>{renderNodes(tree)}</>;
}
