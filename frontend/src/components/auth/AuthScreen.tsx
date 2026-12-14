import { useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  Copy,
  Download,
  Eye,
  EyeOff,
  Fingerprint,
  KeyRound,
  Loader2,
  Lock,
  Moon,
  ShieldCheck,
  Sparkles,
  Sun,
  Usb,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  AuthIssueKeyResponse,
  AuthSetupStatusResponse,
  AuthUserInfo,
  ThemeMode,
} from '../../types/api';
import {
  formatWebAuthnError,
  isWebAuthnSupported,
  prepareRequestOptions,
  serializeAuthenticationCredential,
} from '../../utils/webauthn';
import { LawIdeLogo } from '../ide/LawIdeLogo';

interface AuthScreenProps {
  setupStatus: AuthSetupStatusResponse;
  theme: ThemeMode;
  onToggleTheme: () => void;
  onAuthenticated: (user: AuthUserInfo, isFirstSetup: boolean) => void;
}

type LoginTab = 'password' | 'key';

function downloadKeyAsText(key: string, filename = 'lawide-setup-key.txt') {
  const content = [
    '==================================================',
    'Japan Law IDE Viewer (LawIDE) — セットアップキー',
    '==================================================',
    '',
    `セットアップキー: ${key}`,
    `発行日時: ${new Date().toLocaleString('ja-JP')}`,
    '',
    '※ このキーは厳重に保管し、第三者には共有しないでください。',
    '※ ログイン後にセキュリティ設定からユーザー名・パスワード・2FA・YubiKey を設定できます。',
    '',
  ].join('\n');
  const blob = new Blob([content], { type: 'text/plain;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

async function copyToClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // fallback below
  }
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

export function AuthScreen({
  setupStatus,
  theme,
  onToggleTheme,
  onAuthenticated,
}: AuthScreenProps) {
  const isFirstSetup = setupStatus.needs_setup;

  // First-time setup state
  const [issuedKey, setIssuedKey] = useState<AuthIssueKeyResponse | null>(null);
  const [issuingKey, setIssuingKey] = useState(false);
  const [copiedKey, setCopiedKey] = useState(false);
  const [setupKeyInput, setSetupKeyInput] = useState('');

  // Normal login state
  const [loginTab, setLoginTab] = useState<LoginTab>('password');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [recoveryKeyInput, setRecoveryKeyInput] = useState('');

  // 2FA challenge state
  const [pending2fa, setPending2fa] = useState<{
    token: string;
    methods: string[];
  } | null>(null);
  const [totpCode, setTotpCode] = useState('');

  // Shared status
  const [submitting, setSubmitting] = useState(false);
  const [webauthnBusy, setWebauthnBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleIssueSetupKey = async () => {
    setIssuingKey(true);
    setError(null);
    try {
      const res = await api.issueSetupKey();
      setIssuedKey(res);
      setCopiedKey(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'セットアップキーの発行に失敗しました');
    } finally {
      setIssuingKey(false);
    }
  };

  const handleCopyIssuedKey = async () => {
    if (!issuedKey) return;
    const ok = await copyToClipboard(issuedKey.setup_key);
    if (ok) {
      setCopiedKey(true);
      window.setTimeout(() => setCopiedKey(false), 2000);
    }
  };

  const handleLoginWithSetupKey = async (e: React.FormEvent, keyValue: string) => {
    e.preventDefault();
    const trimmed = keyValue.trim();
    if (!trimmed || submitting) return;
    setSubmitting(true);
    setError(null);
    try {
      const res = await api.loginWithSetupKey({ setup_key: trimmed });
      if (res.authenticated && res.user) {
        onAuthenticated(res.user, isFirstSetup || !res.user.setup_completed);
      } else {
        setError('セットアップキーの認証に失敗しました');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'セットアップキーが無効です');
    } finally {
      setSubmitting(false);
    }
  };

  const handlePasswordLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!username.trim() || !password || submitting) return;
    setSubmitting(true);
    setError(null);
    try {
      const res = await api.loginPassword({
        username: username.trim(),
        password,
      });
      if (res.requires_2fa && res.pending_token) {
        setPending2fa({
          token: res.pending_token,
          methods: res.methods.length > 0 ? res.methods : ['totp'],
        });
        setTotpCode('');
        // The password has been verified; do not keep it in component state during the 2FA step.
        setPassword('');
        setShowPassword(false);
      } else if (res.authenticated && res.user) {
        onAuthenticated(res.user, false);
      } else {
        setError('ログインに失敗しました');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'ユーザー名またはパスワードが正しくありません');
    } finally {
      setSubmitting(false);
    }
  };

  const handleVerify2fa = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!pending2fa || !totpCode.trim() || submitting) return;
    setSubmitting(true);
    setError(null);
    try {
      const res = await api.verify2fa({
        pending_token: pending2fa.token,
        code: totpCode.trim(),
      });
      if (res.authenticated && res.user) {
        onAuthenticated(res.user, false);
      } else {
        setError('認証コードの確認に失敗しました');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : '認証コードが正しくありません');
    } finally {
      setSubmitting(false);
    }
  };

  const handleWebAuthnLogin = async (pendingToken?: string) => {
    if (webauthnBusy) return;
    if (!isWebAuthnSupported()) {
      setError(
        'このブラウザ環境では WebAuthn (YubiKey / パスキー) が利用できません。Chrome / Safari / Edge 等の対応ブラウザで localhost または HTTPS からアクセスしてください。'
      );
      return;
    }
    setWebauthnBusy(true);
    setError(null);
    try {
      const startRes = await api.startWebAuthnLogin({
        username: !pendingToken && username.trim() ? username.trim() : undefined,
        pending_token: pendingToken,
      });
      const publicKeyOptions = prepareRequestOptions(startRes.public_key);
      const assertion = (await navigator.credentials.get({
        publicKey: publicKeyOptions,
      })) as PublicKeyCredential | null;

      if (!assertion) {
        setError('セキュリティキーの認証がキャンセルされました');
        return;
      }

      const serialized = serializeAuthenticationCredential(assertion);
      const finishRes = await api.finishWebAuthnLogin({
        challenge_id: startRes.challenge_id,
        pending_token: pendingToken,
        credential: serialized,
      });

      if (finishRes.authenticated && finishRes.user) {
        onAuthenticated(finishRes.user, false);
      } else {
        setError('セキュリティキーによるログインに失敗しました');
      }
    } catch (err) {
      setError(formatWebAuthnError(err));
    } finally {
      setWebauthnBusy(false);
    }
  };

  return (
    <div
      className="h-screen w-screen flex flex-col relative overflow-y-auto auth-architectural-grid"
      style={{ backgroundColor: 'var(--bg-canvas)', color: 'var(--text-primary)' }}
      data-testid="auth-screen"
    >
      {/* Top Minimal Architectural Bar */}
      <div className="flex items-center justify-between px-6 py-4 shrink-0">
        <div className="flex items-center gap-2.5">
          <div
            className="w-7 h-7 rounded-md overflow-hidden border shrink-0"
            style={{ borderColor: 'var(--border-default)' }}
          >
            <LawIdeLogo className="w-full h-full block" />
          </div>
          <div className="flex items-baseline gap-2">
            <span className="text-sm font-bold tracking-tight">法令 IDE</span>
            <span
              className="font-mono-ide text-[10px] px-1.5 py-0.5 rounded border uppercase tracking-wider"
              style={{
                color: 'var(--text-muted)',
                borderColor: 'var(--border-default)',
                backgroundColor: 'var(--bg-surface)',
              }}
            >
              LawIDE Workspace
            </span>
          </div>
        </div>

        <button
          type="button"
          onClick={onToggleTheme}
          title={theme === 'dark' ? 'ライト（法令紙面）テーマへ切替' : 'ダーク IDE テーマへ切替'}
          className="h-8 px-2.5 rounded-md border flex items-center gap-1.5 text-xs cursor-pointer transition-colors"
          style={{
            backgroundColor: 'var(--bg-surface)',
            borderColor: 'var(--border-default)',
            color: 'var(--text-secondary)',
          }}
        >
          {theme === 'dark' ? <Sun className="w-3.5 h-3.5" /> : <Moon className="w-3.5 h-3.5" />}
          <span>{theme === 'dark' ? '紙面ライト' : 'ダーク IDE'}</span>
        </button>
      </div>

      {/* Main Centered Auth Card */}
      <div className="flex-1 flex items-center justify-center px-4 py-6">
        <div
          className="w-full max-w-[460px] rounded-xl border overflow-hidden"
          style={{
            backgroundColor: 'var(--bg-surface)',
            borderColor: 'var(--border-default)',
            boxShadow: 'var(--shadow-modal)',
          }}
        >
          {/* Card Architectural Header */}
          <div
            className="px-6 pt-6 pb-5 border-b space-y-3"
            style={{
              backgroundColor: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="flex items-center justify-between gap-3">
              <div className="flex items-center gap-3">
                <div
                  className="w-10 h-10 rounded-lg overflow-hidden border shrink-0"
                  style={{ borderColor: 'var(--border-strong)' }}
                >
                  <LawIdeLogo className="w-full h-full block" />
                </div>
                <div>
                  <div className="flex items-center gap-2">
                    <h1 className="text-base font-bold tracking-tight">
                      {isFirstSetup
                        ? '初回セットアップ'
                        : pending2fa
                          ? '2段階認証の確認'
                          : '法令 IDE へサインイン'}
                    </h1>
                  </div>
                  <p className="text-[11.5px] mt-0.5" style={{ color: 'var(--text-muted)' }}>
                    {isFirstSetup
                      ? 'セットアップキーの発行と初期ログイン'
                      : pending2fa
                        ? '認証アプリのコードまたはセキュリティキーで確認'
                        : '日本の法令・判例リサーチ環境（ローカル暗号化保護）'}
                  </p>
                </div>
              </div>

              <span
                className="font-mono-ide text-[10px] px-2 py-0.5 rounded-full border shrink-0 flex items-center gap-1"
                style={{
                  backgroundColor: isFirstSetup
                    ? 'var(--accent-ref-bg)'
                    : 'var(--diff-add-bg)',
                  borderColor: isFirstSetup
                    ? 'color-mix(in srgb, var(--accent-ref) 40%, transparent)'
                    : 'color-mix(in srgb, var(--diff-add-text) 40%, transparent)',
                  color: isFirstSetup ? 'var(--accent-ref)' : 'var(--diff-add-text)',
                }}
              >
                <ShieldCheck className="w-3 h-3" />
                <span>{isFirstSetup ? 'SETUP' : 'LOCAL AUTH'}</span>
              </span>
            </div>
          </div>

          {/* Card Body */}
          <div className="p-6 space-y-5">
            {error && (
              <div
                className="p-3 rounded-lg border text-xs flex items-start gap-2 leading-relaxed"
                style={{
                  backgroundColor: 'var(--diff-del-bg)',
                  borderColor: 'color-mix(in srgb, var(--diff-del-text) 45%, transparent)',
                  color: 'var(--diff-del-text)',
                }}
                role="alert"
              >
                <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" />
                <span className="break-words">{error}</span>
              </div>
            )}

            {/* MODE A: FIRST-TIME SETUP KEY FLOW */}
            {isFirstSetup ? (
              <div className="space-y-5">
                {/* Step 1: Issue Key */}
                <div className="space-y-3">
                  <div className="flex items-center gap-2">
                    <span
                      className="w-5 h-5 rounded-full font-mono-ide text-[11px] font-bold flex items-center justify-center shrink-0"
                      style={{
                        backgroundColor: issuedKey
                          ? 'var(--diff-add-bg)'
                          : 'var(--accent-primary)',
                        color: issuedKey ? 'var(--diff-add-text)' : '#0d1117',
                      }}
                    >
                      {issuedKey ? <Check className="w-3 h-3" /> : '1'}
                    </span>
                    <span className="text-xs font-semibold">
                      セットアップキーの発行
                    </span>
                  </div>

                  {!issuedKey ? (
                    <div
                      className="p-4 rounded-lg border space-y-3"
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderColor: 'var(--border-default)',
                      }}
                    >
                      <p
                        className="text-xs leading-relaxed"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        {setupStatus.has_issued_key
                          ? 'すでに発行済みのセットアップキーがあります。下の欄にキーを入力してログインするか、新しいキーを再発行できます。'
                          : '初回起動時のセキュリティ保護のため、管理者用のワンタイム・セットアップキーを発行してください。'}
                      </p>
                      <button
                        type="button"
                        onClick={handleIssueSetupKey}
                        disabled={issuingKey}
                        data-testid="issue-setup-key-btn"
                        className="w-full h-9 px-4 rounded-lg text-xs font-semibold flex items-center justify-center gap-2 cursor-pointer transition-opacity disabled:opacity-60"
                        style={{
                          backgroundColor: 'var(--accent-primary)',
                          color: '#0d1117',
                        }}
                      >
                        {issuingKey ? (
                          <Loader2 className="w-4 h-4 animate-spin" />
                        ) : (
                          <Sparkles className="w-4 h-4" />
                        )}
                        <span>
                          {setupStatus.has_issued_key
                            ? 'セットアップキーを再発行'
                            : 'セットアップキーを発行'}
                        </span>
                      </button>
                    </div>
                  ) : (
                    <div
                      className="p-4 rounded-lg border space-y-3"
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderColor: 'color-mix(in srgb, var(--accent-primary) 45%, transparent)',
                      }}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span
                          className="text-[11px] font-semibold uppercase tracking-wider font-mono-ide"
                          style={{ color: 'var(--accent-primary)' }}
                        >
                          ISSUED SETUP KEY
                        </span>
                        <span
                          className="text-[10.5px] font-mono-ide"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          1回限り表示
                        </span>
                      </div>

                      <div
                        data-testid="issued-setup-key"
                        className="px-3 py-2.5 rounded-md border font-mono-ide text-sm font-bold tracking-wider text-center select-all break-all"
                        style={{
                          backgroundColor: 'var(--bg-elevated)',
                          borderColor: 'var(--border-strong)',
                          color: 'var(--text-primary)',
                        }}
                      >
                        {issuedKey.setup_key}
                      </div>

                      <div className="grid grid-cols-2 gap-2">
                        <button
                          type="button"
                          onClick={handleCopyIssuedKey}
                          className="h-8 px-3 rounded-md border text-xs font-medium flex items-center justify-center gap-1.5 cursor-pointer transition-colors"
                          style={{
                            backgroundColor: copiedKey
                              ? 'var(--diff-add-bg)'
                              : 'var(--bg-surface)',
                            borderColor: copiedKey
                              ? 'color-mix(in srgb, var(--diff-add-text) 50%, transparent)'
                              : 'var(--border-default)',
                            color: copiedKey
                              ? 'var(--diff-add-text)'
                              : 'var(--text-primary)',
                          }}
                        >
                          {copiedKey ? (
                            <Check className="w-3.5 h-3.5" />
                          ) : (
                            <Copy className="w-3.5 h-3.5" />
                          )}
                          <span>{copiedKey ? 'コピーしました' : 'キーをコピー'}</span>
                        </button>

                        <button
                          type="button"
                          onClick={() => downloadKeyAsText(issuedKey.setup_key)}
                          className="h-8 px-3 rounded-md border text-xs font-medium flex items-center justify-center gap-1.5 cursor-pointer transition-colors"
                          style={{
                            backgroundColor: 'var(--bg-surface)',
                            borderColor: 'var(--border-default)',
                            color: 'var(--text-primary)',
                          }}
                        >
                          <Download className="w-3.5 h-3.5" />
                          <span>.txt として保存</span>
                        </button>
                      </div>

                      <div
                        className="px-2.5 py-2 rounded-md border text-[11px] flex items-start gap-2 leading-relaxed"
                        style={{
                          backgroundColor: 'var(--note-amber-bg)',
                          borderColor: 'var(--note-amber-border)',
                          color: 'var(--note-amber)',
                        }}
                      >
                        <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                        <span>
                          このキーは安全に保管してください。サーバーには SHA-256 ハッシュのみが保存され、再表示はできません。
                        </span>
                      </div>
                    </div>
                  )}
                </div>

                {/* Step 2: Enter Setup Key & Login */}
                {(issuedKey || setupStatus.has_issued_key) && (
                  <form
                    onSubmit={(e) => handleLoginWithSetupKey(e, setupKeyInput)}
                    className="space-y-3 pt-1 border-t"
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <div className="flex items-center justify-between gap-2 pt-2">
                      <div className="flex items-center gap-2">
                        <span
                          className="w-5 h-5 rounded-full font-mono-ide text-[11px] font-bold flex items-center justify-center shrink-0"
                          style={{
                            backgroundColor: 'var(--accent-primary)',
                            color: '#0d1117',
                          }}
                        >
                          2
                        </span>
                        <span className="text-xs font-semibold">
                          セットアップキーでログイン
                        </span>
                      </div>
                      {issuedKey && !setupKeyInput && (
                        <button
                          type="button"
                          onClick={() => setSetupKeyInput(issuedKey.setup_key)}
                          className="text-[11px] underline cursor-pointer"
                          style={{ color: 'var(--accent-primary)' }}
                        >
                          発行キーを入力欄へ反映
                        </button>
                      )}
                    </div>

                    <input
                      type="text"
                      value={setupKeyInput}
                      onChange={(e) => setSetupKeyInput(e.target.value)}
                      data-testid="setup-key-input"
                      placeholder="LAWIDE-XXXX-XXXX-XXXX-XXXX"
                      autoComplete="off"
                      spellCheck={false}
                      className="w-full h-9 px-3 rounded-lg border font-mono-ide text-xs tracking-wider outline-none"
                      style={{
                        backgroundColor: 'var(--bg-input)',
                        borderColor: 'var(--border-default)',
                        color: 'var(--text-primary)',
                      }}
                    />

                    <button
                      type="submit"
                      disabled={!setupKeyInput.trim() || submitting}
                      data-testid="setup-login-btn"
                      className="w-full h-9 px-4 rounded-lg text-xs font-semibold flex items-center justify-center gap-2 cursor-pointer transition-opacity disabled:opacity-50"
                      style={{
                        backgroundColor: 'var(--diff-add-text)',
                        color: '#0d1117',
                      }}
                    >
                      {submitting ? (
                        <Loader2 className="w-4 h-4 animate-spin" />
                      ) : (
                        <KeyRound className="w-4 h-4" />
                      )}
                      <span>キーでログインして開始</span>
                    </button>
                  </form>
                )}
              </div>
            ) : pending2fa ? (
              /* MODE B: 2-FACTOR VERIFICATION STEP */
              <div className="space-y-4">
                <form onSubmit={handleVerify2fa} className="space-y-3">
                  <div className="space-y-1.5">
                    <label
                      className="block text-xs font-semibold"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      6桁の認証コード（TOTP）またはバックアップコード
                    </label>
                    <input
                      type="text"
                      value={totpCode}
                      onChange={(e) => setTotpCode(e.target.value)}
                      placeholder="123456 または XXXX-XXXX"
                      autoFocus
                      autoComplete="one-time-code"
                      data-testid="totp-verify-input"
                      className="w-full h-10 px-3 rounded-lg border font-mono-ide text-base tracking-[0.2em] text-center outline-none"
                      style={{
                        backgroundColor: 'var(--bg-input)',
                        borderColor: 'var(--border-default)',
                        color: 'var(--text-primary)',
                      }}
                    />
                  </div>

                  <button
                    type="submit"
                    disabled={!totpCode.trim() || submitting}
                    data-testid="totp-verify-btn"
                    className="w-full h-9 px-4 rounded-lg text-xs font-semibold flex items-center justify-center gap-2 cursor-pointer transition-opacity disabled:opacity-50"
                    style={{
                      backgroundColor: 'var(--accent-primary)',
                      color: '#0d1117',
                    }}
                  >
                    {submitting ? (
                      <Loader2 className="w-4 h-4 animate-spin" />
                    ) : (
                      <ShieldCheck className="w-4 h-4" />
                    )}
                    <span>認証コードを確認</span>
                  </button>
                </form>

                {pending2fa.methods.includes('webauthn') && (
                  <>
                    <div className="flex items-center gap-3">
                      <div className="flex-1 h-px" style={{ backgroundColor: 'var(--border-subtle)' }} />
                      <span className="text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
                        または
                      </span>
                      <div className="flex-1 h-px" style={{ backgroundColor: 'var(--border-subtle)' }} />
                    </div>

                    <button
                      type="button"
                      onClick={() => handleWebAuthnLogin(pending2fa.token)}
                      disabled={webauthnBusy}
                      className="w-full h-9 px-4 rounded-lg border text-xs font-semibold flex items-center justify-center gap-2 cursor-pointer transition-colors disabled:opacity-50"
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderColor: 'var(--border-strong)',
                        color: 'var(--text-primary)',
                      }}
                    >
                      {webauthnBusy ? (
                        <Loader2 className="w-4 h-4 animate-spin" />
                      ) : (
                        <Usb className="w-4 h-4" style={{ color: 'var(--accent-primary)' }} />
                      )}
                      <span>YubiKey / パスキーをタッチして認証</span>
                    </button>
                  </>
                )}

                <button
                  type="button"
                  onClick={() => {
                    setPending2fa(null);
                    setTotpCode('');
                    setError(null);
                  }}
                  className="w-full h-8 text-xs flex items-center justify-center gap-1.5 cursor-pointer hover:underline"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <ArrowLeft className="w-3.5 h-3.5" />
                  <span>ログイン画面へ戻る</span>
                </button>
              </div>
            ) : (
              /* MODE C: NORMAL LOGIN SCREEN */
              <div className="space-y-4">
                {/* Segmented Tabs */}
                <div
                  className="grid grid-cols-2 p-1 rounded-lg border gap-1"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-default)',
                  }}
                >
                  <button
                    type="button"
                    onClick={() => {
                      setLoginTab('password');
                      setError(null);
                    }}
                    className="h-7 rounded-md text-xs font-semibold flex items-center justify-center gap-1.5 cursor-pointer transition-colors"
                    style={{
                      backgroundColor:
                        loginTab === 'password' ? 'var(--bg-active)' : 'transparent',
                      color:
                        loginTab === 'password'
                          ? 'var(--text-primary)'
                          : 'var(--text-muted)',
                    }}
                  >
                    <Lock className="w-3.5 h-3.5" />
                    <span>パスワードログイン</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setLoginTab('key');
                      setError(null);
                    }}
                    className="h-7 rounded-md text-xs font-semibold flex items-center justify-center gap-1.5 cursor-pointer transition-colors"
                    style={{
                      backgroundColor: loginTab === 'key' ? 'var(--bg-active)' : 'transparent',
                      color:
                        loginTab === 'key' ? 'var(--text-primary)' : 'var(--text-muted)',
                    }}
                  >
                    <KeyRound className="w-3.5 h-3.5" />
                    <span>リカバリーキー</span>
                  </button>
                </div>

                {loginTab === 'password' ? (
                  <form onSubmit={handlePasswordLogin} className="space-y-3">
                    <div className="space-y-1">
                      <label
                        className="block text-[11px] font-medium"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        ユーザー名
                      </label>
                      <input
                        type="text"
                        value={username}
                        onChange={(e) => setUsername(e.target.value)}
                        placeholder="username"
                        autoComplete="username"
                        autoFocus
                        data-testid="login-username-input"
                        className="w-full h-9 px-3 rounded-lg border text-xs outline-none"
                        style={{
                          backgroundColor: 'var(--bg-input)',
                          borderColor: 'var(--border-default)',
                          color: 'var(--text-primary)',
                        }}
                      />
                    </div>

                    <div className="space-y-1">
                      <label
                        className="block text-[11px] font-medium"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        パスワード
                      </label>
                      <div className="relative">
                        <input
                          type={showPassword ? 'text' : 'password'}
                          value={password}
                          onChange={(e) => setPassword(e.target.value)}
                          placeholder="••••••••"
                          autoComplete="current-password"
                          data-testid="login-password-input"
                          className="w-full h-9 pl-3 pr-9 rounded-lg border text-xs outline-none"
                          style={{
                            backgroundColor: 'var(--bg-input)',
                            borderColor: 'var(--border-default)',
                            color: 'var(--text-primary)',
                          }}
                        />
                        <button
                          type="button"
                          onClick={() => setShowPassword((v) => !v)}
                          className="absolute right-2.5 top-1/2 -translate-y-1/2 p-0.5 cursor-pointer"
                          style={{ color: 'var(--text-muted)' }}
                          title={showPassword ? 'パスワードを隠す' : 'パスワードを表示'}
                        >
                          {showPassword ? (
                            <EyeOff className="w-3.5 h-3.5" />
                          ) : (
                            <Eye className="w-3.5 h-3.5" />
                          )}
                        </button>
                      </div>
                    </div>

                    <button
                      type="submit"
                      disabled={!username.trim() || !password || submitting}
                      data-testid="login-submit-btn"
                      className="w-full h-9 px-4 rounded-lg text-xs font-semibold flex items-center justify-center gap-2 cursor-pointer transition-opacity disabled:opacity-50"
                      style={{
                        backgroundColor: 'var(--accent-primary)',
                        color: '#0d1117',
                      }}
                    >
                      {submitting ? (
                        <Loader2 className="w-4 h-4 animate-spin" />
                      ) : (
                        <Lock className="w-3.5 h-3.5" />
                      )}
                      <span>サインイン</span>
                    </button>
                  </form>
                ) : (
                  <form
                    onSubmit={(e) => handleLoginWithSetupKey(e, recoveryKeyInput)}
                    className="space-y-3"
                  >
                    <div className="space-y-1">
                      <label
                        className="block text-[11px] font-medium"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        セットアップ / リカバリーキー
                      </label>
                      <input
                        type="text"
                        value={recoveryKeyInput}
                        onChange={(e) => setRecoveryKeyInput(e.target.value)}
                        placeholder="LAWIDE-XXXX-XXXX-XXXX-XXXX"
                        autoComplete="off"
                        spellCheck={false}
                        autoFocus
                        className="w-full h-9 px-3 rounded-lg border font-mono-ide text-xs tracking-wider outline-none"
                        style={{
                          backgroundColor: 'var(--bg-input)',
                          borderColor: 'var(--border-default)',
                          color: 'var(--text-primary)',
                        }}
                      />
                    </div>

                    <button
                      type="submit"
                      disabled={!recoveryKeyInput.trim() || submitting}
                      className="w-full h-9 px-4 rounded-lg text-xs font-semibold flex items-center justify-center gap-2 cursor-pointer transition-opacity disabled:opacity-50"
                      style={{
                        backgroundColor: 'var(--accent-primary)',
                        color: '#0d1117',
                      }}
                    >
                      {submitting ? (
                        <Loader2 className="w-4 h-4 animate-spin" />
                      ) : (
                        <KeyRound className="w-3.5 h-3.5" />
                      )}
                      <span>キーでサインイン</span>
                    </button>
                  </form>
                )}

                {/* WebAuthn / YubiKey Login Divider + Button */}
                <div className="flex items-center gap-3 pt-1">
                  <div className="flex-1 h-px" style={{ backgroundColor: 'var(--border-subtle)' }} />
                  <span className="text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
                    FIDO2 / WebAuthn
                  </span>
                  <div className="flex-1 h-px" style={{ backgroundColor: 'var(--border-subtle)' }} />
                </div>

                <button
                  type="button"
                  onClick={() => handleWebAuthnLogin()}
                  disabled={webauthnBusy}
                  data-testid="webauthn-login-btn"
                  className="w-full h-9 px-4 rounded-lg border text-xs font-semibold flex items-center justify-center gap-2 cursor-pointer transition-colors hover:opacity-90 disabled:opacity-50"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-strong)',
                    color: 'var(--text-primary)',
                  }}
                >
                  {webauthnBusy ? (
                    <Loader2 className="w-4 h-4 animate-spin" />
                  ) : (
                    <Fingerprint className="w-4 h-4" style={{ color: 'var(--accent-primary)' }} />
                  )}
                  <span>YubiKey / パスキーでログイン</span>
                </button>
              </div>
            )}
          </div>

          {/* Architectural Footer */}
          <div
            className="px-6 py-3 border-t flex items-center justify-between text-[10.5px] font-mono-ide"
            style={{
              backgroundColor: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            <span>Argon2id · AES-256-GCM · FIDO2</span>
            <span>PostgreSQL + PGroonga</span>
          </div>
        </div>
      </div>
    </div>
  );
}
