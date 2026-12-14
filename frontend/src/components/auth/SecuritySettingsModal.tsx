import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  Check,
  Copy,
  Download,
  Fingerprint,
  KeyRound,
  Loader2,
  LogOut,
  Pencil,
  Plus,
  RefreshCw,
  Shield,
  ShieldCheck,
  ShieldOff,
  Smartphone,
  Trash2,
  Usb,
  User,
  X,
} from 'lucide-react';
import { api } from '../../api/client';
import type {
  AuthIssueKeyResponse,
  AuthUserInfo,
  TotpSetupResponse,
  WebAuthnCredentialInfo,
} from '../../types/api';
import {
  formatWebAuthnError,
  isWebAuthnSupported,
  prepareCreationOptions,
  serializeRegistrationCredential,
} from '../../utils/webauthn';
import { LawIdeLogo } from '../ide/LawIdeLogo';

interface SecuritySettingsModalProps {
  open: boolean;
  user: AuthUserInfo | null;
  authEnabled: boolean;
  isInitialSetupPrompt?: boolean;
  initialTab?: SecurityTab;
  onClose: () => void;
  onUserUpdated: (user: AuthUserInfo) => void;
  onLogout: () => Promise<void>;
}

export type SecurityTab = 'account' | 'totp' | 'webauthn';

function downloadTextFile(filename: string, content: string) {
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

async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // fallback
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

function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return '未使用';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 16);
  return d.toLocaleString('ja-JP', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });
}

