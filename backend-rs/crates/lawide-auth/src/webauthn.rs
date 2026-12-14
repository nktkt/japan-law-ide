//! YubiKey / FIDO2 / Passkey WebAuthn registration, authentication, and credential management.

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64_URL;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use lawide_models::{
    AppError, AppResult, AuthLoginResponse, AuthStatusMessageResponse, WebAuthnCredentialInfo,
    WebAuthnCredentialsResponse, WebAuthnStartResponse,
};
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{FromRow, PgPool, Row};
use url::Url;
use uuid::Uuid;
use webauthn_rs::prelude::{
    CredentialID, Passkey, PasskeyAuthentication, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Webauthn, WebauthnBuilder,
};

use crate::crypto::sha256_hex;
use crate::service::{
    create_session, delete_pending_2fa, fetch_user_by_id, resolve_pending_2fa, UserRow,
};

pub const WEBAUTHN_CHALLENGE_TTL_MINUTES: i64 = 5;
const RP_NAME: &str = "Japan Law IDE Viewer";

#[derive(Debug, Clone)]
struct CredentialRow {
    id: String,
    user_id: String,
    #[allow(dead_code)]
    credential_id: String,
    label: String,
    passkey_json: Value,
    transports: Vec<String>,
    created_at: DateTime<Utc>,
    last_used_at: Option<DateTime<Utc>>,
}

impl<'r> FromRow<'r, PgRow> for CredentialRow {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            user_id: row.try_get("user_id")?,
            credential_id: row.try_get("credential_id")?,
            label: row.try_get("label")?,
            passkey_json: row.try_get("passkey_json")?,
            transports: row.try_get("transports")?,
            created_at: row.try_get("created_at")?,
            last_used_at: row.try_get("last_used_at")?,
        })
    }
}

#[derive(Debug, Clone)]
struct ChallengeRow {
    #[allow(dead_code)]
    id: String,
    user_id: Option<String>,
    state_json: Value,
}

impl<'r> FromRow<'r, PgRow> for ChallengeRow {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            user_id: row.try_get("user_id")?,
            state_json: row.try_get("state_json")?,
        })
    }
}

fn cred_row_to_info(row: CredentialRow) -> WebAuthnCredentialInfo {
    WebAuthnCredentialInfo {
        id: row.id,
        label: row.label,
        transports: row.transports,
        created_at: row.created_at.to_rfc3339(),
        last_used_at: row.last_used_at.map(|dt| dt.to_rfc3339()),
    }
}

/// Derive a stable `Uuid` for WebAuthn `user_unique_id` from `users.id`.
fn user_id_to_uuid(user_id: &str) -> Uuid {
    if let Ok(parsed) = Uuid::parse_str(user_id) {
        return parsed;
    }
    let hex_hash = sha256_hex(&format!("lawide-webauthn-user:{user_id}"));
    let mut bytes = [0u8; 16];
    if let Ok(decoded) = hex::decode(&hex_hash[..32]) {
        bytes.copy_from_slice(&decoded[..16]);
    }
    // RFC 4122 version 4 / variant bits.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

/// Normalize a candidate origin string into `scheme://host[:port]`.
fn normalize_origin_url(raw: &str) -> Option<Url> {
    let parsed = Url::parse(raw.trim()).ok()?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed.host_str()?;
    let origin_str = match parsed.port() {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    };
    Url::parse(&origin_str).ok()
}

/// Dynamically instantiate a `Webauthn` instance from HTTP `Origin` / `Host` / `X-Forwarded-Proto`
/// headers so `localhost`, `127.0.0.1` (ports 8000/5173/8016), and real HTTPS domains all work cleanly.
pub fn build_webauthn(
    origin_header: Option<&str>,
    host_header: Option<&str>,
    forwarded_proto: Option<&str>,
) -> AppResult<Webauthn> {
    let origin_url = origin_header
        .and_then(normalize_origin_url)
        .or_else(|| {
            let host = host_header?.trim();
            if host.is_empty() {
                return None;
            }
            let scheme = match forwarded_proto.map(str::trim) {
                Some("https") => "https",
                _ => "http",
            };
            normalize_origin_url(&format!("{scheme}://{host}"))
        })
        .unwrap_or_else(|| Url::parse("http://localhost:8000").expect("static fallback URL"));

    if let Some(domain) = origin_url.domain() {
        let mut builder = WebauthnBuilder::new(domain, &origin_url)
            .map_err(|e| AppError::internal(format!("Invalid WebAuthn RP configuration: {e}")))?
            .rp_name(RP_NAME);
        if domain.eq_ignore_ascii_case("localhost") {
            builder = builder.allow_any_port(true);
        }
        builder
            .build()
            .map_err(|e| AppError::internal(format!("Failed to build WebAuthn instance: {e}")))
    } else {
        // W3C WebAuthn requires a domain-form RP ID (IP literals such as 127.0.0.1 are not
        // valid domain names in `url::Url::domain()`). Bind RP ID to `localhost` while also
        // allowing the exact loopback origin on any port.
        let scheme = origin_url.scheme();
        let localhost_origin = match origin_url.port() {
            Some(port) => Url::parse(&format!("{scheme}://localhost:{port}"))
                .expect("valid localhost URL"),
            None => Url::parse(&format!("{scheme}://localhost")).expect("valid localhost URL"),
        };
        WebauthnBuilder::new("localhost", &localhost_origin)
            .map_err(|e| AppError::internal(format!("Invalid loopback WebAuthn config: {e}")))?
            .append_allowed_origin(&origin_url)
            .allow_any_port(true)
            .rp_name(RP_NAME)
            .build()
            .map_err(|e| AppError::internal(format!("Failed to build WebAuthn instance: {e}")))
    }
}

/// Extract optional authenticator transports (e.g. `["usb", "nfc", "internal"]`) from browser JSON.
fn extract_transports(credential_json: &Value) -> Vec<String> {
    credential_json
        .get("response")
        .and_then(|r| r.get("transports"))
        .and_then(|t| t.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty() && s.len() <= 32)
                .collect()
        })
        .unwrap_or_default()
}

