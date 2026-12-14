import React from 'react';

interface SafeMarkdownProps {
  markdown: string;
  className?: string;
}

type Block =
  | { type: 'heading'; level: number; text: string }
  | { type: 'hr' }
  | { type: 'code'; lang: string; content: string }
  | { type: 'blockquote'; lines: string[] }
  | { type: 'ul'; items: string[] }
  | { type: 'ol'; items: string[] }
  | { type: 'table'; headers: string[]; rows: string[][] }
  | { type: 'paragraph'; text: string };

function isTableSeparator(line: string): boolean {
  const trimmed = line.trim();
  if (!trimmed.includes('|') || !trimmed.includes('-')) return false;
  const cells = splitTableRow(trimmed);
  if (cells.length === 0) return false;
  return cells.every((c) => /^:?-{2,}:?$/.test(c.trim()));
}

function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith('|')) trimmed = trimmed.slice(1);
  if (trimmed.endsWith('|')) trimmed = trimmed.slice(0, -1);
  return trimmed.split('|').map((cell) => cell.trim());
}

function parseBlocks(src: string): Block[] {
  const normalized = src.replace(/\r\n/g, '\n');
  const lines = normalized.split('\n');
  const blocks: Block[] = [];
  let i = 0;

  while (i < lines.length) {
    const rawLine = lines[i];
    const trimmed = rawLine.trim();

    if (!trimmed) {
      i += 1;
      continue;
    }

    // Fenced code block
    if (trimmed.startsWith('```')) {
      const lang = trimmed.slice(3).trim();
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !lines[i].trim().startsWith('```')) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) i += 1; // skip closing fence
      blocks.push({ type: 'code', lang, content: codeLines.join('\n') });
      continue;
    }

    // Horizontal rule
    if (/^(?:-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      blocks.push({ type: 'hr' });
      i += 1;
      continue;
    }

    // Heading
    const headingMatch = trimmed.match(/^(#{1,6})\s+(.+)$/);
    if (headingMatch) {
      blocks.push({
        type: 'heading',
        level: headingMatch[1].length,
        text: headingMatch[2].trim(),
      });
      i += 1;
      continue;
    }

    // Pipe Table (header + separator row)
    if (
      trimmed.includes('|') &&
      i + 1 < lines.length &&
      isTableSeparator(lines[i + 1])
    ) {
      const headers = splitTableRow(trimmed);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && lines[i].trim() && lines[i].includes('|')) {
        rows.push(splitTableRow(lines[i]));
        i += 1;
      }
      blocks.push({ type: 'table', headers, rows });
      continue;
    }

    // Blockquote
    if (trimmed.startsWith('>')) {
      const qLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith('>')) {
        qLines.push(lines[i].trim().replace(/^>\s?/, ''));
        i += 1;
      }
      blocks.push({ type: 'blockquote', lines: qLines });
      continue;
    }

    // Unordered list
    if (/^(?:[-*+])\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^(?:[-*+])\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^(?:[-*+])\s+/, ''));
        i += 1;
      }
      blocks.push({ type: 'ul', items });
      continue;
    }

    // Ordered list
    if (/^\d+[.)]\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^\d+[.)]\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^\d+[.)]\s+/, ''));
        i += 1;
      }
      blocks.push({ type: 'ol', items });
      continue;
    }

    // Paragraph (coalesce contiguous plain lines)
    const paraLines: string[] = [];
    while (i < lines.length) {
      const cur = lines[i].trim();
      if (
        !cur ||
        cur.startsWith('```') ||
        /^(?:-{3,}|\*{3,}|_{3,})$/.test(cur) ||
        /^#{1,6}\s+.+/.test(cur) ||
        cur.startsWith('>') ||
        /^(?:[-*+])\s+/.test(cur) ||
        /^\d+[.)]\s+/.test(cur) ||
        (cur.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1]))
      ) {
        break;
      }
      paraLines.push(cur);
      i += 1;
    }
    if (paraLines.length === 0) {
      // Defensive guarantee that parser always strictly advances
      paraLines.push(trimmed);
      i += 1;
    }
    blocks.push({ type: 'paragraph', text: paraLines.join('\n') });
  }

  return blocks;
}

