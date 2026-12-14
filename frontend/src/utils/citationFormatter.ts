import type {
  ArticleResponse,
  CaseDetailResponse,
  EditorTab,
  EditorViewMode,
} from '../types/api';
import { formatArticleLabel, kanjiToInt, safeHttpUrl } from './format';

/**
 * Convert ISO YYYY-MM-DD date string to Japanese Imperial Era string (和暦).
 * Examples:
 * - "2026-06-22" -> "令和8年6月22日"
 * - "2019-05-01" -> "令和元年5月1日"
 * - "2019-04-30" -> "平成31年4月30日"
 * - "1989-01-08" -> "平成元年1月8日"
 * - "1989-01-07" -> "昭和64年1月7日"
 * - "1926-12-25" -> "昭和元年12月25日"
 */
export function toJapaneseEraDate(isoDate: string | null | undefined): string {
  if (!isoDate) return '';
  const m = isoDate.trim().match(/^(\d{4})-(\d{1,2})-(\d{1,2})/);
  if (!m) return isoDate;

  const year = parseInt(m[1], 10);
  const month = parseInt(m[2], 10);
  const day = parseInt(m[3], 10);
  if (Number.isNaN(year) || Number.isNaN(month) || Number.isNaN(day)) return isoDate;

  const ymd = year * 10000 + month * 100 + day;

  const formatEra = (name: string, startYear: number) => {
    const eraYear = year - startYear + 1;
    const yearStr = eraYear === 1 ? '元' : String(eraYear);
    return `${name}${yearStr}年${month}月${day}日`;
  };

  if (ymd >= 20190501) return formatEra('令和', 2019);
  if (ymd >= 19890108) return formatEra('平成', 1989);
  if (ymd >= 19261225) return formatEra('昭和', 1926);
  if (ymd >= 19120730) return formatEra('大正', 1912);
  if (ymd >= 18680125) return formatEra('明治', 1868);

  return `${year}年${month}月${day}日`;
}

/**
 * Abbreviate Japanese court + decision type for standard legal citation.
 * Examples:
 * - ("最高裁判所大法廷", "判決") -> "最大判"
 * - ("最高裁判所第一小法廷", "判決") -> "最一小判"
 * - ("最高裁判所第三小法廷", "決定") -> "最三小決"
 * - ("知的財産高等裁判所", "判決") -> "知財高判"
 * - ("東京高等裁判所", "判決") -> "東京高判"
 */
export function abbreviateCourtForCitation(
  court: string | null | undefined,
  decisionType?: string | null,
  caseNo?: string | null
): string {
  const raw = (court || '').trim();
  let courtAbbr = raw;

  if (!raw) {
    courtAbbr = '裁判所';
  } else if (raw.includes('最高裁判所大法廷') || raw.includes('最高裁大法廷')) {
    courtAbbr = '最大';
  } else if (raw.includes('最高裁判所第一小法廷') || raw.includes('最高裁一小')) {
    courtAbbr = '最一小';
  } else if (raw.includes('最高裁判所第二小法廷') || raw.includes('最高裁二小')) {
    courtAbbr = '最二小';
  } else if (raw.includes('最高裁判所第三小法廷') || raw.includes('最高裁三小')) {
    courtAbbr = '最三小';
  } else if (raw.includes('最高裁判所') || raw === '最高裁') {
    courtAbbr = '最';
  } else if (raw.includes('知的財産高等裁判所') || raw === '知財高裁') {
    courtAbbr = '知財高';
  } else if (raw.endsWith('高等裁判所')) {
    courtAbbr = raw.replace(/高等裁判所$/, '高');
  } else if (raw.endsWith('高裁')) {
    courtAbbr = raw.replace(/高裁$/, '高');
  } else if (raw.endsWith('地方裁判所')) {
    courtAbbr = raw.replace(/地方裁判所$/, '地');
  } else if (raw.endsWith('地裁')) {
    courtAbbr = raw.replace(/地裁$/, '地');
  } else if (raw.endsWith('家庭裁判所')) {
    courtAbbr = raw.replace(/家庭裁判所$/, '家');
  } else if (raw.endsWith('家裁')) {
    courtAbbr = raw.replace(/家裁$/, '家');
  } else if (raw.endsWith('簡易裁判所')) {
    courtAbbr = raw.replace(/簡易裁判所$/, '簡');
  } else if (raw.endsWith('簡裁')) {
    courtAbbr = raw.replace(/簡裁$/, '簡');
  }

  // Handle branch courts like "東京地方裁判所立川支部" -> "東京地立川支"
  if (courtAbbr.includes('地方裁判所') && courtAbbr.endsWith('支部')) {
    courtAbbr = courtAbbr.replace('地方裁判所', '地').replace(/支部$/, '支');
  } else if (courtAbbr.includes('高等裁判所') && courtAbbr.endsWith('支部')) {
    courtAbbr = courtAbbr.replace('高等裁判所', '高').replace(/支部$/, '支');
  }

  const dt = (decisionType || '').trim();
  let typeAbbr = '';
  if (dt.includes('決定')) typeAbbr = '決';
  else if (dt.includes('命令')) typeAbbr = '命';
  else if (dt.includes('判決')) typeAbbr = '判';
  else if (caseNo && /[（(](?:ク|許|抗|ス|ラ|テ|ソ|モ)[)）]/.test(caseNo)) {
    typeAbbr = '決';
  } else if (raw) {
    typeAbbr = '判';
  }

  return `${courtAbbr}${typeAbbr}`;
}

