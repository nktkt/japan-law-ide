import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  AlertTriangle,
  ArrowLeft,
  Calendar,
  CheckCircle2,
  Columns2,
  FileCode2,
  FileText,
  Info,
  Loader2,
  Search,
  ShieldAlert,
  Sparkles,
  Trash2,
  Upload,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  ComplianceCheckResponse,
  ComplianceFinding,
  CompliancePreset,
  ComplianceSeverity,
  NavLocation,
} from '../../types/api';
import { formatArticleLabel, formatNumber } from '../../utils/format';

interface ComplianceViewProps {
  onOpenArticle: (loc: NavLocation, openToSide?: boolean) => void;
  onOpenLawByPath: (lawPath: string, lawTitle: string) => void;
  onReturnToEditor: () => void;
}

const SEVERITY_META: Record<
  ComplianceSeverity,
  {
    label: string;
    color: string;
    bg: string;
    border: string;
    icon: React.ComponentType<{ className?: string; style?: React.CSSProperties }>;
  }
> = {
  high: {
    label: '要改定確認',
    color: 'var(--note-rose)',
    bg: 'var(--note-rose-bg)',
    border: 'var(--note-rose-border)',
    icon: AlertCircle,
  },
  medium: {
    label: '施行予定あり',
    color: 'var(--note-amber)',
    bg: 'var(--note-amber-bg)',
    border: 'var(--note-amber-border)',
    icon: AlertTriangle,
  },
  info: {
    label: '直近改正あり',
    color: 'var(--note-sky)',
    bg: 'var(--note-sky-bg)',
    border: 'var(--note-sky-border)',
    icon: Info,
  },
  ok: {
    label: '現行確認済',
    color: 'var(--note-emerald)',
    bg: 'var(--note-emerald-bg)',
    border: 'var(--note-emerald-border)',
    icon: CheckCircle2,
  },
};

function highlightMatchSnippet(snippet: string, matchedText: string): React.ReactNode {
  if (!matchedText) return snippet;
  const idx = snippet.indexOf(matchedText);
  if (idx === -1) return snippet;
  return (
    <>
      {snippet.slice(0, idx)}
      <mark className="search-mark">{matchedText}</mark>
      {snippet.slice(idx + matchedText.length)}
    </>
  );
}