// Link label / URL lengths are bounded so a long run of `[` cannot trigger quadratic scanning.
const INLINE_TOKEN_SOURCE =
  '(`[^`\\n]+`|\\*\\*[^*\\n]+?\\*\\*|\\[[^\\]\\[\\n]{1,300}\\]\\(https?:\\/\\/[^)\\s]{1,2048}\\)|\\*[^*\\n]+?\\*)';

/**
 * Parse a model-supplied link target. Only absolute http(s) URLs are accepted; the hostname is
 * returned so the UI can show where a link really goes regardless of its label.
 */
function parseExternalLink(raw: string): { href: string; host: string } | null {
  try {
    const url = new URL(raw);
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return null;
    return { href: url.href, host: url.hostname };
  } catch {
    return null;
  }
}

function renderInline(text: string, keyPrefix: string, depth = 0): React.ReactNode[] {
  if (!text || depth > 4) return text ? [text] : [];

  const tokenRe = new RegExp(INLINE_TOKEN_SOURCE, 'g');
  const nodes: React.ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let idx = 0;

  while ((match = tokenRe.exec(text)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }

    const token = match[0];
    const key = `${keyPrefix}-${idx++}`;

    if (token.startsWith('`') && token.endsWith('`')) {
      nodes.push(
        <code
          key={key}
          className="font-mono-ide text-[11px] px-1 py-0.5 rounded border"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--accent-ref)',
          }}
        >
          {token.slice(1, -1)}
        </code>
      );
    } else if (token.startsWith('**') && token.endsWith('**')) {
      nodes.push(
        <strong key={key} className="font-semibold" style={{ color: 'var(--text-primary)' }}>
          {renderInline(token.slice(2, -2), `${key}-b`, depth + 1)}
        </strong>
      );
    } else if (token.startsWith('[') && token.includes('](')) {
      const linkMatch = token.match(/^\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)$/);
      const link = linkMatch ? parseExternalLink(linkMatch[2]) : null;
      if (linkMatch && link) {
        // The label comes from the model (and, indirectly, from quoted documents), so always
        // surface the real destination host next to it.
        const labelShowsHost = linkMatch[1].toLowerCase().includes(link.host.toLowerCase());
        nodes.push(
          <a
            key={key}
            href={link.href}
            target="_blank"
            rel="noopener noreferrer"
            title={`外部リンク: ${link.href}`}
            className="underline underline-offset-2 hover:opacity-80"
            style={{ color: 'var(--accent-ref)' }}
          >
            {linkMatch[1]}
            {!labelShowsHost && (
              <span className="ml-1 text-[10px] opacity-70 no-underline">({link.host})</span>
            )}
          </a>
        );
      } else {
        nodes.push(token);
      }
    } else if (token.startsWith('*') && token.endsWith('*')) {
      nodes.push(
        <em key={key} className="italic">
          {renderInline(token.slice(1, -1), `${key}-i`, depth + 1)}
        </em>
      );
    } else {
      nodes.push(token);
    }

    lastIndex = match.index + token.length;
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }

  return nodes;
}

function renderMultilineInline(text: string, keyPrefix: string): React.ReactNode {
  const lines = text.split('\n');
  if (lines.length === 1) return renderInline(text, keyPrefix);
  return lines.map((line, idx) => (
    <React.Fragment key={`${keyPrefix}-l${idx}`}>
      {idx > 0 && <br />}
      {renderInline(line, `${keyPrefix}-l${idx}`)}
    </React.Fragment>
  ));
}