/**
 * Convert Kanji article label (e.g. "第三十九条の二") to clean Arabic shorthand ("第39条の2")
 */
export function toArabicArticleNum(
  articleNum: string | null | undefined,
  file?: string
): string {
  const base = formatArticleLabel(articleNum, file || '');
  const m = base.match(
    /^第([一二三四五六七八九十百千〇零\d]+)条(?:の([一二三四五六七八九十百千〇零\d]+)(?:の([一二三四五六七八九十百千〇零\d]+))?)?$/
  );
  if (!m) return base;

  const main = kanjiToInt(m[1]);
  if (main === null) return base;
  let out = `第${main}条`;
  if (m[2]) {
    const b1 = kanjiToInt(m[2]);
    if (b1 !== null) out += `の${b1}`;
  }
  if (m[3]) {
    const b2 = kanjiToInt(m[3]);
    if (b2 !== null) out += `の${b2}`;
  }
  return out;
}

/**
 * Encode a query value while keeping `/` readable in law paths (`act/1947/049`).
 */
export function encodeReadableParam(value: string): string {
  return encodeURIComponent(value).replace(/%2F/g, '/');
}

/**
 * Build a clean permalink URL for a statute article.
 */
export function buildArticlePermalink(params: {
  lawPath: string;
  file: string;
  mode?: EditorViewMode;
  asOfDate?: string | null;
}): string {
  const parts: string[] = [
    `law=${encodeReadableParam(params.lawPath)}`,
    `file=${encodeReadableParam(params.file)}`,
  ];
  if (params.mode && params.mode !== 'code') {
    parts.push(`mode=${encodeURIComponent(params.mode)}`);
  }
  if (params.asOfDate) {
    parts.push(`date=${encodeURIComponent(params.asOfDate)}`);
  }
  const base =
    typeof window !== 'undefined'
      ? `${window.location.origin}${window.location.pathname}`
      : '/';
  return `${base}?${parts.join('&')}`;
}

/**
 * Build a clean permalink URL for a judgment.
 */
export function buildCasePermalink(caseId: string): string {
  const base =
    typeof window !== 'undefined'
      ? `${window.location.origin}${window.location.pathname}`
      : '/';
  return `${base}?case=${encodeURIComponent(caseId)}`;
}

/**
 * Build a workspace query string representing active left (+ optional split right) tabs.
 */
export function buildWorkspaceQueryString(
  primaryTab: EditorTab | null,
  splitTab: EditorTab | null,
  splitMode: boolean
): string {
  const parts: string[] = [];

  if (primaryTab) {
    if (primaryTab.kind === 'case' && primaryTab.caseId) {
      parts.push(`case=${encodeURIComponent(primaryTab.caseId)}`);
    } else if (primaryTab.lawPath && primaryTab.file) {
      parts.push(`law=${encodeReadableParam(primaryTab.lawPath)}`);
      parts.push(`file=${encodeReadableParam(primaryTab.file)}`);
      if (primaryTab.mode && primaryTab.mode !== 'code') {
        parts.push(`mode=${encodeURIComponent(primaryTab.mode)}`);
      }
      if (primaryTab.asOfDate) {
        parts.push(`date=${encodeURIComponent(primaryTab.asOfDate)}`);
      }
    }
  }

  if (splitMode && splitTab) {
    if (splitTab.kind === 'case' && splitTab.caseId) {
      parts.push(`split_case=${encodeURIComponent(splitTab.caseId)}`);
    } else if (splitTab.lawPath && splitTab.file) {
      parts.push(`split_law=${encodeReadableParam(splitTab.lawPath)}`);
      parts.push(`split_file=${encodeReadableParam(splitTab.file)}`);
      if (splitTab.mode && splitTab.mode !== 'code') {
        parts.push(`split_mode=${encodeURIComponent(splitTab.mode)}`);
      }
      if (splitTab.asOfDate) {
        parts.push(`split_date=${encodeURIComponent(splitTab.asOfDate)}`);
      }
    }
  }

  return parts.length > 0 ? `?${parts.join('&')}` : '';
}

