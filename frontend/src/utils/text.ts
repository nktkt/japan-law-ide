import type { ParenRange, TextSpan } from '../types/api';

/**
 * Slice a string by Python Unicode code point offsets safely.
 */
export function sliceCodePoints(chars: string[], start: number, end: number): string {
  const s = Math.max(0, Math.min(start, chars.length));
  const e = Math.max(s, Math.min(end, chars.length));
  return chars.slice(s, e).join('');
}

export type AnnotatedNode =
  | { kind: 'text'; start: number; end: number; text: string }
  | { kind: 'span'; start: number; end: number; span: TextSpan; text: string }
  | {
      kind: 'paren';
      start: number;
      end: number;
      depth: number;
      charLength: number;
      previewText: string;
      children: AnnotatedNode[];
    };

/**
 * Builds a properly nested (laminar) tree combining non-overlapping TextSpans
 * and balanced ParenRanges using Unicode code-point indices.
 *
 * Rules:
 * - TextSpans (references & definitions) are atomic leaves and NEVER get split by parens.
 *   (e.g. `労働基準法（昭和二十二年法律第四十九号）第三十九条` remains one unified RefSpan!)
 * - Any ParenRange that contains a TextSpan (e.g. `（前項の規定により...）`) wraps that
 *   TextSpan cleanly so dimming or collapsing applies to the entire parenthetical clause!
 */
export function buildAnnotatedTree(
  rawText: string,
  spans: TextSpan[] | undefined,
  parens: ParenRange[] | undefined
): AnnotatedNode[] {
  const chars = Array.from(rawText);
  const len = chars.length;
  if (len === 0) return [];

  // Normalize and ensure spans are valid and non-overlapping
  const safeSpans: TextSpan[] = [];
  const sortedSpans = [...(spans || [])]
    .filter((s) => s.start >= 0 && s.end > s.start && s.end <= len)
    .sort((a, b) => a.start - b.start || b.end - a.end);

  let lastSpanEnd = 0;
  for (const s of sortedSpans) {
    if (s.start >= lastSpanEnd) {
      safeSpans.push(s);
      lastSpanEnd = s.end;
    }
  }

  // Filter parens: discard any paren strictly inside a span OR straddling a span boundary
  const safeParens = [...(parens || [])]
    .filter((p) => {
      if (p.start < 0 || p.end <= p.start || p.end > len) return false;
      for (const s of safeSpans) {
        // Strictly inside or equal to a span
        if (s.start <= p.start && p.end <= s.end) return false;
        // Partially overlapping a span boundary
        if (
          (p.start < s.start && p.end > s.start && p.end < s.end) ||
          (p.start > s.start && p.start < s.end && p.end > s.end)
        ) {
          return false;
        }
      }
      return true;
    })
    .sort((a, b) => a.start - b.start || b.end - a.end);

  // Also ensure parens themselves don't partially overlap each other (defensive)
  type IntervalItem =
    | { kind: 'paren'; start: number; end: number; depth: number }
    | { kind: 'span'; start: number; end: number; span: TextSpan };

  const items: IntervalItem[] = [];
  for (const p of safeParens) {
    items.push({ kind: 'paren', start: p.start, end: p.end, depth: p.depth });
  }
  for (const s of safeSpans) {
    items.push({ kind: 'span', start: s.start, end: s.end, span: s });
  }

  // Sort: earlier start first; wider interval first so containers precede their children
  items.sort((a, b) => {
    if (a.start !== b.start) return a.start - b.start;
    if (b.end !== a.end) return b.end - a.end;
    // parens before spans if identical range
    return a.kind === 'paren' ? -1 : 1;
  });

  function buildRange(rangeStart: number, rangeEnd: number, idxRef: { i: number }): AnnotatedNode[] {
    const out: AnnotatedNode[] = [];
    let cursor = rangeStart;

    while (idxRef.i < items.length) {
      const item = items[idxRef.i];
      if (item.start >= rangeEnd) break;

      // Skip invalid overlapping item that starts before cursor or ends after rangeEnd
      if (item.start < cursor || item.end > rangeEnd) {
        idxRef.i++;
        continue;
      }

      if (item.start > cursor) {
        out.push({
          kind: 'text',
          start: cursor,
          end: item.start,
          text: sliceCodePoints(chars, cursor, item.start),
        });
      }

      idxRef.i++;

      if (item.kind === 'span') {
        out.push({
          kind: 'span',
          start: item.start,
          end: item.end,
          span: item.span,
          text: sliceCodePoints(chars, item.start, item.end),
        });
        cursor = item.end;
      } else {
        const children = buildRange(item.start, item.end, idxRef);
        const fullParenText = sliceCodePoints(chars, item.start, item.end);
        out.push({
          kind: 'paren',
          start: item.start,
          end: item.end,
          depth: item.depth,
          charLength: item.end - item.start,
          previewText: fullParenText,
          children,
        });
        cursor = item.end;
      }
    }

    if (cursor < rangeEnd) {
      out.push({
        kind: 'text',
        start: cursor,
        end: rangeEnd,
        text: sliceCodePoints(chars, cursor, rangeEnd),
      });
    }

    return out;
  }

  return buildRange(0, len, { i: 0 });
}

export interface SnippetPart {
  text: string;
  highlighted: boolean;
}

/**
 * Safely parses FTS5 `<mark>...</mark>` snippet strings without dangerouslySetInnerHTML.
 */
export function parseMarkSnippet(snippet: string): SnippetPart[] {
  const parts: SnippetPart[] = [];
  const regex = /<mark>(.*?)<\/mark>/gi;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(snippet)) !== null) {
    if (match.index > lastIndex) {
      parts.push({ text: snippet.slice(lastIndex, match.index), highlighted: false });
    }
    parts.push({ text: match[1], highlighted: true });
    lastIndex = regex.lastIndex;
  }
  if (lastIndex < snippet.length) {
    parts.push({ text: snippet.slice(lastIndex), highlighted: false });
  }
  return parts;
}
