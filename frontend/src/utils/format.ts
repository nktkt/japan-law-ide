import type { BlameLine } from '../types/api';

/**
 * Return `raw` as a normalized absolute URL only when it is `http:` / `https:`.
 *
 * Link targets that originate from repository data or upstream APIs (`source_url` etc.) must
 * pass through this before being used as an `href` or copied into Markdown, so that
 * `javascript:` / `data:` / other schemes can never become clickable.
 */
export function safeHttpUrl(raw: string | null | undefined): string | null {
  if (!raw) return null;
  try {
    const url = new URL(raw.trim());
    return url.protocol === 'http:' || url.protocol === 'https:' ? url.href : null;
  } catch {
    return null;
  }
}

/**
 * Extract compact year from ISO date string `YYYY-MM-DD`
 */
export function formatYear(dateStr: string | null | undefined): string {
  if (!dateStr) return '—';
  const m = dateStr.match(/^(\d{4})/);
  return m ? m[1] : dateStr.slice(0, 4);
}

/**
 * Format Japanese short amending law label for the compact blame gutter.
 * e.g. "平成三十年法律第七十一号" -> "平30法71"
 *      "令和四年法律第六十八号" -> "令4法68"
 *      "e-Gov 初期データ" -> "初期版"
 */
export function shortenAmendingLaw(line: BlameLine): string {
  if (line.is_initial_egov) {
    return '初期収録';
  }
  const raw = line.amending_laws?.[0] || line.summary || line.author || '';
  if (!raw) return line.commit_sha.slice(0, 7);

  // Try matching era + year + type + number
  const m = raw.match(
    /(令和|平成|昭和|大正|明治)([元一二三四五六七八九十百〇\d]+)年(法律|政令|省令|規則|府令|勅令)第([一二三四五六七八九十百千〇\d]+)号/
  );
  if (m) {
    const eraShort = m[1][0]; // 令, 平, 昭, 大, 明
    const yearNum = m[2] === '元' ? '元' : String(kanjiToInt(m[2]) ?? m[2]);
    const typeShort = m[3] === '法律' ? '法' : m[3][0];
    const lawNo = String(kanjiToInt(m[4]) ?? m[4]);
    return `${eraShort}${yearNum}${typeShort}${lawNo}`;
  }

  // Fallback: truncate cleanly
  const chars = Array.from(raw);
  return chars.length > 10 ? chars.slice(0, 9).join('') + '…' : raw;
}

/**
 * Convert simple Kanji numerals (一..九九九九) to integer for compact display
 */
export function kanjiToInt(s: string): number | null {
  if (/^\d+$/.test(s)) return parseInt(s, 10);
  const digits: Record<string, number> = {
    '〇': 0,
    '零': 0,
    '一': 1,
    '二': 2,
    '三': 3,
    '四': 4,
    '五': 5,
    '六': 6,
    '七': 7,
    '八': 8,
    '九': 9,
  };
  const units: Record<string, number> = {
    '十': 10,
    '百': 100,
    '千': 1000,
  };

  let total = 0;
  let current = 0;
  let valid = false;
  for (const ch of s) {
    if (ch in digits) {
      current = current * 10 + digits[ch];
      valid = true;
    } else if (ch in units) {
      const u = units[ch];
      total += (current === 0 ? 1 : current) * u;
      current = 0;
      valid = true;
    } else {
      return null;
    }
  }
  return valid ? total + current : null;
}

/**
 * Recency heat-bar color for Git Blame gutter based on effective date.
 * Newer amendments get vivid sky/violet/emerald, older base text gets muted slate.
 */
export function getBlameRecencyColor(inForce: string | null | undefined, isInitial: boolean): string {
  if (isInitial || !inForce) return '#3b434d';
  const year = parseInt(inForce.slice(0, 4), 10);
  if (Number.isNaN(year)) return '#3b434d';
  if (year >= 2024) return '#a371f7'; // Vivid purple - very recent
  if (year >= 2022) return '#58a6ff'; // Bright sky blue
  if (year >= 2019) return '#3fb950'; // Emerald (e.g. 働き方改革 / 民法債権改正)
  if (year >= 2015) return '#d29922'; // Warm amber
  if (year >= 2005) return '#8b949e'; // Neutral grey-blue
  return '#484f58'; // Deep muted
}

/**
 * Format article number / filename for compact tab titles
 */
export function formatArticleLabel(articleNum: string | null | undefined, file: string): string {
  if (articleNum && articleNum.trim()) return articleNum.trim();
  const base = file.replace(/\.md$/i, '');
  if (base.startsWith('art-')) {
    const rest = base.slice(4).replace(/^0+/, '') || '0';
    return `第${rest}条`;
  }
  return base;
}

/**
 * Quick parser for Command Palette queries like "民法 709", "労働基準法 39-2",
 * "労働基準法 第三十九条", or "憲法 9" -> { lawQuery, articleNum }
 */
export function parseQuickJumpQuery(raw: string): { lawQuery: string; articleNum: string | null } {
  const trimmed = raw.trim();
  // Match Arabic numerals: "民法 709", "労働基準法 39-2", "民法709条"
  const m = trimmed.match(/^(.+?)[\s　]+第?(\d+(?:[-の]\d+)?)条?$/);
  if (m) {
    return {
      lawQuery: m[1].trim(),
      articleNum: m[2].replace(/の/g, '-'),
    };
  }
  const m2 = trimmed.match(/^([^\d\s]+?)\s*第?(\d+(?:[-の]\d+)?)条?$/);
  if (m2) {
    return {
      lawQuery: m2[1].trim(),
      articleNum: m2[2].replace(/の/g, '-'),
    };
  }
  // Match Kanji numerals: "労働基準法 第三十九条", "民法 第七百九条の二"
  const mKanji = trimmed.match(
    /^(.+?)[\s　]*第([一二三四五六七八九十百千〇零]+)(?:条の([一二三四五六七八九十百千〇零]+)|条)$/
  );
  if (mKanji) {
    const main = kanjiToInt(mKanji[2]);
    const sub = mKanji[3] ? kanjiToInt(mKanji[3]) : null;
    if (main !== null) {
      return {
        lawQuery: mKanji[1].trim(),
        articleNum: sub !== null ? `${main}-${sub}` : String(main),
      };
    }
  }
  return { lawQuery: trimmed, articleNum: null };
}

/**
 * Match a user-entered article number string like "39" or "39-2" against TOC entries
 */
export function matchArticleFile(
  articleNum: string,
  files: Array<{ file: string; article_key: string; article_num: string }>
): { file: string; article_num: string; caption?: string | null } | null {
  const normalized = articleNum.replace(/の/g, '-').replace(/^0+/, '');
  // 1. Exact article_key match
  for (const entry of files) {
    if (entry.article_key === normalized || entry.article_key.replace(/^0+/, '') === normalized) {
      return entry;
    }
  }
  // 2. Match art-039.md or art-039-2.md pattern
  const parts = normalized.split('-');
  const padded = parts[0].padStart(3, '0') + (parts.length > 1 ? '-' + parts.slice(1).join('-') : '');
  const expected = `art-${padded}.md`;
  for (const entry of files) {
    if (entry.file === expected || entry.file.endsWith(`/${expected}`)) {
      return entry;
    }
  }
  return null;
}

export function formatNumber(n: number | null | undefined): string {
  if (n === null || n === undefined) return '0';
  return n.toLocaleString('ja-JP');
}