/// Start WebAuthn / YubiKey credential registration for an authenticated user.
pub async fn start_register(
    pool: &PgPool,
    user: &UserRow,
    origin_header: Option<&str>,
    host_header: Option<&str>,
    forwarded_proto: Option<&str>,
) -> AppResult<WebAuthnStartResponse> {
    let webauthn = build_webauthn(origin_header, host_header, forwarded_proto)?;

    // Exclude already-registered credentials so the same YubiKey isn't duplicated.
    let existing_rows: Vec<(Value,)> = sqlx::query_as(
        "SELECT passkey_json FROM user_webauthn_credentials WHERE user_id = $1",
    )
    .bind(&user.id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to load existing credentials: {e}")))?;

    let exclude_ids: Vec<CredentialID> = existing_rows
        .into_iter()
        .filter_map(|(val,)| serde_json::from_value::<Passkey>(val).ok())
        .map(|pk| pk.cred_id().clone())
        .collect();

    let exclude_opt = if exclude_ids.is_empty() {
        None
    } else {
        Some(exclude_ids)
    };

    let user_uuid = user_id_to_uuid(&user.id);
    let user_name = user
        .username
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("admin");

    let (ccr, passkey_reg) = webauthn
        .start_passkey_registration(user_uuid, user_name, &user.display_name, exclude_opt)
        .map_err(|e| {
            AppError::internal(format!("Failed to generate WebAuthn registration challenge: {e}"))
        })?;

    let challenge_id = Uuid::new_v4().to_string();
    let state_json = serde_json::to_value(&passkey_reg)?;
    let expires_at = Utc::now() + Duration::minutes(WEBAUTHN_CHALLENGE_TTL_MINUTES);

    let _ = sqlx::query("DELETE FROM webauthn_challenges WHERE expires_at <= now()")
        .execute(pool)
        .await;

    sqlx::query(
        r#"
        INSERT INTO webauthn_challenges (id, user_id, flow, state_json, expires_at)
        VALUES ($1, $2, 'register', $3, $4)
        "#,
    )
    .bind(&challenge_id)
    .bind(&user.id)
    .bind(&state_json)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to persist WebAuthn challenge: {e}")))?;

    Ok(WebAuthnStartResponse {
        challenge_id,
        public_key: serde_json::to_value(&ccr.public_key)?,
    })
}

/// Complete WebAuthn / YubiKey registration and persist the verified `Passkey`.
#[allow(clippy::too_many_arguments)]
pub async fn finish_register(
    pool: &PgPool,
    user_id: &str,
    challenge_id: &str,
    label_opt: Option<&str>,
    credential_json: Value,
    origin_header: Option<&str>,
    host_header: Option<&str>,
    forwarded_proto: Option<&str>,
) -> AppResult<WebAuthnCredentialInfo> {
    let challenge = sqlx::query_as::<_, ChallengeRow>(
        r#"
        DELETE FROM webauthn_challenges
        WHERE id = $1 AND flow = 'register' AND user_id = $2 AND expires_at > now()
        RETURNING id, user_id, state_json
        "#,
    )
    .bind(challenge_id.trim())
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to load WebAuthn challenge: {e}")))?
    .ok_or_else(|| {
        AppError::bad_request("登録チャレンジの有効期限が切れているか無効です。やり直してください。")
    })?;

    let passkey_reg: PasskeyRegistration = serde_json::from_value(challenge.state_json)
        .map_err(|e| AppError::internal(format!("Corrupt WebAuthn registration state: {e}")))?;

    let transports = extract_transports(&credential_json);
    let reg_cred: RegisterPublicKeyCredential = serde_json::from_value(credential_json)
        .map_err(|e| AppError::bad_request(format!("Invalid WebAuthn credential payload: {e}")))?;

    let webauthn = build_webauthn(origin_header, host_header, forwarded_proto)?;
    let passkey = webauthn
        .finish_passkey_registration(&reg_cred, &passkey_reg)
        .map_err(|e| {
            AppError::bad_request(format!("セキュリティキーの検証に失敗しました: {e}"))
        })?;

    let cred_id_b64 = B64_URL.encode(passkey.cred_id().as_ref());
    let passkey_json = serde_json::to_value(&passkey)?;

    let label = label_opt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(64).collect::<String>())
        .unwrap_or_else(|| "セキュリティキー".to_string());

    let row_id = Uuid::new_v4().to_string();
    let inserted = sqlx::query_as::<_, CredentialRow>(
        r#"
        INSERT INTO user_webauthn_credentials
            (id, user_id, credential_id, label, passkey_json, transports)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING id, user_id, credential_id, label, passkey_json, transports, created_at, last_used_at
        "#,
    )
    .bind(&row_id)
    .bind(user_id)
    .bind(&cred_id_b64)
    .bind(&label)
    .bind(&passkey_json)
    .bind(&transports)
    .fetch_one(pool)
    .await
    .map_err(|e| {
        if e.to_string().contains("duplicate key") {
            AppError::conflict("このセキュリティキーはすでに登録されています")
        } else {
            AppError::internal(format!("Failed to store WebAuthn credential: {e}"))
        }
    })?;

    Ok(cred_row_to_info(inserted))
}