export function SecuritySettingsModal({
  open,
  user,
  authEnabled,
  isInitialSetupPrompt = false,
  initialTab = 'account',
  onClose,
  onUserUpdated,
  onLogout,
}: SecuritySettingsModalProps) {
  const [activeTab, setActiveTab] = useState<SecurityTab>(initialTab);

  // Account Tab state
  const [username, setUsername] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [currentPassword, setCurrentPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [profileSaving, setProfileSaving] = useState(false);
  const [profileMessage, setProfileMessage] = useState<string | null>(null);
  const [profileError, setProfileError] = useState<string | null>(null);

  // Recovery key regeneration (with step-up re-authentication when password is set)
  const [regenBusy, setRegenBusy] = useState(false);
  const [regenKey, setRegenKey] = useState<AuthIssueKeyResponse | null>(null);
  const [regenPassword, setRegenPassword] = useState('');
  const [copiedRegen, setCopiedRegen] = useState(false);

  // TOTP 2FA Tab state
  const [totpSetup, setTotpSetup] = useState<TotpSetupResponse | null>(null);
  const [totpBusy, setTotpBusy] = useState(false);
  const [totpConfirmCode, setTotpConfirmCode] = useState('');
  const [totpDisablePassword, setTotpDisablePassword] = useState('');
  const [totpDisableCode, setTotpDisableCode] = useState('');
  const [showDisableTotp, setShowDisableTotp] = useState(false);
  const [totpMessage, setTotpMessage] = useState<string | null>(null);
  const [totpError, setTotpError] = useState<string | null>(null);
  const [copiedSecret, setCopiedSecret] = useState(false);
  const [copiedBackup, setCopiedBackup] = useState(false);

  // WebAuthn Tab state
  const [credentials, setCredentials] = useState<WebAuthnCredentialInfo[]>([]);
  const [credsLoading, setCredsLoading] = useState(false);
  const [newKeyLabel, setNewKeyLabel] = useState('YubiKey 5C');
  const [webauthnPassword, setWebauthnPassword] = useState('');
  const [registeringKey, setRegisteringKey] = useState(false);
  const [webauthnMessage, setWebauthnMessage] = useState<string | null>(null);
  const [webauthnError, setWebauthnError] = useState<string | null>(null);
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameText, setRenameText] = useState('');

  // Logout
  const [loggingOut, setLoggingOut] = useState(false);

  // Reset modal state ONLY when `open` transitions from false -> true
  // (NEVER wipe messages/tab/totpSetup when `user` updates after saving profile!)
  const prevOpenRef = useRef(false);
  useEffect(() => {
    const justOpened = open && !prevOpenRef.current;
    prevOpenRef.current = open;
    if (!justOpened) return;

    setActiveTab(initialTab);
    setUsername(user?.username || '');
    setDisplayName(user?.display_name || '管理者');
    setCurrentPassword('');
    setNewPassword('');
    setConfirmPassword('');
    setProfileMessage(null);
    setProfileError(null);
    setRegenKey(null);
    setRegenPassword('');
    setTotpSetup(null);
    setTotpConfirmCode('');
    setTotpMessage(null);
    setTotpError(null);
    setShowDisableTotp(false);
    setWebauthnPassword('');
    setWebauthnMessage(null);
    setWebauthnError(null);
  }, [open, initialTab, user]);

  const loadCredentials = useCallback(async () => {
    if (!authEnabled) return;
    setCredsLoading(true);
    try {
      const list = await api.listWebAuthnCredentials();
      setCredentials(list);
    } catch {
      // ignore if unauthenticated
    } finally {
      setCredsLoading(false);
    }
  }, [authEnabled]);

  useEffect(() => {
    if (open && activeTab === 'webauthn') {
      loadCredentials();
    }
  }, [open, activeTab, loadCredentials]);

  // ESC closes modal
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  if (!open) return null;

  const handleSaveProfile = async (e: React.FormEvent) => {
    e.preventDefault();
    setProfileError(null);
    setProfileMessage(null);

    if (newPassword && newPassword.length < 8) {
      setProfileError('新しいパスワードは 8 文字以上で入力してください');
      return;
    }
    if (newPassword && newPassword !== confirmPassword) {
      setProfileError('確認用パスワードが一致しません');
      return;
    }

    setProfileSaving(true);
    try {
      const updated = await api.updateAuthProfile({
        username: username.trim() || undefined,
        display_name: displayName.trim() || undefined,
        current_password: currentPassword || undefined,
        new_password: newPassword || undefined,
      });
      onUserUpdated(updated);
      setCurrentPassword('');
      setNewPassword('');
      setConfirmPassword('');
      setProfileMessage('アカウント設定を保存しました');
    } catch (err) {
      setProfileError(err instanceof Error ? err.message : 'アカウント設定の保存に失敗しました');
    } finally {
      setProfileSaving(false);
    }
  };

  const handleRegenerateRecoveryKey = async () => {
    if (user?.has_password && !regenPassword) {
      setProfileError('本人確認のため、現在のパスワードを入力してください');
      return;
    }
    setRegenBusy(true);
    setProfileError(null);
    try {
      const res = await api.regenerateRecoveryKey(
        user?.has_password ? { current_password: regenPassword } : {}
      );
      setRegenKey(res);
      setRegenPassword('');
      setCopiedRegen(false);
    } catch (err) {
      setProfileError(err instanceof Error ? err.message : 'リカバリーキーの再発行に失敗しました');
    } finally {
      setRegenBusy(false);
    }
  };

  const handleStartTotpSetup = async () => {
    setTotpBusy(true);
    setTotpError(null);
    setTotpMessage(null);
    try {
      const res = await api.setupTotp();
      setTotpSetup(res);
      setTotpConfirmCode('');
    } catch (err) {
      setTotpError(err instanceof Error ? err.message : '2段階認証の準備に失敗しました');
    } finally {
      setTotpBusy(false);
    }
  };

  const handleEnableTotp = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!totpConfirmCode.trim() || totpBusy) return;
    setTotpBusy(true);
    setTotpError(null);
    try {
      const res = await api.enableTotp({ code: totpConfirmCode.trim() });
      const refreshed = await api.getAuthMe();
      onUserUpdated(refreshed);
      setTotpSetup(null);
      setTotpConfirmCode('');
      setTotpMessage(res.message || '2段階認証 (TOTP) を有効化しました');
    } catch (err) {
      setTotpError(err instanceof Error ? err.message : '認証コードの確認に失敗しました');
    } finally {
      setTotpBusy(false);
    }
  };

  const handleDisableTotp = async (e: React.FormEvent) => {
    e.preventDefault();
    if (totpBusy) return;
    setTotpBusy(true);
    setTotpError(null);
    try {
      const res = await api.disableTotp({
        password: totpDisablePassword || undefined,
        code: totpDisableCode.trim() || undefined,
      });
      const refreshed = await api.getAuthMe();
      onUserUpdated(refreshed);
      setShowDisableTotp(false);
      setTotpDisablePassword('');
      setTotpDisableCode('');
      setTotpMessage(res.message || '2段階認証 (TOTP) を無効化しました');
    } catch (err) {
      setTotpError(err instanceof Error ? err.message : '2段階認証の無効化に失敗しました');
    } finally {
      setTotpBusy(false);
    }
  };

  const handleRegisterWebAuthn = async () => {
    setWebauthnError(null);
    setWebauthnMessage(null);
    if (!isWebAuthnSupported()) {
      setWebauthnError(
        'お使いのブラウザでは WebAuthn (YubiKey / パスキー) が利用できません。localhost または HTTPS 環境の対応ブラウザをご利用ください。'
      );
      return;
    }
    if (user?.has_password && !webauthnPassword) {
      setWebauthnError('本人確認のため、現在のパスワードを入力してください');
      return;
    }
    setRegisteringKey(true);
    try {
      const label = newKeyLabel.trim() || 'セキュリティキー';
      const startRes = await api.startWebAuthnRegister({
        label,
        current_password: user?.has_password ? webauthnPassword : undefined,
      });
      setWebauthnPassword('');
      const creationOptions = prepareCreationOptions(startRes.public_key);
      const cred = (await navigator.credentials.create({
        publicKey: creationOptions,
      })) as PublicKeyCredential | null;

      if (!cred) {
        setWebauthnError('セキュリティキーの登録がキャンセルされました');
        return;
      }

      const serialized = serializeRegistrationCredential(cred);
      await api.finishWebAuthnRegister({
        challenge_id: startRes.challenge_id,
        label,
        credential: serialized,
      });

      setWebauthnMessage(`「${label}」を登録しました`);
      setNewKeyLabel('');
      await loadCredentials();
      try {
        const refreshed = await api.getAuthMe();
        onUserUpdated(refreshed);
      } catch {
        // ignore
      }
    } catch (err) {
      setWebauthnError(formatWebAuthnError(err));
    } finally {
      setRegisteringKey(false);
    }
  };

  const handleRenameCredential = async (id: string) => {
    if (!renameText.trim()) return;
    try {
      const updated = await api.renameWebAuthnCredential(id, { label: renameText.trim() });
      setCredentials((prev) => prev.map((c) => (c.id === id ? updated : c)));
      setRenamingId(null);
    } catch (err) {
      setWebauthnError(err instanceof Error ? err.message : '名前の変更に失敗しました');
    }
  };

  const handleDeleteCredential = async (id: string) => {
    try {
      await api.deleteWebAuthnCredential(id);
      setCredentials((prev) => prev.filter((c) => c.id !== id));
      try {
        const refreshed = await api.getAuthMe();
        onUserUpdated(refreshed);
      } catch {
        // ignore
      }
    } catch (err) {
      setWebauthnError(err instanceof Error ? err.message : '削除に失敗しました');
    }
  };

  const handleLogoutClick = async () => {
    setLoggingOut(true);
    try {
      await onLogout();
    } finally {
      setLoggingOut(false);
    }
  };

  const qrDataUri = totpSetup?.qr_svg
    ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(totpSetup.qr_svg)}`
    : '';

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
      style={{ backgroundColor: 'rgba(1, 4, 9, 0.64)', backdropFilter: 'blur(3px)' }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      data-testid="security-settings-modal"
    >
      <div
        className="w-full max-w-[640px] max-h-[88vh] rounded-xl border flex flex-col overflow-hidden"
        style={{
          backgroundColor: 'var(--bg-surface)',
          borderColor: 'var(--border-default)',
          boxShadow: 'var(--shadow-modal)',
        }}
      >
        {/* Modal Header */}
        <div
          className="px-5 py-3.5 border-b flex items-center justify-between gap-3 shrink-0"
          style={{
            backgroundColor: 'var(--bg-elevated)',
            borderColor: 'var(--border-default)',
          }}
        >
          <div className="flex items-center gap-3 min-w-0">
            <div
              className="w-8 h-8 rounded-lg overflow-hidden border shrink-0"
              style={{ borderColor: 'var(--border-default)' }}
            >
              <LawIdeLogo className="w-full h-full block" />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <h2 className="text-sm font-bold tracking-tight truncate">
                  {isInitialSetupPrompt
                    ? 'アカウント初期設定・セキュリティ保護'
                    : 'アカウント ＆ セキュリティ設定'}
                </h2>
                {user?.totp_enabled && (
                  <span
                    className="px-1.5 py-0.5 rounded text-[10px] font-mono-ide font-semibold shrink-0"
                    style={{
                      backgroundColor: 'var(--diff-add-bg)',
                      color: 'var(--diff-add-text)',
                    }}
                  >
                    2FA 有効
                  </span>
                )}
              </div>
              <p className="text-[11px] truncate" style={{ color: 'var(--text-muted)' }}>
                {user
                  ? `${user.display_name}${user.username ? ` (@${user.username})` : '（ユーザー名未設定）'}`
                  : '認証モード無効（開発モード）'}
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-md cursor-pointer hover:opacity-80"
            style={{ color: 'var(--text-muted)' }}
            title="閉じる"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Initial Setup Welcome Banner */}
        {isInitialSetupPrompt && (
          <div
            className="px-5 py-2.5 border-b flex items-center justify-between gap-3 text-xs shrink-0"
            style={{
              backgroundColor: 'var(--accent-ref-bg)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--accent-ref)',
            }}
          >
            <span className="leading-relaxed">
              初回ログイン完了！ユーザー名・パスワードや 2FA・YubiKey を今すぐ設定できます（「あとで設定する」で IDE をすぐ開くこともできます）。
            </span>
          </div>
        )}

        {/* Navigation Tabs */}
        <div
          className="px-5 pt-2.5 border-b flex items-center gap-1 shrink-0"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          {(
            [
              { id: 'account', label: 'アカウント', icon: User },
              { id: 'totp', label: '2段階認証 (TOTP)', icon: Smartphone },
              { id: 'webauthn', label: 'YubiKey / パスキー', icon: Fingerprint },
            ] as const
          ).map((tab) => {
            const Icon = tab.icon;
            const active = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                onClick={() => setActiveTab(tab.id)}
                data-testid={`security-tab-${tab.id}`}
                className="px-3 py-2 text-xs font-semibold flex items-center gap-1.5 border-b-2 transition-colors cursor-pointer whitespace-nowrap"
                style={{
                  borderColor: active ? 'var(--accent-primary)' : 'transparent',
                  color: active ? 'var(--text-primary)' : 'var(--text-muted)',
                }}
              >
                <Icon className="w-3.5 h-3.5" />
                <span>{tab.label}</span>
                {tab.id === 'totp' && (
                  <span
                    className="w-1.5 h-1.5 rounded-full"
                    style={{
                      backgroundColor: user?.totp_enabled
                        ? 'var(--diff-add-text)'
                        : 'var(--border-strong)',
                    }}
                  />
                )}
                {tab.id === 'webauthn' && (user?.webauthn_count ?? 0) > 0 && (
                  <span
                    className="font-mono-ide text-[10px] px-1 rounded"
                    style={{
                      backgroundColor: 'var(--bg-hover)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    {user?.webauthn_count}
                  </span>
                )}
              </button>
            );
          })}
        </div>

        {/* Scrollable Tab Content */}
        <div className="flex-1 overflow-y-auto p-5 space-y-5">
          {!authEnabled && (
            <div
              className="p-3 rounded-lg border text-xs"
              style={{
                backgroundColor: 'var(--note-amber-bg)',
                borderColor: 'var(--note-amber-border)',
                color: 'var(--note-amber)',
              }}
            >
              現在 `LAWIDE_DISABLE_AUTH=1` により認証が無効化されています。認証機能を使うには環境変数を外してサーバーを起動してください。
            </div>
          )}

          {/* TAB 1: ACCOUNT & PASSWORD & RECOVERY KEY */}
          {activeTab === 'account' && (
            <div className="space-y-5">
              <form onSubmit={handleSaveProfile} className="space-y-3.5">
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div className="space-y-1">
                    <label className="block text-[11px] font-medium" style={{ color: 'var(--text-secondary)' }}>
                      ユーザー名（半角英数字・_・-・.）
                    </label>
                    <input
                      type="text"
                      value={username}
                      onChange={(e) => setUsername(e.target.value)}
                      placeholder="例: admin"
                      data-testid="profile-username-input"
                      className="w-full h-8 px-2.5 rounded-md border text-xs font-mono-ide outline-none"
                      style={{
                        backgroundColor: 'var(--bg-input)',
                        borderColor: 'var(--border-default)',
                        color: 'var(--text-primary)',
                      }}
                    />
                  </div>
                  <div className="space-y-1">
                    <label className="block text-[11px] font-medium" style={{ color: 'var(--text-secondary)' }}>
                      表示名
                    </label>
                    <input
                      type="text"
                      value={displayName}
                      onChange={(e) => setDisplayName(e.target.value)}
                      placeholder="管理者"
                      className="w-full h-8 px-2.5 rounded-md border text-xs outline-none"
                      style={{
                        backgroundColor: 'var(--bg-input)',
                        borderColor: 'var(--border-default)',
                        color: 'var(--text-primary)',
                      }}
                    />
                  </div>
                </div>

                <div
                  className="p-3.5 rounded-lg border space-y-3"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="text-xs font-semibold flex items-center justify-between">
                    <span>パスワード設定（8文字以上・Argon2id 暗号化）</span>
                    <span
                      className="text-[10.5px] font-mono-ide"
                      style={{
                        color: user?.has_password ? 'var(--diff-add-text)' : 'var(--note-amber)',
                      }}
                    >
                      {user?.has_password ? '設定済み' : '未設定'}
                    </span>
                  </div>

                  {user?.has_password && (
                    <div className="space-y-1">
                      <label className="block text-[11px]" style={{ color: 'var(--text-muted)' }}>
                        現在のパスワード（変更時のみ入力）
                      </label>
                      <input
                        type="password"
                        value={currentPassword}
                        onChange={(e) => setCurrentPassword(e.target.value)}
                        autoComplete="current-password"
                        className="w-full h-8 px-2.5 rounded-md border text-xs outline-none"
                        style={{
                          backgroundColor: 'var(--bg-input)',
                          borderColor: 'var(--border-default)',
                          color: 'var(--text-primary)',
                        }}
                      />
                    </div>
                  )}

                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    <div className="space-y-1">
                      <label className="block text-[11px]" style={{ color: 'var(--text-muted)' }}>
                        新しいパスワード
                      </label>
                      <input
                        type="password"
                        value={newPassword}
                        onChange={(e) => setNewPassword(e.target.value)}
                        placeholder="8文字以上"
                        autoComplete="new-password"
                        data-testid="profile-new-password-input"
                        className="w-full h-8 px-2.5 rounded-md border text-xs outline-none"
                        style={{
                          backgroundColor: 'var(--bg-input)',
                          borderColor: 'var(--border-default)',
                          color: 'var(--text-primary)',
                        }}
                      />
                    </div>
                    <div className="space-y-1">
                      <label className="block text-[11px]" style={{ color: 'var(--text-muted)' }}>
                        パスワード確認
                      </label>
                      <input
                        type="password"
                        value={confirmPassword}
                        onChange={(e) => setConfirmPassword(e.target.value)}
                        placeholder="もう一度入力"
                        autoComplete="new-password"
                        className="w-full h-8 px-2.5 rounded-md border text-xs outline-none"
                        style={{
                          backgroundColor: 'var(--bg-input)',
                          borderColor: 'var(--border-default)',
                          color: 'var(--text-primary)',
                        }}
                      />
                    </div>
                  </div>
                </div>

                {profileError && (
                  <div className="text-xs flex items-center gap-1.5" style={{ color: 'var(--diff-del-text)' }}>
                    <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                    <span>{profileError}</span>
                  </div>
                )}
                {profileMessage && (
                  <div className="text-xs flex items-center gap-1.5" style={{ color: 'var(--diff-add-text)' }}>
                    <Check className="w-3.5 h-3.5 shrink-0" />
                    <span>{profileMessage}</span>
                  </div>
                )}

                <div className="flex justify-end">
                  <button
                    type="submit"
                    disabled={profileSaving || !authEnabled}
                    data-testid="profile-save-btn"
                    className="h-8 px-4 rounded-md text-xs font-semibold flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
                    style={{
                      backgroundColor: 'var(--accent-primary)',
                      color: '#0d1117',
                    }}
                  >
                    {profileSaving && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                    <span>アカウント設定を保存</span>
                  </button>
                </div>
              </form>

              {/* Recovery Key Section */}
              <div
                className="p-4 rounded-lg border space-y-3"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <div className="text-xs font-semibold flex items-center gap-1.5">
                      <KeyRound className="w-3.5 h-3.5" style={{ color: 'var(--note-amber)' }} />
                      <span>リカバリーキー（緊急ログインキー）</span>
                    </div>
                    <p className="text-[11px] mt-0.5" style={{ color: 'var(--text-muted)' }}>
                      パスワード忘れ時の緊急サインイン用に新しいリカバリーキーを発行できます。
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={handleRegenerateRecoveryKey}
                    disabled={regenBusy || !authEnabled || (!!user?.has_password && !regenPassword)}
                    className="h-7 px-3 rounded-md border text-[11px] font-semibold flex items-center gap-1.5 shrink-0 cursor-pointer disabled:opacity-50"
                    style={{
                      backgroundColor: 'var(--bg-surface)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    {regenBusy ? (
                      <Loader2 className="w-3 h-3 animate-spin" />
                    ) : (
                      <RefreshCw className="w-3 h-3" />
                    )}
                    <span>リカバリーキーを再発行</span>
                  </button>
                </div>

                {user?.has_password && (
                  <input
                    type="password"
                    value={regenPassword}
                    onChange={(e) => setRegenPassword(e.target.value)}
                    placeholder="再発行のための本人確認: 現在のパスワードを入力"
                    autoComplete="current-password"
                    className="w-full h-8 px-2.5 rounded-md border text-xs outline-none"
                    style={{
                      backgroundColor: 'var(--bg-input)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-primary)',
                    }}
                  />
                )}

                {regenKey && (
                  <div className="space-y-2 pt-1">
                    <div
                      className="px-3 py-2 rounded border font-mono-ide text-xs font-bold tracking-wider text-center select-all"
                      style={{
                        backgroundColor: 'var(--bg-elevated)',
                        borderColor: 'var(--note-amber-border)',
                        color: 'var(--note-amber)',
                      }}
                    >
                      {regenKey.setup_key}
                    </div>
                    <div className="flex items-center justify-end gap-2">
                      <button
                        type="button"
                        onClick={async () => {
                          const ok = await copyText(regenKey.setup_key);
                          if (ok) {
                            setCopiedRegen(true);
                            window.setTimeout(() => setCopiedRegen(false), 1800);
                          }
                        }}
                        className="h-7 px-2.5 rounded border text-[11px] flex items-center gap-1 cursor-pointer"
                        style={{
                          backgroundColor: 'var(--bg-surface)',
                          borderColor: 'var(--border-default)',
                          color: copiedRegen ? 'var(--diff-add-text)' : 'var(--text-secondary)',
                        }}
                      >
                        {copiedRegen ? <Check className="w-3 h-3" /> : <Copy className="w-3 h-3" />}
                        <span>{copiedRegen ? 'コピー済' : 'コピー'}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          downloadTextFile(
                            'lawide-recovery-key.txt',
                            `LawIDE リカバリーキー: ${regenKey.setup_key}\n発行日時: ${new Date().toLocaleString('ja-JP')}\n`
                          )
                        }
                        className="h-7 px-2.5 rounded border text-[11px] flex items-center gap-1 cursor-pointer"
                        style={{
                          backgroundColor: 'var(--bg-surface)',
                          borderColor: 'var(--border-default)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        <Download className="w-3 h-3" />
                        <span>.txt 保存</span>
                      </button>
                    </div>
                  </div>
                )}
              </div>
            </div>
          )}

          {/* TAB 2: TOTP 2FA */}
          {activeTab === 'totp' && (
            <div className="space-y-4">
              <div
                className="p-4 rounded-lg border flex items-center justify-between gap-3"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: user?.totp_enabled
                    ? 'color-mix(in srgb, var(--diff-add-text) 45%, transparent)'
                    : 'var(--border-default)',
                }}
              >
                <div className="flex items-center gap-3">
                  {user?.totp_enabled ? (
                    <ShieldCheck className="w-6 h-6 shrink-0" style={{ color: 'var(--diff-add-text)' }} />
                  ) : (
                    <Shield className="w-6 h-6 shrink-0" style={{ color: 'var(--text-muted)' }} />
                  )}
                  <div>
                    <div className="flex items-center gap-2">
                      <span className="text-xs font-bold">2段階認証（認証アプリ / TOTP）</span>
                      <span
                        className="px-1.5 py-0.5 rounded text-[10px] font-semibold"
                        style={{
                          backgroundColor: user?.totp_enabled
                            ? 'var(--diff-add-bg)'
                            : 'var(--bg-hover)',
                          color: user?.totp_enabled
                            ? 'var(--diff-add-text)'
                            : 'var(--text-muted)',
                        }}
                      >
                        {user?.totp_enabled ? '有効' : '未設定'}
                      </span>
                    </div>
                    <p className="text-[11px] mt-0.5" style={{ color: 'var(--text-muted)' }}>
                      Google Authenticator / 1Password / Authy 等の 6桁ワンタイムコードでログインを保護します。
                    </p>
                  </div>
                </div>

                {!user?.totp_enabled && !totpSetup && (
                  <button
                    type="button"
                    onClick={handleStartTotpSetup}
                    disabled={totpBusy || !authEnabled}
                    data-testid="totp-setup-btn"
                    className="h-8 px-3.5 rounded-md text-xs font-semibold flex items-center gap-1.5 shrink-0 cursor-pointer disabled:opacity-50"
                    style={{
                      backgroundColor: 'var(--accent-primary)',
                      color: '#0d1117',
                    }}
                  >
                    {totpBusy && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                    <span>2段階認証を設定</span>
                  </button>
                )}
              </div>

              {totpError && (
                <div className="text-xs flex items-center gap-1.5" style={{ color: 'var(--diff-del-text)' }}>
                  <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                  <span>{totpError}</span>
                </div>
              )}
              {totpMessage && (
                <div className="text-xs flex items-center gap-1.5" style={{ color: 'var(--diff-add-text)' }}>
                  <Check className="w-3.5 h-3.5 shrink-0" />
                  <span>{totpMessage}</span>
                </div>
              )}

              {/* TOTP Setup Flow (QR Code + Base32 Secret + Backup Codes + Confirm 6-digit) */}
              {!user?.totp_enabled && totpSetup && (
                <div
                  className="p-4 rounded-lg border space-y-4"
                  style={{
                    backgroundColor: 'var(--bg-canvas)',
                    borderColor: 'var(--border-default)',
                  }}
                  data-testid="totp-setup-panel"
                >
                  <div className="grid grid-cols-1 sm:grid-cols-[180px_1fr] gap-4 items-start">
                    {/* Crisp White QR Code Box */}
                    <div className="flex flex-col items-center gap-2">
                      <div className="p-2.5 rounded-lg bg-white border border-neutral-200 shadow-xs">
                        <img
                          src={qrDataUri}
                          alt="2段階認証 QRコード"
                          className="w-36 h-36 block"
                          data-testid="totp-qr-img"
                        />
                      </div>
                      <span className="text-[10.5px] text-center" style={{ color: 'var(--text-muted)' }}>
                        認証アプリでスキャン
                      </span>
                    </div>

                    {/* Secret + Confirm Input */}
                    <div className="space-y-3 min-w-0">
                      <div className="space-y-1">
                        <div className="text-[11px] font-medium" style={{ color: 'var(--text-secondary)' }}>
                          手動入力用シークレットキー (Base32)
                        </div>
                        <div className="flex items-center gap-1.5">
                          <code
                            className="flex-1 px-2.5 py-1.5 rounded border font-mono-ide text-[11px] select-all truncate"
                            style={{
                              backgroundColor: 'var(--bg-elevated)',
                              borderColor: 'var(--border-default)',
                              color: 'var(--text-primary)',
                            }}
                          >
                            {totpSetup.secret}
                          </code>
                          <button
                            type="button"
                            onClick={async () => {
                              const ok = await copyText(totpSetup.secret);
                              if (ok) {
                                setCopiedSecret(true);
                                window.setTimeout(() => setCopiedSecret(false), 1800);
                              }
                            }}
                            className="h-7 px-2 rounded border text-[11px] flex items-center gap-1 cursor-pointer shrink-0"
                            style={{
                              backgroundColor: 'var(--bg-surface)',
                              borderColor: 'var(--border-default)',
                              color: copiedSecret ? 'var(--diff-add-text)' : 'var(--text-secondary)',
                            }}
                          >
                            {copiedSecret ? <Check className="w-3 h-3" /> : <Copy className="w-3 h-3" />}
                            <span>{copiedSecret ? '済' : 'コピー'}</span>
                          </button>
                        </div>
                      </div>

                      <form onSubmit={handleEnableTotp} className="space-y-2 pt-1">
                        <label className="block text-[11px] font-medium" style={{ color: 'var(--text-secondary)' }}>
                          認証アプリに表示された6桁コードを入力して有効化
                        </label>
                        <div className="flex items-center gap-2">
                          <input
                            type="text"
                            value={totpConfirmCode}
                            onChange={(e) => setTotpConfirmCode(e.target.value)}
                            placeholder="123456"
                            maxLength={8}
                            autoComplete="one-time-code"
                            className="flex-1 h-8 px-3 rounded-md border font-mono-ide text-sm tracking-widest outline-none"
                            style={{
                              backgroundColor: 'var(--bg-input)',
                              borderColor: 'var(--border-default)',
                              color: 'var(--text-primary)',
                            }}
                          />
                          <button
                            type="submit"
                            disabled={!totpConfirmCode.trim() || totpBusy}
                            className="h-8 px-3.5 rounded-md text-xs font-semibold flex items-center gap-1.5 cursor-pointer disabled:opacity-50 shrink-0"
                            style={{
                              backgroundColor: 'var(--diff-add-text)',
                              color: '#0d1117',
                            }}
                          >
                            {totpBusy && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                            <span>確認して有効化</span>
                          </button>
                        </div>
                      </form>
                    </div>
                  </div>

                  {/* 8 Backup Recovery Codes */}
                  {totpSetup.backup_codes.length > 0 && (
                    <div
                      className="pt-3 border-t space-y-2"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-[11px] font-semibold" style={{ color: 'var(--note-amber)' }}>
                          バックアップコード（8個・各1回限り有効）
                        </span>
                        <div className="flex items-center gap-1.5">
                          <button
                            type="button"
                            onClick={async () => {
                              const ok = await copyText(totpSetup.backup_codes.join('\n'));
                              if (ok) {
                                setCopiedBackup(true);
                                window.setTimeout(() => setCopiedBackup(false), 1800);
                              }
                            }}
                            className="h-6 px-2 rounded border text-[10.5px] flex items-center gap-1 cursor-pointer"
                            style={{
                              backgroundColor: 'var(--bg-surface)',
                              borderColor: 'var(--border-default)',
                              color: copiedBackup ? 'var(--diff-add-text)' : 'var(--text-secondary)',
                            }}
                          >
                            {copiedBackup ? <Check className="w-3 h-3" /> : <Copy className="w-3 h-3" />}
                            <span>{copiedBackup ? 'コピー済' : '一括コピー'}</span>
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              downloadTextFile(
                                'lawide-2fa-backup-codes.txt',
                                `LawIDE 2段階認証バックアップコード\n\n${totpSetup.backup_codes.join('\n')}\n`
                              )
                            }
                            className="h-6 px-2 rounded border text-[10.5px] flex items-center gap-1 cursor-pointer"
                            style={{
                              backgroundColor: 'var(--bg-surface)',
                              borderColor: 'var(--border-default)',
                              color: 'var(--text-secondary)',
                            }}
                          >
                            <Download className="w-3 h-3" />
                            <span>.txt 保存</span>
                          </button>
                        </div>
                      </div>

                      <div className="grid grid-cols-2 sm:grid-cols-4 gap-1.5">
                        {totpSetup.backup_codes.map((code) => (
                          <div
                            key={code}
                            className="px-2 py-1 rounded border font-mono-ide text-[11px] text-center select-all"
                            style={{
                              backgroundColor: 'var(--bg-elevated)',
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-primary)',
                            }}
                          >
                            {code}
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              )}

              {/* Disable TOTP Flow */}
              {user?.totp_enabled && (
                <div className="space-y-3">
                  {!showDisableTotp ? (
                    <button
                      type="button"
                      onClick={() => setShowDisableTotp(true)}
                      className="h-8 px-3 rounded-md border text-xs font-medium flex items-center gap-1.5 cursor-pointer"
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderColor: 'color-mix(in srgb, var(--diff-del-text) 40%, transparent)',
                        color: 'var(--diff-del-text)',
                      }}
                    >
                      <ShieldOff className="w-3.5 h-3.5" />
                      <span>2段階認証を無効化…</span>
                    </button>
                  ) : (
                    <form
                      onSubmit={handleDisableTotp}
                      className="p-4 rounded-lg border space-y-3"
                      style={{
                        backgroundColor: 'var(--bg-canvas)',
                        borderColor: 'color-mix(in srgb, var(--diff-del-text) 40%, transparent)',
                      }}
                    >
                      <div className="text-xs font-semibold" style={{ color: 'var(--diff-del-text)' }}>
                        2段階認証を無効化
                      </div>
                      <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                        確認のため、現在のパスワードまたは6桁の認証コードを入力してください。
                      </p>
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                        <input
                          type="password"
                          value={totpDisablePassword}
                          onChange={(e) => setTotpDisablePassword(e.target.value)}
                          placeholder="現在のパスワード"
                          className="h-8 px-2.5 rounded-md border text-xs outline-none"
                          style={{
                            backgroundColor: 'var(--bg-input)',
                            borderColor: 'var(--border-default)',
                            color: 'var(--text-primary)',
                          }}
                        />
                        <input
                          type="text"
                          value={totpDisableCode}
                          onChange={(e) => setTotpDisableCode(e.target.value)}
                          placeholder="または 6桁 TOTP コード"
                          className="h-8 px-2.5 rounded-md border text-xs font-mono-ide outline-none"
                          style={{
                            backgroundColor: 'var(--bg-input)',
                            borderColor: 'var(--border-default)',
                            color: 'var(--text-primary)',
                          }}
                        />
                      </div>
                      <div className="flex justify-end gap-2">
                        <button
                          type="button"
                          onClick={() => setShowDisableTotp(false)}
                          className="h-7 px-3 rounded border text-xs cursor-pointer"
                          style={{
                            backgroundColor: 'var(--bg-surface)',
                            borderColor: 'var(--border-default)',
                            color: 'var(--text-secondary)',
                          }}
                        >
                          キャンセル
                        </button>
                        <button
                          type="submit"
                          disabled={totpBusy || (!totpDisablePassword && !totpDisableCode.trim())}
                          className="h-7 px-3 rounded text-xs font-semibold cursor-pointer disabled:opacity-50"
                          style={{
                            backgroundColor: 'var(--diff-del-text)',
                            color: '#ffffff',
                          }}
                        >
                          無効化する
                        </button>
                      </div>
                    </form>
                  )}
                </div>
              )}
            </div>
          )}

          {/* TAB 3: YUBIKEY / PASSKEY (WEBAUTHN) */}
          {activeTab === 'webauthn' && (
            <div className="space-y-4">
              {/* Register new security key */}
              <div
                className="p-4 rounded-lg border space-y-3"
                style={{
                  backgroundColor: 'var(--bg-canvas)',
                  borderColor: 'var(--border-default)',
                }}
              >
                <div className="space-y-1">
                  <div className="text-xs font-semibold flex items-center gap-1.5">
                    <Usb className="w-4 h-4" style={{ color: 'var(--accent-primary)' }} />
                    <span>YubiKey / FIDO2 セキュリティキー・パスキーを登録</span>
                  </div>
                  <p className="text-[11px] leading-relaxed" style={{ color: 'var(--text-muted)' }}>
                    YubiKey 5 シリーズ、MacBook Touch ID、iCloud キーチェーン等のハードウェア認証器を登録すると、ワンタッチでログイン・2段階認証ができます。
                  </p>
                </div>

                {user?.has_password && (
                  <input
                    type="password"
                    value={webauthnPassword}
                    onChange={(e) => setWebauthnPassword(e.target.value)}
                    placeholder="登録のための本人確認: 現在のパスワードを入力"
                    autoComplete="current-password"
                    data-testid="webauthn-stepup-password-input"
                    className="w-full h-8 px-2.5 rounded-md border text-xs outline-none"
                    style={{
                      backgroundColor: 'var(--bg-input)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-primary)',
                    }}
                  />
                )}

                <div className="flex items-center gap-2">
                  <input
                    type="text"
                    value={newKeyLabel}
                    onChange={(e) => setNewKeyLabel(e.target.value)}
                    placeholder="キーの名前（例: YubiKey 5C, MacBook Touch ID）"
                    data-testid="webauthn-label-input"
                    className="flex-1 h-8 px-2.5 rounded-md border text-xs outline-none"
                    style={{
                      backgroundColor: 'var(--bg-input)',
                      borderColor: 'var(--border-default)',
                      color: 'var(--text-primary)',
                    }}
                  />
                  <button
                    type="button"
                    onClick={handleRegisterWebAuthn}
                    disabled={registeringKey || !authEnabled || (!!user?.has_password && !webauthnPassword)}
                    data-testid="webauthn-register-btn"
                    className="h-8 px-3.5 rounded-md text-xs font-semibold flex items-center gap-1.5 shrink-0 cursor-pointer disabled:opacity-50"
                    style={{
                      backgroundColor: 'var(--accent-primary)',
                      color: '#0d1117',
                    }}
                  >
                    {registeringKey ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Plus className="w-3.5 h-3.5" />
                    )}
                    <span>セキュリティキーを登録</span>
                  </button>
                </div>

                {webauthnError && (
                  <div
                    className="p-2.5 rounded-md border text-[11px] flex items-start gap-1.5 leading-relaxed"
                    style={{
                      backgroundColor: 'var(--diff-del-bg)',
                      borderColor: 'color-mix(in srgb, var(--diff-del-text) 45%, transparent)',
                      color: 'var(--diff-del-text)',
                    }}
                  >
                    <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                    <span>{webauthnError}</span>
                  </div>
                )}
                {webauthnMessage && (
                  <div
                    className="text-xs flex items-center gap-1.5"
                    style={{ color: 'var(--diff-add-text)' }}
                  >
                    <Check className="w-3.5 h-3.5 shrink-0" />
                    <span>{webauthnMessage}</span>
                  </div>
                )}
              </div>

              {/* Registered Credentials List */}
              <div className="space-y-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-semibold" style={{ color: 'var(--text-secondary)' }}>
                    登録済みセキュリティキー ({credentials.length})
                  </span>
                </div>

                {credsLoading ? (
                  <div className="py-6 flex items-center justify-center gap-2 text-xs" style={{ color: 'var(--text-muted)' }}>
                    <Loader2 className="w-4 h-4 animate-spin" />
                    <span>読み込み中…</span>
                  </div>
                ) : credentials.length === 0 ? (
                  <div
                    className="py-8 px-4 rounded-lg border text-center space-y-1.5"
                    style={{
                      backgroundColor: 'var(--bg-canvas)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    <Fingerprint
                      className="w-6 h-6 mx-auto opacity-45"
                      style={{ color: 'var(--text-muted)' }}
                    />
                    <div className="text-xs font-medium" style={{ color: 'var(--text-secondary)' }}>
                      まだセキュリティキーが登録されていません
                    </div>
                    <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                      上の入力欄に名前を入力して「+ セキュリティキーを登録」を押してください。
                    </p>
                  </div>
                ) : (
                  <div className="space-y-2">
                    {credentials.map((cred) => (
                      <div
                        key={cred.id}
                        className="p-3 rounded-lg border flex items-center justify-between gap-3"
                        style={{
                          backgroundColor: 'var(--bg-canvas)',
                          borderColor: 'var(--border-default)',
                        }}
                      >
                        <div className="flex items-center gap-3 min-w-0 flex-1">
                          <div
                            className="w-8 h-8 rounded-md flex items-center justify-center shrink-0"
                            style={{
                              backgroundColor: 'var(--accent-ref-bg)',
                              color: 'var(--accent-ref)',
                            }}
                          >
                            <Fingerprint className="w-4 h-4" />
                          </div>
                          <div className="min-w-0 flex-1">
                            {renamingId === cred.id ? (
                              <div className="flex items-center gap-1.5">
                                <input
                                  type="text"
                                  value={renameText}
                                  onChange={(e) => setRenameText(e.target.value)}
                                  onKeyDown={(e) => {
                                    if (e.key === 'Enter') handleRenameCredential(cred.id);
                                    if (e.key === 'Escape') setRenamingId(null);
                                  }}
                                  autoFocus
                                  className="h-6 px-2 rounded border text-xs outline-none flex-1 min-w-0"
                                  style={{
                                    backgroundColor: 'var(--bg-input)',
                                    borderColor: 'var(--accent-primary)',
                                    color: 'var(--text-primary)',
                                  }}
                                />
                                <button
                                  type="button"
                                  onClick={() => handleRenameCredential(cred.id)}
                                  className="h-6 px-2 rounded text-[11px] font-semibold cursor-pointer"
                                  style={{
                                    backgroundColor: 'var(--accent-primary)',
                                    color: '#0d1117',
                                  }}
                                >
                                  保存
                                </button>
                              </div>
                            ) : (
                              <div className="flex items-center gap-1.5">
                                <span className="text-xs font-semibold truncate">{cred.label}</span>
                                {cred.transports.map((t) => (
                                  <span
                                    key={t}
                                    className="px-1.5 py-0 rounded font-mono-ide text-[9.5px] uppercase"
                                    style={{
                                      backgroundColor: 'var(--bg-hover)',
                                      color: 'var(--text-muted)',
                                    }}
                                  >
                                    {t}
                                  </span>
                                ))}
                              </div>
                            )}
                            <div
                              className="text-[10.5px] font-mono-ide mt-0.5 flex items-center gap-3 flex-wrap"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              <span>登録: {formatDateTime(cred.created_at)}</span>
                              <span>最終利用: {formatDateTime(cred.last_used_at)}</span>
                            </div>
                          </div>
                        </div>

                        <div className="flex items-center gap-1 shrink-0">
                          <button
                            type="button"
                            onClick={() => {
                              setRenamingId(cred.id);
                              setRenameText(cred.label);
                            }}
                            title="キー名を変更"
                            className="p-1.5 rounded hover:bg-white/10 cursor-pointer"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            <Pencil className="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => handleDeleteCredential(cred.id)}
                            title="このセキュリティキーを削除"
                            className="p-1.5 rounded hover:bg-white/10 cursor-pointer"
                            style={{ color: 'var(--diff-del-text)' }}
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}
        </div>

        {/* Modal Footer */}
        <div
          className="px-5 py-3 border-t flex items-center justify-between gap-3 shrink-0"
          style={{
            backgroundColor: 'var(--bg-elevated)',
            borderColor: 'var(--border-default)',
          }}
        >
          {authEnabled ? (
            <button
              type="button"
              onClick={handleLogoutClick}
              disabled={loggingOut}
              data-testid="security-logout-btn"
              className="h-8 px-3 rounded-md border text-xs font-medium flex items-center gap-1.5 cursor-pointer transition-colors disabled:opacity-50"
              style={{
                backgroundColor: 'var(--bg-canvas)',
                borderColor: 'color-mix(in srgb, var(--diff-del-text) 40%, transparent)',
                color: 'var(--diff-del-text)',
              }}
            >
              {loggingOut ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <LogOut className="w-3.5 h-3.5" />
              )}
              <span>ログアウト</span>
            </button>
          ) : (
            <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
              認証スキップモード
            </span>
          )}

          <button
            type="button"
            onClick={onClose}
            className="h-8 px-4 rounded-md border text-xs font-semibold cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-surface)',
              borderColor: 'var(--border-default)',
              color: 'var(--text-primary)',
            }}
          >
            {isInitialSetupPrompt ? 'あとで設定する' : '閉じる'}
          </button>
        </div>
      </div>
    </div>
  );
}