function getArticlePlainBody(article: ArticleResponse): string {
  const bodyLines = article.paragraphs
    .filter((p) => p.kind !== 'blank')
    .map((p) => p.text.replace(/^#{1,6}\s+/, ''))
    .filter(Boolean);
  return bodyLines.length > 0 ? bodyLines.join('\n') : article.raw_markdown.trim();
}

function formatCaptionSuffix(caption: string | null | undefined): string {
  if (!caption || !caption.trim()) return '';
  const trimmed = caption.trim();
  if (trimmed.startsWith('（') && trimmed.endsWith('）')) return trimmed;
  return `（${trimmed}）`;
}

/**
 * Statute Format 1: 標準引用（法令名・法令番号＋本文）
 */
export function formatStatuteStandard(article: ArticleResponse): string {
  const lawNum = article.law.law_num ? `（${article.law.law_num}）` : '';
  const artLabel = formatArticleLabel(article.article_num, article.file);
  const caption = formatCaptionSuffix(article.caption);
  const dateSuffix = article.as_of_date ? `（${article.as_of_date}時点）` : '';
  const header = `${article.law.title}${lawNum} ${artLabel}${caption}${dateSuffix}`;
  return `${header}\n${getArticlePlainBody(article)}`;
}

/**
 * Statute Format 2: 略記引用（書面・メモ用）
 * e.g. 労働基準法第39条（年次有給休暇） or 労働基準法第39条（年次有給休暇）（2018-01-01時点）
 */
export function formatStatuteShort(article: ArticleResponse): string {
  const arabicArt = toArabicArticleNum(article.article_num, article.file);
  const caption = formatCaptionSuffix(article.caption);
  const dateSuffix = article.as_of_date ? `（${article.as_of_date}時点）` : '';
  return `${article.law.title}${arabicArt}${caption}${dateSuffix}`;
}

/**
 * Statute Format 3: Markdown 引用（パーマリンク付き）
 */
export function formatStatuteMarkdown(article: ArticleResponse, permalink?: string): string {
  const url =
    permalink ||
    buildArticlePermalink({
      lawPath: article.law.law_path,
      file: article.file,
      asOfDate: article.as_of_date,
    });
  const shortTitle = formatStatuteShort(article);
  const quotedBody = getArticlePlainBody(article)
    .split('\n')
    .map((line) => `> ${line}`)
    .join('\n');
  return `> **[${shortTitle}](${url})**\n>\n${quotedBody}`;
}

/**
 * Statute Format 4: 本文テキストのみ
 */
export function formatStatutePlainText(article: ArticleResponse): string {
  return article.raw_markdown;
}

/**
 * Single Paragraph Quick Citation (for hover-revealed 項引用コピー in ArticleCodeView)
 * e.g. "労働基準法第39条第2項\n<本文>"
 */
export function formatStatuteParagraphCitation(
  article: ArticleResponse,
  paraNum: number | null,
  text: string
): string {
  const arabicArt = toArabicArticleNum(article.article_num, article.file);
  const paraSuffix = paraNum !== null && paraNum >= 1 ? `第${paraNum}項` : '';
  const dateSuffix = article.as_of_date ? `（${article.as_of_date}時点）` : '';
  const cleanText = text.replace(/^#{1,6}\s+/, '').trim();
  return `${article.law.title}${arabicArt}${paraSuffix}${dateSuffix}\n${cleanText}`;
}

/**
 * Case Format 1: 判例標準引用
 * e.g. "最三小決令和8年6月22日 令和8(ク)407・宗教法人解散命令申立事件"
 */
export function formatCaseStandard(detail: CaseDetailResponse): string {
  const c = detail.case;
  const courtPrefix = abbreviateCourtForCitation(c.court, c.decision_type, c.case_no);
  const eraDate = c.decision_date ? toJapaneseEraDate(c.decision_date) : '';
  const head = `${courtPrefix}${eraDate}`.trim();

  const tailParts: string[] = [];
  if (c.case_no && c.case_no.trim()) tailParts.push(c.case_no.trim());
  if (c.case_name && c.case_name.trim() && c.case_name.trim() !== c.case_no?.trim()) {
    tailParts.push(c.case_name.trim());
  }

  return tailParts.length > 0 ? `${head} ${tailParts.join('・')}` : head;
}

/**
 * Case Format 2: Markdown 引用（要旨・公式PDF・パーマリンク付き）
 */
export function formatCaseMarkdown(detail: CaseDetailResponse, permalink?: string): string {
  const c = detail.case;
  const url = permalink || buildCasePermalink(c.case_id);
  const citation = formatCaseStandard(detail);
  const lines: string[] = [`- **[${citation}](${url})**`];
  if (c.summary && c.summary.trim()) {
    lines.push(`  - 要旨: ${c.summary.trim().replace(/\s+/g, ' ')}`);
  }
  const sourceUrl = safeHttpUrl(detail.source_url);
  if (sourceUrl) {
    lines.push(`  - 公式PDF: [裁判所公式ページ](${sourceUrl})`);
  }
  return lines.join('\n');
}
