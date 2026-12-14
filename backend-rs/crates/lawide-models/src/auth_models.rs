//! Wave 5 Authentication, First-Time Setup Key, TOTP 2FA, and WebAuthn (YubiKey / Passkey) DTOs.
//!
//! Matches the REST contract under `/api/auth/*` and `frontend/src/types/api.ts` 1:1.

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------------------------------------------------------------------------
// User & Setup Status
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthUserInfo {
    pub id: String,
    #[serde(default)]
    pub username: Option<String>,
    pub display_name: String,
    pub role: String,
    #[serde(default)]
    pub has_password: bool,
    #[serde(default)]
    pub totp_enabled: bool,
    #[serde(default)]
    pub webauthn_count: i64,
    #[serde(default)]
    pub setup_completed: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthSetupStatusResponse {
    pub needs_setup: bool,
    pub has_issued_key: bool,
    pub auth_enabled: bool,
    pub authenticated: bool,
    #[serde(default)]
    pub user: Option<AuthUserInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthIssueKeyResponse {
    pub setup_key: String,
    pub key_hint: String,
    pub message: String,
}

// ---------------------------------------------------------------------------
// Login, Setup Login, 2FA Verification & Profile Update
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthSetupLoginRequest {
    pub setup_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthLoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthLoginResponse {
    pub authenticated: bool,
    #[serde(default)]
    pub requires_2fa: bool,
    #[serde(default)]
    pub pending_token: Option<String>,
    #[serde(default)]
    pub methods: Vec<String>,
    #[serde(default)]
    pub user: Option<AuthUserInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthVerify2faRequest {
    pub pending_token: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthProfileUpdateRequest {
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub current_password: Option<String>,
    #[serde(default)]
    pub new_password: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthStepUpRequest {
    #[serde(default)]
    pub current_password: Option<String>,
    #[serde(default)]
    pub totp_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthStatusMessageResponse {
    pub ok: bool,
    #[serde(default)]
    pub message: String,
}

// ---------------------------------------------------------------------------
// TOTP 2-Factor Authentication
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TotpSetupResponse {
    pub secret: String,
    pub otpauth_uri: String,
    pub qr_svg: String,
    #[serde(default)]
    pub backup_codes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TotpConfirmRequest {
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TotpDisableRequest {
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
}

// ---------------------------------------------------------------------------
// WebAuthn / FIDO2 (YubiKey / Passkey)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WebAuthnCredentialInfo {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub transports: Vec<String>,
    pub created_at: String,
    #[serde(default)]
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WebAuthnCredentialsResponse {
    #[serde(default)]
    pub credentials: Vec<WebAuthnCredentialInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WebAuthnStartRequest {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub pending_token: Option<String>,
    #[serde(default)]
    pub current_password: Option<String>,
    #[serde(default)]
    pub totp_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WebAuthnStartResponse {
    pub challenge_id: String,
    pub public_key: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WebAuthnFinishRequest {
    pub challenge_id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub pending_token: Option<String>,
    pub credential: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WebAuthnRenameRequest {
    pub label: String,
}
