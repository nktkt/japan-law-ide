# Security Policy

## Reporting a Vulnerability

If you discover a security vulnerability in **Japan Law IDE Viewer**, please report it responsibly rather than opening a public issue:

1. Use **GitHub Private Vulnerability Reporting** (`Security` → `Advisories` → `Report a vulnerability`) on this repository.
2. Include a clear description of the issue, reproduction steps or proof-of-concept, affected endpoint/component, and potential impact.

We aim to acknowledge reports promptly and coordinate a fix prior to public disclosure.

## Security Design & Deployment Recommendations

Japan Law IDE Viewer is designed primarily for **local loopback (`127.0.0.1`)** research use with defense-in-depth protections built in:

- **Authentication & 2FA**: First-time setup key (`LAWIDE-...`, loopback-only by default), Argon2id password hashing, `HttpOnly; SameSite=Strict` session cookies, RFC 6238 TOTP 2FA with same-window replay prevention and one-time backup codes, WebAuthn/FIDO2 (YubiKey / Passkey), step-up re-authentication for sensitive actions, and per-account rate limiting (`429`).
- **Encryption at Rest**: Stored AI provider API keys and TOTP secrets are encrypted using AES-256-GCM via `LAWIDE_MASTER_KEY` or a `0600`-permission local key file (`backend-rs/.lawide-master.key`, excluded from git).
- **Network & Browser Protections**: `Host` header allowlist (DNS rebinding protection), `Sec-Fetch-Site` / `Origin` CSRF validation, strict same-origin CSP (`default-src 'self'`), self-hosted fonts (`@fontsource`), SSRF/metadata IP blocking (including post-DNS resolution) with redirects disabled, and strict response buffer/SSE stream limits.
- **Database & LAN Exposure**: If exposing the app beyond `127.0.0.1`, always place it behind a TLS-terminating reverse proxy, configure `LAWIDE_ALLOWED_HOSTS`, `LAWIDE_ALLOWED_ORIGINS`, `LAWIDE_TRUST_PROXY=1`, a strong `POSTGRES_PASSWORD`, and an explicit `LAWIDE_MASTER_KEY`.
