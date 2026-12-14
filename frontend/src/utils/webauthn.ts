// Clean Base64URL & WebAuthn (YubiKey / FIDO2 / Passkey) browser helpers

export function isWebAuthnSupported(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof window.PublicKeyCredential !== 'undefined' &&
    typeof navigator !== 'undefined' &&
    Boolean(navigator.credentials)
  );
}

export function base64UrlToBuffer(value: string): ArrayBuffer {
  const padded = value.replace(/-/g, '+').replace(/_/g, '/');
  const padLen = (4 - (padded.length % 4)) % 4;
  const base64 = padded + '='.repeat(padLen);
  const binary = window.atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes.buffer;
}

export function bufferToBase64Url(buffer: ArrayBuffer | Uint8Array): string {
  const bytes = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
  let binary = '';
  for (let i = 0; i < bytes.byteLength; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return window
    .btoa(binary)
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');
}

/**
 * Normalizes `webauthn-rs` CreationChallengeResponse (`{ publicKey: { ... } }` or unwrapped)
 * into browser-ready `PublicKeyCredentialCreationOptions`.
 */
export function prepareCreationOptions(
  rawOptions: Record<string, unknown>
): PublicKeyCredentialCreationOptions {
  const pk = (
    rawOptions.publicKey && typeof rawOptions.publicKey === 'object'
      ? rawOptions.publicKey
      : rawOptions
  ) as Record<string, unknown>;

  const user = (pk.user || {}) as Record<string, unknown>;
  const excludeCredentials = Array.isArray(pk.excludeCredentials)
    ? (pk.excludeCredentials as Array<Record<string, unknown>>).map((cred) => ({
        ...cred,
        id:
          typeof cred.id === 'string'
            ? base64UrlToBuffer(cred.id)
            : (cred.id as BufferSource),
      }))
    : undefined;

  return {
    ...(pk as unknown as PublicKeyCredentialCreationOptions),
    challenge:
      typeof pk.challenge === 'string'
        ? base64UrlToBuffer(pk.challenge)
        : (pk.challenge as BufferSource),
    user: {
      ...(user as unknown as PublicKeyCredentialUserEntity),
      id:
        typeof user.id === 'string'
          ? base64UrlToBuffer(user.id)
          : (user.id as BufferSource),
    },
    ...(excludeCredentials ? { excludeCredentials } : {}),
  } as PublicKeyCredentialCreationOptions;
}

export function serializeRegistrationCredential(
  cred: PublicKeyCredential
): Record<string, unknown> {
  const response = cred.response as AuthenticatorAttestationResponse;
  const transports =
    typeof response.getTransports === 'function' ? response.getTransports() : undefined;

  return {
    id: cred.id,
    rawId: bufferToBase64Url(cred.rawId),
    type: cred.type,
    authenticatorAttachment:
      (cred as unknown as { authenticatorAttachment?: string | null }).authenticatorAttachment ??
      undefined,
    response: {
      attestationObject: bufferToBase64Url(response.attestationObject),
      clientDataJSON: bufferToBase64Url(response.clientDataJSON),
      ...(transports && transports.length > 0 ? { transports } : {}),
    },
    extensions:
      typeof cred.getClientExtensionResults === 'function'
        ? cred.getClientExtensionResults()
        : {},
  };
}

/**
 * Normalizes `webauthn-rs` RequestChallengeResponse (`{ publicKey: { ... } }` or unwrapped)
 * into browser-ready `PublicKeyCredentialRequestOptions`.
 */
export function prepareRequestOptions(
  rawOptions: Record<string, unknown>
): PublicKeyCredentialRequestOptions {
  const pk = (
    rawOptions.publicKey && typeof rawOptions.publicKey === 'object'
      ? rawOptions.publicKey
      : rawOptions
  ) as Record<string, unknown>;

  const allowCredentials = Array.isArray(pk.allowCredentials)
    ? (pk.allowCredentials as Array<Record<string, unknown>>).map((cred) => ({
        ...cred,
        id:
          typeof cred.id === 'string'
            ? base64UrlToBuffer(cred.id)
            : (cred.id as BufferSource),
      }))
    : undefined;

  return {
    ...(pk as unknown as PublicKeyCredentialRequestOptions),
    challenge:
      typeof pk.challenge === 'string'
        ? base64UrlToBuffer(pk.challenge)
        : (pk.challenge as BufferSource),
    ...(allowCredentials ? { allowCredentials } : {}),
  } as PublicKeyCredentialRequestOptions;
}

export function serializeAuthenticationCredential(
  cred: PublicKeyCredential
): Record<string, unknown> {
  const response = cred.response as AuthenticatorAssertionResponse;
  return {
    id: cred.id,
    rawId: bufferToBase64Url(cred.rawId),
    type: cred.type,
    authenticatorAttachment:
      (cred as unknown as { authenticatorAttachment?: string | null }).authenticatorAttachment ??
      undefined,
    response: {
      authenticatorData: bufferToBase64Url(response.authenticatorData),
      clientDataJSON: bufferToBase64Url(response.clientDataJSON),
      signature: bufferToBase64Url(response.signature),
      userHandle: response.userHandle ? bufferToBase64Url(response.userHandle) : null,
    },
    extensions:
      typeof cred.getClientExtensionResults === 'function'
        ? cred.getClientExtensionResults()
        : {},
  };
}

export function formatWebAuthnError(err: unknown): string {
  if (err instanceof DOMException) {
    if (err.name === 'NotAllowedError') {
      return 'セキュリティキーの認証がキャンセルされたか、タイムアウトしました。YubiKey を挿入してタッチするか、パスキー認証を完了してください。';
    }
    if (err.name === 'InvalidStateError') {
      return 'このセキュリティキーはすでに登録されています。';
    }
    if (err.name === 'SecurityError') {
      return '現在のオリジン（HTTPS または localhost）では WebAuthn を利用できません。http://localhost:8000 または HTTPS でアクセスしてください。';
    }
    if (err.name === 'NotSupportedError') {
      return 'お使いのブラウザまたはデバイスはこのセキュリティキー形式に対応していません。';
    }
  }
  if (err instanceof Error) return err.message;
  return 'WebAuthn 処理中にエラーが発生しました';
}