/// Start WebAuthn / YubiKey authentication (supports 2FA via `pending_token`, username lookup,
/// or one-click passwordless login across registered credentials).
pub async fn start_login(
    pool: &PgPool,
    username_opt: Option<&str>,
    pending_token_opt: Option<&str>,
    origin_header: Option<&str>,
    host_header: Option<&str>,
    forwarded_proto: Option<&str>,
) -> AppResult<WebAuthnStartResponse> {
    let target_user_id: Option<String> = if let Some(pending) =
        pending_token_opt.map(str::trim).filter(|s| !s.is_empty())
    {
        let (_pending_id, uid) = resolve_pending_2fa(pool, pending).await?;
        Some(uid)
    } else if let Some(username) = username_opt.map(str::trim).filter(|s| !s.is_empty()) {
        let uid: Option<String> =
            sqlx::query_scalar("SELECT id FROM users WHERE LOWER(username) = LOWER($1)")
                .bind(username)
                .fetch_optional(pool)
                .await
                .map_err(|e| AppError::internal(format!("Failed to look up user: {e}")))?;
        Some(uid.ok_or_else(|| {
            AppError::bad_request("該当ユーザーのセキュリティキーが見つかりません")
        })?)
    } else {
        None
    };

    let rows: Vec<CredentialRow> = if let Some(ref uid) = target_user_id {
        sqlx::query_as::<_, CredentialRow>(
            r#"
            SELECT id, user_id, credential_id, label, passkey_json, transports, created_at, last_used_at
            FROM user_webauthn_credentials
            WHERE user_id = $1
            ORDER BY created_at DESC
            "#,
        )
        .bind(uid)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to load credentials: {e}")))?
    } else {
        sqlx::query_as::<_, CredentialRow>(
            r#"
            SELECT id, user_id, credential_id, label, passkey_json, transports, created_at, last_used_at
            FROM user_webauthn_credentials
            ORDER BY created_at DESC
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to load credentials: {e}")))?
    };

    if rows.is_empty() {
        return Err(AppError::bad_request(
            "登録されているセキュリティキー（YubiKey / パスキー）がありません",
        ));
    }

    let passkeys: Vec<Passkey> = rows
        .into_iter()
        .filter_map(|r| serde_json::from_value::<Passkey>(r.passkey_json).ok())
        .collect();

    if passkeys.is_empty() {
        return Err(AppError::internal(
            "登録済みセキュリティキーの読み込みに失敗しました",
        ));
    }

    let webauthn = build_webauthn(origin_header, host_header, forwarded_proto)?;
    let (rcr, passkey_auth) = webauthn
        .start_passkey_authentication(&passkeys)
        .map_err(|e| {
            AppError::internal(format!("Failed to create WebAuthn login challenge: {e}"))
        })?;

    let challenge_id = Uuid::new_v4().to_string();
    let state_json = serde_json::to_value(&passkey_auth)?;
    let expires_at = Utc::now() + Duration::minutes(WEBAUTHN_CHALLENGE_TTL_MINUTES);

    let _ = sqlx::query("DELETE FROM webauthn_challenges WHERE expires_at <= now()")
        .execute(pool)
        .await;

    sqlx::query(
        r#"
        INSERT INTO webauthn_challenges (id, user_id, flow, state_json, expires_at)
        VALUES ($1, $2, 'login', $3, $4)
        "#,
    )
    .bind(&challenge_id)
    .bind(&target_user_id)
    .bind(&state_json)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to store WebAuthn login challenge: {e}")))?;

    Ok(WebAuthnStartResponse {
        challenge_id,
        public_key: serde_json::to_value(&rcr.public_key)?,
    })
}

/// Verify WebAuthn / YubiKey authentication response, update sign counter & `last_used_at`,
/// consume any `pending_token`, and create a 30-day session.
#[allow(clippy::too_many_arguments)]
pub async fn finish_login(
    pool: &PgPool,
    challenge_id: &str,
    pending_token_opt: Option<&str>,
    credential_json: Value,
    origin_header: Option<&str>,
    host_header: Option<&str>,
    forwarded_proto: Option<&str>,
    user_agent: &str,
    ip_addr: &str,
) -> AppResult<(AuthLoginResponse, String)> {
    let pending_info = if let Some(pending) =
        pending_token_opt.map(str::trim).filter(|s| !s.is_empty())
    {
        Some(resolve_pending_2fa(pool, pending).await?)
    } else {
        None
    };

    let challenge = sqlx::query_as::<_, ChallengeRow>(
        r#"
        DELETE FROM webauthn_challenges
        WHERE id = $1 AND flow = 'login' AND expires_at > now()
        RETURNING id, user_id, state_json
        "#,
    )
    .bind(challenge_id.trim())
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to load WebAuthn login challenge: {e}")))?
    .ok_or_else(|| {
        AppError::unauthorized(
            "認証チャレンジの有効期限が切れているか無効です。もう一度お試しください。",
        )
    })?;

    let passkey_auth: PasskeyAuthentication = serde_json::from_value(challenge.state_json)
        .map_err(|e| AppError::internal(format!("Corrupt WebAuthn auth state: {e}")))?;

    let pub_cred: PublicKeyCredential = serde_json::from_value(credential_json)
        .map_err(|e| AppError::bad_request(format!("Invalid WebAuthn assertion payload: {e}")))?;

    let webauthn = build_webauthn(origin_header, host_header, forwarded_proto)?;
    let auth_result = webauthn
        .finish_passkey_authentication(&pub_cred, &passkey_auth)
        .map_err(|e| {
            AppError::unauthorized(format!("セキュリティキー認証に失敗しました: {e}"))
        })?;

    let cred_id_b64 = B64_URL.encode(auth_result.cred_id().as_ref());
    let cred_row = sqlx::query_as::<_, CredentialRow>(
        r#"
        SELECT id, user_id, credential_id, label, passkey_json, transports, created_at, last_used_at
        FROM user_webauthn_credentials
        WHERE credential_id = $1
        "#,
    )
    .bind(&cred_id_b64)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to load matched credential: {e}")))?
    .ok_or_else(|| AppError::unauthorized("登録されていないセキュリティキーです"))?;

    if let Some(ref expected_uid) = challenge.user_id {
        if expected_uid != &cred_row.user_id {
            return Err(AppError::unauthorized("セキュリティキーが対象ユーザーと一致しません"));
        }
    }
    if let Some((ref _pending_id, ref pending_uid)) = pending_info {
        if pending_uid != &cred_row.user_id {
            return Err(AppError::unauthorized("セキュリティキーが2段階認証ユーザーと一致しません"));
        }
    }

    // Update Passkey counter / backup state and `last_used_at`.
    let mut passkey: Passkey = serde_json::from_value(cred_row.passkey_json)
        .map_err(|e| AppError::internal(format!("Corrupt stored passkey: {e}")))?;
    passkey.update_credential(&auth_result);
    let updated_json = serde_json::to_value(&passkey)?;

    sqlx::query(
        r#"
        UPDATE user_webauthn_credentials
        SET passkey_json = $2, last_used_at = now()
        WHERE id = $1
        "#,
    )
    .bind(&cred_row.id)
    .bind(&updated_json)
    .execute(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to update credential usage: {e}")))?;

    if let Some((pending_id, _)) = pending_info {
        let _ = delete_pending_2fa(pool, &pending_id).await;
    }

    // Ensure user exists before issuing session.
    if fetch_user_by_id(pool, &cred_row.user_id).await?.is_none() {
        return Err(AppError::unauthorized("ユーザーが見つかりません"));
    }

    let (user_info, session_token) =
        create_session(pool, &cred_row.user_id, user_agent, ip_addr).await?;

    Ok((
        AuthLoginResponse {
            authenticated: true,
            requires_2fa: false,
            pending_token: None,
            methods: Vec::new(),
            user: Some(user_info),
        },
        session_token,
    ))
}

/// List all WebAuthn credentials belonging to `user_id`.
pub async fn list_credentials(
    pool: &PgPool,
    user_id: &str,
) -> AppResult<WebAuthnCredentialsResponse> {
    let rows = sqlx::query_as::<_, CredentialRow>(
        r#"
        SELECT id, user_id, credential_id, label, passkey_json, transports, created_at, last_used_at
        FROM user_webauthn_credentials
        WHERE user_id = $1
        ORDER BY created_at DESC
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to list WebAuthn credentials: {e}")))?;

    Ok(WebAuthnCredentialsResponse {
        credentials: rows.into_iter().map(cred_row_to_info).collect(),
    })
}

/// Rename a WebAuthn credential belonging to `user_id`.
pub async fn rename_credential(
    pool: &PgPool,
    user_id: &str,
    credential_row_id: &str,
    new_label: &str,
) -> AppResult<WebAuthnCredentialInfo> {
    let trimmed = new_label.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return Err(AppError::bad_request(
            "セキュリティキーの名前は1〜64文字で入力してください",
        ));
    }

    let updated = sqlx::query_as::<_, CredentialRow>(
        r#"
        UPDATE user_webauthn_credentials
        SET label = $3
        WHERE id = $1 AND user_id = $2
        RETURNING id, user_id, credential_id, label, passkey_json, transports, created_at, last_used_at
        "#,
    )
    .bind(credential_row_id)
    .bind(user_id)
    .bind(trimmed)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to rename WebAuthn credential: {e}")))?
    .ok_or_else(|| AppError::not_found("セキュリティキーが見つかりません"))?;

    Ok(cred_row_to_info(updated))
}

/// Delete a WebAuthn credential belonging to `user_id`.
pub async fn delete_credential(
    pool: &PgPool,
    user_id: &str,
    credential_row_id: &str,
) -> AppResult<AuthStatusMessageResponse> {
    let res = sqlx::query(
        "DELETE FROM user_webauthn_credentials WHERE id = $1 AND user_id = $2",
    )
    .bind(credential_row_id)
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to delete WebAuthn credential: {e}")))?;

    if res.rows_affected() == 0 {
        return Err(AppError::not_found("セキュリティキーが見つかりません"));
    }

    Ok(AuthStatusMessageResponse {
        ok: true,
        message: "セキュリティキーを削除しました。".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_webauthn_origins() {
        // Localhost on dev & prod ports
        let w1 = build_webauthn(Some("http://localhost:8000"), None, None).unwrap();
        assert!(!w1.get_allowed_origins().is_empty());

        let w2 = build_webauthn(Some("http://localhost:5173"), None, None).unwrap();
        assert!(!w2.get_allowed_origins().is_empty());

        // Loopback IPv4 on port 8016 (no Origin header, Host only — e.g. curl E2E tests)
        let w3 = build_webauthn(None, Some("127.0.0.1:8016"), None).unwrap();
        let origins: Vec<String> = w3
            .get_allowed_origins()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(origins.iter().any(|o| o.contains("127.0.0.1:8016")));
        assert!(origins.iter().any(|o| o.contains("localhost:8016")));

        // Custom HTTPS domain
        let w4 = build_webauthn(Some("https://lawide.example.com"), None, Some("https")).unwrap();
        assert_eq!(w4.get_allowed_origins()[0].as_str(), "https://lawide.example.com/");

        // Challenge generation succeeds on loopback IP builder
        let (ccr, _state) = w3
            .start_passkey_registration(Uuid::new_v4(), "admin", "管理者", None)
            .unwrap();
        let pk_val = serde_json::to_value(&ccr.public_key).unwrap();
        assert!(pk_val.get("challenge").is_some());
        assert_eq!(pk_val["rp"]["id"], "localhost");
        assert_eq!(pk_val["rp"]["name"], RP_NAME);
    }
}