export function ComplianceView({
  onOpenArticle,
  onOpenLawByPath,
  onReturnToEditor,
}: ComplianceViewProps) {
  const [presets, setPresets] = useState<CompliancePreset[]>([]);
  const [presetsLoading, setPresetsLoading] = useState(true);
  const [activePresetId, setActivePresetId] = useState<string | null>(null);

  const [docTitle, setDocTitle] = useState('社内規程・契約書ドラフト');
  const [docText, setDocText] = useState('');
  const [checking, setChecking] = useState(false);
  const [checkError, setCheckError] = useState<string | null>(null);
  const [result, setResult] = useState<ComplianceCheckResponse | null>(null);
  const [severityFilter, setSeverityFilter] = useState<ComplianceSeverity | 'all'>('all');

  const fileInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    setPresetsLoading(true);
    api
      .getCompliancePresets(controller.signal)
      .then((res) => setPresets(res.presets))
      .catch(() => {})
      .finally(() => setPresetsLoading(false));
    return () => controller.abort();
  }, []);

  const lineCount = useMemo(() => (docText ? docText.split(/\r?\n/).length : 0), [docText]);

  const filteredFindings = useMemo(() => {
    if (!result) return [];
    if (severityFilter === 'all') return result.findings;
    return result.findings.filter((f) => f.severity === severityFilter);
  }, [result, severityFilter]);

  const handleLoadPreset = (preset: CompliancePreset) => {
    setActivePresetId(preset.id);
    setDocTitle(preset.title);
    setDocText(preset.text);
    setCheckError(null);
  };

  const handleFileUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      const content = typeof reader.result === 'string' ? reader.result : '';
      setDocTitle(file.name.replace(/\.(txt|md)$/i, ''));
      setDocText(content);
      setActivePresetId(null);
      setCheckError(null);
    };
    reader.readAsText(file, 'utf-8');
    e.target.value = '';
  };

  const handleRunCheck = async () => {
    const text = docText.trim();
    if (!text || checking) return;
    setChecking(true);
    setCheckError(null);
    setSeverityFilter('all');
    try {
      const res = await api.checkCompliance({
        text,
        title: docTitle.trim() || '入力文書',
        max_laws: 25,
      });
      setResult(res);
    } catch (err) {
      setCheckError(err instanceof Error ? err.message : '突合チェックに失敗しました');
    } finally {
      setChecking(false);
    }
  };

  const openFindingArticle = (
    finding: ComplianceFinding,
    mode: 'code' | 'mishiko',
    openToSide = false
  ) => {
    const targetFile =
      mode === 'mishiko'
        ? finding.has_mishiko_article && finding.file
          ? finding.file
          : finding.mishiko_changed_files[0] || finding.file
        : finding.file;

    if (!targetFile && mode === 'code' && !openToSide) {
      onOpenLawByPath(finding.law_path, finding.law_title);
      return;
    }

    onOpenArticle(
      {
        kind: 'article',
        lawPath: finding.law_path,
        lawTitle: finding.law_title,
        file: targetFile || 'art-001.md',
        articleNum: finding.article_num || undefined,
        caption: finding.caption ?? null,
        hasMishiko: finding.has_mishiko_article || finding.has_mishiko_law,
        mode,
      },
      openToSide
    );
  };

  return (
    <div
      className="flex-1 flex flex-col min-w-0 min-h-0 h-full overflow-hidden"
      style={{ backgroundColor: 'var(--bg-canvas)' }}
    >
      {/* Workbench Header */}
      <div
        className="px-4 py-2.5 border-b flex items-center justify-between gap-3 shrink-0"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderColor: 'var(--border-default)',
        }}
      >
        <div className="flex items-center gap-2.5 min-w-0">
          <div
            className="w-7 h-7 rounded-lg border flex items-center justify-center shrink-0"
            style={{
              backgroundColor: 'var(--note-rose-bg)',
              borderColor: 'var(--note-rose-border)',
              color: 'var(--note-rose)',
            }}
          >
            <ShieldAlert className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <h1
              className="text-sm font-bold tracking-tight truncate"
              style={{ color: 'var(--text-primary)' }}
            >
              法改正インパクトチェック（規約・社内規程 突合）
            </h1>
            <p className="text-[11px] truncate" style={{ color: 'var(--text-muted)' }}>
              就業規則・利用規約・プライバシーポリシー・契約書を現行法令および未施行改正（mishiko）と自動突合します
            </p>
          </div>
        </div>

        <button
          type="button"
          onClick={onReturnToEditor}
          className="h-7 px-2.5 rounded-md border text-xs inline-flex items-center gap-1.5 shrink-0 cursor-pointer transition-colors"
          style={{
            backgroundColor: 'var(--bg-canvas)',
            borderColor: 'var(--border-default)',
            color: 'var(--text-secondary)',
          }}
        >
          <ArrowLeft className="w-3.5 h-3.5" />
          <span>エディタに戻る</span>
        </button>
      </div>

      {/* 2-Pane Palantir-style Workbench */}
      <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-12 overflow-hidden">
        {/* Left Input Pane */}
        <section
          className="lg:col-span-5 flex flex-col min-h-0 border-b lg:border-b-0 lg:border-r p-4 space-y-3 overflow-y-auto"
          style={{
            backgroundColor: 'var(--bg-surface)',
            borderColor: 'var(--border-default)',
          }}
        >
          {/* Presets Bar */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11px]">
              <span className="font-semibold" style={{ color: 'var(--text-secondary)' }}>
                1-click サンプル読込
              </span>
              <div className="flex items-center gap-1.5">
                <input
                  ref={fileInputRef}
                  type="file"
                  accept=".txt,.md,text/plain,text/markdown"
                  onChange={handleFileUpload}
                  className="hidden"
                />
                <button
                  type="button"
                  onClick={() => fileInputRef.current?.click()}
                  className="h-6 px-2 rounded border text-[11px] inline-flex items-center gap-1 cursor-pointer transition-colors"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-default)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  <Upload className="w-3 h-3" />
                  <span>.txt/.md読込</span>
                </button>
                {docText && (
                  <button
                    type="button"
                    onClick={() => {
                      setDocText('');
                      setActivePresetId(null);
                      setResult(null);
                    }}
                    className="h-6 px-2 rounded border text-[11px] inline-flex items-center gap-1 cursor-pointer"
                    style={{
                      backgroundColor: 'var(--bg-canvas)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-muted)',
                    }}
                  >
                    <Trash2 className="w-3 h-3" />
                    <span>クリア</span>
                  </button>
                )}
              </div>
            </div>

            {presetsLoading ? (
              <div className="flex items-center gap-1.5 text-[11px]" style={{ color: 'var(--text-muted)' }}>
                <Loader2 className="w-3 h-3 animate-spin" />
                <span>サンプル規程を読込中…</span>
              </div>
            ) : (
              <div className="flex flex-wrap gap-1.5">
                {presets.map((p) => {
                  const active = activePresetId === p.id;
                  return (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => handleLoadPreset(p)}
                      title={p.description}
                      className="px-2.5 py-1 rounded-md border text-[11px] inline-flex items-center gap-1.5 cursor-pointer transition-colors"
                      style={{
                        backgroundColor: active ? 'var(--accent-mishiko-bg)' : 'var(--bg-canvas)',
                        borderColor: active
                          ? 'var(--accent-mishiko-border)'
                          : 'var(--border-default)',
                        color: active ? 'var(--accent-mishiko)' : 'var(--text-primary)',
                        fontWeight: active ? 600 : 500,
                      }}
                    >
                      <FileText className="w-3 h-3 shrink-0" />
                      <span>{p.title}</span>
                      <span
                        className="text-[9.5px] px-1 rounded"
                        style={{
                          backgroundColor: 'var(--bg-hover)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        {p.category}
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>

          {/* Document Title Input */}
          <div className="space-y-1">
            <label
              className="text-[11px] font-medium block"
              style={{ color: 'var(--text-muted)' }}
            >
              文書タイトル
            </label>
            <input
              type="text"
              value={docTitle}
              onChange={(e) => setDocTitle(e.target.value)}
              placeholder="例: 就業規則（2026年改定案）"
              className="w-full h-8 px-2.5 rounded-md border text-xs outline-none"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            />
          </div>

          {/* Document Body Textarea */}
          <div className="flex-1 flex flex-col min-h-[220px] space-y-1">
            <div className="flex items-center justify-between text-[11px]">
              <label className="font-medium" style={{ color: 'var(--text-muted)' }}>
                対象テキスト（条文番号・法律名・規制キーワードを自動抽出）
              </label>
              <span className="font-mono-ide text-[10px]" style={{ color: 'var(--text-muted)' }}>
                {formatNumber(docText.length)}文字 · {formatNumber(lineCount)}行
              </span>
            </div>
            <textarea
              value={docText}
              onChange={(e) => setDocText(e.target.value)}
              placeholder="就業規則、プライバシーポリシー、利用規約、契約書などの本文を貼り付けるか、上のサンプル読込ボタンを選択してください…"
              className="flex-1 w-full rounded-md border p-3 text-xs leading-relaxed outline-none resize-none legal-prose"
              style={{
                backgroundColor: 'var(--bg-input)',
                borderColor: 'var(--border-default)',
                color: 'var(--text-primary)',
              }}
            />
          </div>

          {checkError && (
            <div
              className="px-3 py-2 rounded-md border text-xs"
              style={{
                backgroundColor: 'var(--diff-del-bg)',
                borderColor: 'color-mix(in srgb, var(--diff-del-text) 45%, transparent)',
                color: 'var(--diff-del-text)',
              }}
            >
              {checkError}
            </div>
          )}

          {/* Primary Submit Button */}
          <button
            type="button"
            onClick={handleRunCheck}
            disabled={!docText.trim() || checking}
            className="w-full h-10 rounded-lg text-xs font-bold inline-flex items-center justify-center gap-2 cursor-pointer transition-opacity disabled:opacity-45 shadow-sm"
            style={{
              backgroundColor: 'var(--accent-primary)',
              color: '#0d1117',
            }}
          >
            {checking ? (
              <>
                <Loader2 className="w-4 h-4 animate-spin" />
                <span>現行法・mishiko ブランチと突合解析中…</span>
              </>
            ) : (
              <>
                <Search className="w-4 h-4" />
                <span>現行法・未施行改正と突合</span>
              </>
            )}
          </button>
        </section>

        {/* Right Analysis Results Pane */}
        <section className="lg:col-span-7 flex flex-col min-h-0 overflow-y-auto p-4 space-y-4">
          {!result ? (
            <div className="flex-1 flex flex-col items-center justify-center text-center p-8 space-y-4">
              <div
                className="w-12 h-12 rounded-xl border flex items-center justify-center"
                style={{
                  backgroundColor: 'var(--accent-mishiko-bg)',
                  borderColor: 'var(--accent-mishiko-border)',
                  color: 'var(--accent-mishiko)',
                }}
              >
                <Sparkles className="w-6 h-6" />
              </div>
              <div className="max-w-md space-y-1.5">
                <h2 className="text-sm font-bold" style={{ color: 'var(--text-primary)' }}>
                  社内規程・規約と法改正（mishiko）を瞬時に突合
                </h2>
                <p className="text-xs leading-relaxed" style={{ color: 'var(--text-muted)' }}>
                  左ペインに規程テキストを入力またはサンプルを読み込み、「現行法・未施行改正と突合」をクリックすると、引用条文とドメイン規定を抽出し、今後の施行予定改正による改定インパクトを診断します。
                </p>
              </div>
              {presets.length > 0 && (
                <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
                  {presets.map((p) => (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => handleLoadPreset(p)}
                      className="px-3 py-1.5 rounded-md border text-xs font-medium cursor-pointer transition-colors"
                      style={{
                        backgroundColor: 'var(--bg-surface)',
                        borderColor: 'var(--border-default)',
                        color: 'var(--accent-ref)',
                      }}
                    >
                      サンプル「{p.title}」を読み込む
                    </button>
                  ))}
                </div>
              )}
            </div>
          ) : (
            <>
              {/* 4 KPI Summary Cards */}
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5 shrink-0">
                {(
                  [
                    {
                      key: 'high' as const,
                      label: '要改定確認',
                      sub: 'mishiko 直撃',
                      value: result.summary.high_risk,
                    },
                    {
                      key: 'medium' as const,
                      label: '関連法に施行予定',
                      sub: 'mishiko 対象法',
                      value: result.summary.medium_risk,
                    },
                    {
                      key: 'info' as const,
                      label: '直近改正あり',
                      sub: '2年以内施行',
                      value: result.summary.recent_amended,
                    },
                    {
                      key: 'ok' as const,
                      label: '現行確認済',
                      sub: '予定改正なし',
                      value: result.summary.ok_count,
                    },
                  ] as const
                ).map((kpi) => {
                  const meta = SEVERITY_META[kpi.key];
                  const active = severityFilter === kpi.key;
                  const Icon = meta.icon;
                  return (
                    <button
                      key={kpi.key}
                      type="button"
                      onClick={() =>
                        setSeverityFilter((curr) => (curr === kpi.key ? 'all' : kpi.key))
                      }
                      className="text-left p-3 rounded-lg border transition-all cursor-pointer"
                      style={{
                        backgroundColor: active ? meta.bg : 'var(--bg-surface)',
                        borderColor: active ? meta.color : 'var(--border-default)',
                      }}
                    >
                      <div className="flex items-center justify-between gap-1">
                        <span
                          className="text-[10.5px] font-semibold truncate"
                          style={{ color: meta.color }}
                        >
                          {kpi.label}
                        </span>
                        <Icon className="w-3.5 h-3.5 shrink-0" style={{ color: meta.color }} />
                      </div>
                      <div
                        className="text-2xl font-bold font-mono-ide mt-1 leading-none"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {kpi.value}
                      </div>
                      <div
                        className="text-[10px] mt-1 truncate"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {kpi.sub}
                      </div>
                    </button>
                  );
                })}
              </div>

              {/* Filter Pills & Result Meta */}
              <div className="flex items-center justify-between gap-2 flex-wrap shrink-0">
                <div className="flex items-center gap-1.5 flex-wrap">
                  {(
                    [
                      ['all', `すべて (${result.summary.total_findings})`],
                      ['high', `要改定 (${result.summary.high_risk})`],
                      ['medium', `施行予定 (${result.summary.medium_risk})`],
                      ['info', `直近改正 (${result.summary.recent_amended})`],
                      ['ok', `確認済 (${result.summary.ok_count})`],
                    ] as const
                  ).map(([key, label]) => {
                    const active = severityFilter === key;
                    return (
                      <button
                        key={key}
                        type="button"
                        onClick={() => setSeverityFilter(key)}
                        className="px-2.5 py-1 rounded-full border text-[11px] cursor-pointer transition-colors"
                        style={{
                          backgroundColor: active ? 'var(--bg-active)' : 'var(--bg-surface)',
                          borderColor: active ? 'var(--accent-primary)' : 'var(--border-default)',
                          color: active ? 'var(--text-primary)' : 'var(--text-secondary)',
                          fontWeight: active ? 600 : 400,
                        }}
                      >
                        {label}
                      </button>
                    );
                  })}
                </div>

                <span className="font-mono-ide text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
                  対象: {result.doc_title}（{formatNumber(result.char_count)}字）
                </span>
              </div>

              {/* Findings List */}
              {filteredFindings.length === 0 ? (
                <div
                  className="py-10 rounded-lg border text-center text-xs"
                  style={{
                    backgroundColor: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-muted)',
                  }}
                >
                  該当する突合結果はありません
                </div>
              ) : (
                <div className="space-y-3 pb-6">
                  {filteredFindings.map((finding) => {
                    const meta = SEVERITY_META[finding.severity];
                    const Icon = meta.icon;
                    const hasAnyMishiko = finding.has_mishiko_article || finding.has_mishiko_law;

                    return (
                      <article
                        key={finding.id}
                        className="rounded-lg border p-3.5 space-y-2.5"
                        style={{
                          backgroundColor: 'var(--bg-surface)',
                          borderColor:
                            finding.severity === 'high'
                              ? meta.border
                              : 'var(--border-default)',
                          borderLeftWidth: '3.5px',
                          borderLeftColor: meta.color,
                        }}
                      >
                        {/* Header: Severity + Law/Article Title */}
                        <div className="flex items-start justify-between gap-2 flex-wrap">
                          <div className="space-y-0.5 min-w-0">
                            <div className="flex items-center gap-1.5 flex-wrap">
                              <span
                                className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10.5px] font-bold border"
                                style={{
                                  backgroundColor: meta.bg,
                                  borderColor: meta.border,
                                  color: meta.color,
                                }}
                              >
                                <Icon className="w-3 h-3" />
                                <span>{finding.severity_label || meta.label}</span>
                              </span>
                              <span
                                className="text-xs font-bold"
                                style={{ color: 'var(--text-primary)' }}
                              >
                                {finding.law_title}
                                {(finding.article_num || finding.file) &&
                                  ` ${formatArticleLabel(finding.article_num, finding.file || '')}`}
                              </span>
                              {finding.caption && (
                                <span
                                  className="text-[11px]"
                                  style={{ color: 'var(--text-secondary)' }}
                                >
                                  {finding.caption}
                                </span>
                              )}
                            </div>

                            <div
                              className="text-[10.5px] font-mono-ide flex items-center gap-2 flex-wrap"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {finding.kind_label && <span>{finding.kind_label}</span>}
                              {finding.law_num && <span>{finding.law_num}</span>}
                              <span>{finding.law_path}</span>
                              {finding.latest_in_force && (
                                <span>最新施行: {finding.latest_in_force}</span>
                              )}
                            </div>
                          </div>
                        </div>

                        {/* Reason */}
                        <p
                          className="text-xs leading-relaxed"
                          style={{ color: 'var(--text-primary)' }}
                        >
                          {finding.reason}
                        </p>

                        {/* Mishiko Pending Amendment Banner */}
                        {hasAnyMishiko && (
                          <div
                            className="px-2.5 py-2 rounded-md border flex items-start gap-2 text-[11px]"
                            style={{
                              backgroundColor: 'var(--accent-mishiko-bg)',
                              borderColor: 'var(--accent-mishiko-border)',
                              color: 'var(--accent-mishiko)',
                            }}
                          >
                            <Sparkles className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                            <div className="min-w-0 space-y-0.5">
                              <div className="flex items-center gap-2 flex-wrap font-semibold">
                                <span className="inline-flex items-center gap-1 font-mono-ide">
                                  <Calendar className="w-3 h-3" />
                                  <span>
                                    施行予定: {finding.mishiko_in_force_date || '施行日未定'}
                                  </span>
                                </span>
                                {finding.mishiko_changed_files.length > 0 && (
                                  <span className="font-mono-ide text-[10px] opacity-85">
                                    ({finding.mishiko_changed_files.length}条が変更対象)
                                  </span>
                                )}
                              </div>
                              {finding.mishiko_amending_law && (
                                <div
                                  className="text-[10.5px]"
                                  style={{ color: 'var(--text-secondary)' }}
                                >
                                  改正根拠: {finding.mishiko_amending_law}
                                </div>
                              )}
                              {finding.mishiko_date_note && (
                                <div
                                  className="text-[10.5px]"
                                  style={{ color: 'var(--text-muted)' }}
                                >
                                  {finding.mishiko_date_note}
                                </div>
                              )}
                            </div>
                          </div>
                        )}

                        {/* Quoted Matching Lines from User Document */}
                        {finding.doc_matches.length > 0 && (
                          <div
                            className="rounded-md border divide-y overflow-hidden"
                            style={{
                              backgroundColor: 'var(--bg-canvas)',
                              borderColor: 'var(--border-subtle)',
                            }}
                          >
                            {finding.doc_matches.slice(0, 3).map((m, idx) => (
                              <div
                                key={`${m.line_no}-${idx}`}
                                className="px-2.5 py-1.5 flex items-start gap-2 text-[11px]"
                                style={{ borderColor: 'var(--border-subtle)' }}
                              >
                                <span
                                  className="font-mono-ide text-[10px] px-1.5 py-0.2 rounded shrink-0 mt-0.5"
                                  style={{
                                    backgroundColor: 'var(--bg-hover)',
                                    color: 'var(--text-muted)',
                                  }}
                                >
                                  L{m.line_no}
                                </span>
                                <span
                                  className="text-[9.5px] px-1.5 py-0.2 rounded shrink-0 mt-0.5 font-medium"
                                  style={{
                                    backgroundColor:
                                      m.match_type === 'citation'
                                        ? 'var(--accent-ref-bg)'
                                        : 'var(--accent-def-bg)',
                                    color:
                                      m.match_type === 'citation'
                                        ? 'var(--accent-ref)'
                                        : 'var(--accent-def)',
                                  }}
                                >
                                  {m.match_type === 'citation' ? '条文引用' : '規定語句'}
                                </span>
                                <span
                                  className="leading-relaxed break-words"
                                  style={{ color: 'var(--text-secondary)' }}
                                >
                                  {highlightMatchSnippet(m.snippet, m.matched_text)}
                                </span>
                              </div>
                            ))}
                          </div>
                        )}

                        {/* Action Buttons */}
                        <div className="flex items-center gap-2 flex-wrap pt-0.5">
                          {hasAnyMishiko && (
                            <button
                              type="button"
                              onClick={() => openFindingArticle(finding, 'mishiko', false)}
                              className="h-7 px-2.5 rounded-md border text-[11px] font-semibold inline-flex items-center gap-1.5 cursor-pointer transition-colors"
                              style={{
                                backgroundColor: 'var(--accent-mishiko-bg)',
                                borderColor: 'var(--accent-mishiko-border)',
                                color: 'var(--accent-mishiko)',
                              }}
                            >
                              <Sparkles className="w-3.5 h-3.5" />
                              <span>施行予定Diffを見る</span>
                            </button>
                          )}

                          <button
                            type="button"
                            onClick={() => openFindingArticle(finding, 'code', false)}
                            className="h-7 px-2.5 rounded-md border text-[11px] font-medium inline-flex items-center gap-1.5 cursor-pointer transition-colors"
                            style={{
                              backgroundColor: 'var(--bg-canvas)',
                              borderColor: 'var(--border-default)',
                              color: 'var(--text-primary)',
                            }}
                          >
                            <FileCode2 className="w-3.5 h-3.5" style={{ color: 'var(--accent-ref)' }} />
                            <span>条文を開く</span>
                          </button>

                          <button
                            type="button"
                            onClick={() => openFindingArticle(finding, 'code', true)}
                            className="h-7 px-2.5 rounded-md border text-[11px] inline-flex items-center gap-1.5 cursor-pointer transition-colors"
                            style={{
                              backgroundColor: 'var(--bg-canvas)',
                              borderColor: 'var(--border-default)',
                              color: 'var(--text-secondary)',
                            }}
                          >
                            <Columns2 className="w-3.5 h-3.5" />
                            <span>分割で比較</span>
                          </button>
                        </div>
                      </article>
                    );
                  })}
                </div>
              )}
            </>
          )}
        </section>
      </div>
    </div>
  );
}