export function SafeMarkdown({ markdown, className = '' }: SafeMarkdownProps) {
  const blocks = React.useMemo(() => parseBlocks(markdown || ''), [markdown]);

  return (
    <div className={`space-y-2 text-[12.5px] leading-relaxed break-words ${className}`}>
      {blocks.map((block, idx) => {
        const key = `b-${idx}`;
        switch (block.type) {
          case 'heading': {
            if (block.level === 1) {
              return (
                <h2
                  key={key}
                  className="text-[13.5px] font-bold pt-1 pb-1 border-b"
                  style={{
                    color: 'var(--text-primary)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  {renderInline(block.text, key)}
                </h2>
              );
            }
            if (block.level === 2) {
              return (
                <h3
                  key={key}
                  className="text-[12.5px] font-bold pt-1.5 flex items-center gap-1.5"
                  style={{ color: 'var(--text-primary)' }}
                >
                  <span
                    className="w-1 h-3.5 rounded-full shrink-0"
                    style={{ backgroundColor: 'var(--accent-ai)' }}
                  />
                  <span>{renderInline(block.text, key)}</span>
                </h3>
              );
            }
            return (
              <h4
                key={key}
                className="text-[12px] font-semibold pt-1"
                style={{ color: 'var(--text-secondary)' }}
              >
                {renderInline(block.text, key)}
              </h4>
            );
          }

          case 'hr':
            return (
              <hr
                key={key}
                className="border-0 border-t my-2"
                style={{ borderColor: 'var(--border-subtle)' }}
              />
            );

          case 'code':
            return (
              <pre
                key={key}
                className="font-mono-ide text-[11px] leading-relaxed p-2.5 rounded-md border overflow-x-auto whitespace-pre"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-default)',
                  color: 'var(--text-primary)',
                }}
              >
                <code>{block.content}</code>
              </pre>
            );

          case 'blockquote':
            return (
              <blockquote
                key={key}
                className="pl-2.5 py-1 pr-2 rounded-r border-l-2 space-y-1 text-[12px]"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--accent-ai-border)',
                  color: 'var(--text-secondary)',
                }}
              >
                {block.lines.map((line, lIdx) => (
                  <p key={`${key}-q${lIdx}`} className="m-0">
                    {renderInline(line, `${key}-q${lIdx}`)}
                  </p>
                ))}
              </blockquote>
            );

          case 'ul':
            return (
              <ul key={key} className="space-y-1 pl-4 list-disc">
                {block.items.map((item, iIdx) => (
                  <li key={`${key}-u${iIdx}`} style={{ color: 'var(--text-primary)' }}>
                    {renderInline(item, `${key}-u${iIdx}`)}
                  </li>
                ))}
              </ul>
            );

          case 'ol':
            return (
              <ol key={key} className="space-y-1 pl-4 list-decimal">
                {block.items.map((item, iIdx) => (
                  <li key={`${key}-o${iIdx}`} style={{ color: 'var(--text-primary)' }}>
                    {renderInline(item, `${key}-o${iIdx}`)}
                  </li>
                ))}
              </ol>
            );

          case 'table':
            return (
              <div
                key={key}
                className="overflow-x-auto rounded-md border"
                style={{ borderColor: 'var(--border-default)' }}
              >
                <table className="w-full text-[11.5px] border-collapse">
                  <thead>
                    <tr
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderBottom: '1px solid var(--border-default)',
                      }}
                    >
                      {block.headers.map((h, hIdx) => (
                        <th
                          key={`${key}-h${hIdx}`}
                          className="text-left px-2 py-1.5 font-semibold whitespace-nowrap"
                          style={{ color: 'var(--text-primary)' }}
                        >
                          {renderInline(h, `${key}-h${hIdx}`)}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {block.rows.map((row, rIdx) => (
                      <tr
                        key={`${key}-r${rIdx}`}
                        className="border-t"
                        style={{ borderColor: 'var(--border-subtle)' }}
                      >
                        {block.headers.map((_, cIdx) => (
                          <td
                            key={`${key}-r${rIdx}-c${cIdx}`}
                            className="px-2 py-1.5 align-top"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            {renderInline(row[cIdx] ?? '', `${key}-r${rIdx}-c${cIdx}`)}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            );

          case 'paragraph':
          default:
            return (
              <p key={key} className="m-0" style={{ color: 'var(--text-primary)' }}>
                {renderMultilineInline(block.text, key)}
              </p>
            );
        }
      })}
    </div>
  );
}
