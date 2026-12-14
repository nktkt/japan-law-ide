import type {
  CaseNavLocation,
  CaseSearchHit,
  CaseSummary,
  EditorTab,
} from '../types/api';

export interface CourtBadgeStyle {
  bg: string;
  border: string;
  color: string;
  label: string;
}

/**
 * Resolve concise Japanese short court label for cards, tabs, and badges.
 */
export function formatCourtShort(court?: string | null, courtGroupLabel?: string | null): string {
  const c = (court || '').trim();
  if (!c) return courtGroupLabel || '裁判所';
  if (c.includes('最高裁判所大法廷')) return '最高裁大法廷';
  if (c.includes('最高裁判所第一小法廷')) return '最高裁一小';
  if (c.includes('最高裁判所第二小法廷')) return '最高裁二小';
  if (c.includes('最高裁判所第三小法廷')) return '最高裁三小';
  if (c.includes('最高裁判所') || c === '最高裁') return '最高裁';
  if (c.includes('知的財産高等裁判所') || c === '知財高裁') return '知財高裁';
  if (c.endsWith('高等裁判所')) return c.replace(/高等裁判所$/, '高裁');
  if (c.endsWith('地方裁判所')) return c.replace(/地方裁判所$/, '地裁');
  if (c.endsWith('家庭裁判所')) return c.replace(/家庭裁判所$/, '家裁');
  if (c.endsWith('簡易裁判所')) return c.replace(/簡易裁判所$/, '簡裁');
  return c;
}

/**
 * Visual styling for court badges:
 * - 最高裁: warm gold/amber highlight (--accent-case)
 * - 高裁 / 知財高裁: sky highlight (--accent-highcourt)
 * - 地裁 / 家裁 / 簡裁 / others: subtle neutral
 */
export function getCourtBadgeStyle(
  courtGroup?: string | null,
  court?: string | null,
  courtGroupLabel?: string | null
): CourtBadgeStyle {
  const group = (courtGroup || '').toLowerCase();
  const c = (court || '').trim();
  const label = formatCourtShort(c, courtGroupLabel);

  if (group === 'supreme' || c.includes('最高裁')) {
    return {
      bg: 'var(--accent-case-bg)',
      border: 'var(--accent-case-border)',
      color: 'var(--accent-case)',
      label,
    };
  }

  if (
    group === 'high' ||
    group === 'ip_high' ||
    group === 'ip' ||
    c.includes('高等裁判所') ||
    c.includes('高裁')
  ) {
    return {
      bg: 'var(--accent-highcourt-bg)',
      border: 'var(--accent-highcourt-border)',
      color: 'var(--accent-highcourt)',
      label,
    };
  }

  return {
    bg: 'var(--bg-hover)',
    border: 'var(--border-default)',
    color: 'var(--text-secondary)',
    label,
  };
}

/**
 * Primary display title for a judgment card.
 */
export function getCaseDisplayTitle(c: {
  case_name?: string | null;
  summary?: string | null;
  case_no?: string | null;
  case_id?: string | null;
}): string {
  const name = (c.case_name || '').trim();
  if (name) return name;
  const summary = (c.summary || '').trim();
  if (summary) return summary;
  return (c.case_no || c.case_id || '裁判例').trim();
}

/**
 * Compact tab label for a judgment EditorTab.
 */
export function formatCaseTabLabel(tab: EditorTab): string {
  const shortCourt = formatCourtShort(tab.court, tab.courtGroupLabel);
  if (tab.caseNo && tab.caseNo.trim()) {
    return `${shortCourt} ${tab.caseNo.trim()}`;
  }
  if (tab.caseTitle && tab.caseTitle.trim()) {
    return `${shortCourt} ${tab.caseTitle.trim()}`;
  }
  if (tab.decisionDate) {
    return `${shortCourt} ${tab.decisionDate}`;
  }
  return tab.caseId || '判例';
}

/**
 * Convert a CaseSummary or CaseSearchHit to a CaseNavLocation.
 */
export function caseToNavLocation(
  c: Pick<
    CaseSummary | CaseSearchHit,
    | 'case_id'
    | 'path'
    | 'court'
    | 'court_group'
    | 'court_group_label'
    | 'decision_date'
    | 'case_no'
    | 'case_name'
    | 'case_type'
  >,
  highlightLine?: number | null
): CaseNavLocation {
  return {
    kind: 'case',
    caseId: c.case_id,
    casePath: c.path,
    court: c.court,
    courtGroup: c.court_group,
    courtGroupLabel: c.court_group_label,
    caseNo: c.case_no,
    caseTitle: c.case_name || c.case_no || c.case_id,
    decisionDate: c.decision_date,
    caseType: c.case_type,
    highlightLine: highlightLine ?? null,
  };
}

/**
 * Compact numeric badge for ActivityBar (e.g., 27400 -> "27k", 850 -> "850")
 */
export function formatCompactCount(n: number): string {
  if (n >= 10000) return `${Math.floor(n / 1000)}k`;
  if (n >= 1000) return `${(n / 1000).toFixed(1).replace(/\.0$/, '')}k`;
  return String(n);
}
