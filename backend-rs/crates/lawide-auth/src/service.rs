//! Core authentication business logic backed by PostgreSQL:
//! - First-time Setup Key & Recovery Key lifecycle
//! - Session management (30-day HttpOnly cookie, SHA-256 token hash only)
//! - Profile / username / Argon2id password management
//! - TOTP 2FA enrollment, verification (code + one-time backup codes), and disabling

use chrono::{DateTime, Duration, Utc};
use lawide_models::{
    AppError, AppResult, AuthIssueKeyResponse, AuthLoginRequest, AuthLoginResponse,
    AuthProfileUpdateRequest, AuthSetupStatusResponse, AuthStatusMessageResponse, AuthUserInfo,
    TotpDisableRequest, TotpSetupResponse,
};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, PgPool, Row};
use uuid::Uuid;

use std::sync::LazyLock;

use crate::crypto::{
    decrypt_secret, encrypt_secret, generate_random_token, generate_setup_key, hash_password,
    normalize_setup_key, sha256_hex, verify_password,
};
use crate::ratelimit::{
    too_many_attempts_error, LOGIN_FAILURES, PENDING_2FA_FAILURES, REAUTH_FAILURES,
    SECOND_FACTOR_FAILURES,
};
use crate::totp::{
    build_otpauth_uri, find_matching_backup_hash, generate_backup_codes, generate_totp_secret,
    hash_backup_code, render_qr_svg, verify_totp_now_step, BACKUP_CODE_COUNT,
};

pub const SESSION_TTL_DAYS: i64 = 30;
pub const PENDING_2FA_TTL_MINUTES: i64 = 5;
/// Wrong TOTP / backup codes tolerated per pending 2FA token before it is invalidated.
pub const MAX_PENDING_2FA_ATTEMPTS: u32 = 5;
pub const MIN_PASSWORD_LEN: usize = 8;
pub const MIN_USERNAME_LEN: usize = 3;
pub const MAX_USERNAME_LEN: usize = 40;

const LOGIN_FAILED_MESSAGE: &str = "ユーザー名またはパスワードが正しくありません";

/// Argon2id hash of a throw-away password, verified against when the account does not exist
/// (or has no password yet) so that login timing does not reveal which usernames are valid.
static DUMMY_PASSWORD_HASH: LazyLock<Option<String>> =
    LazyLock::new(|| hash_password("lawide-dummy-password-for-timing-equalisation").ok());

fn burn_password_verification(password: &str) {
    if let Some(hash) = DUMMY_PASSWORD_HASH.as_deref() {
        let _ = verify_password(password, hash);
    }
}

#[derive(Debug, Clone)]
pub struct UserRow {
    pub id: String,
    pub username: Option<String>,
    pub display_name: String,
    pub password_hash: Option<String>,
    pub role: String,
    pub totp_enabled: bool,
    pub totp_secret_enc: Option<String>,
    pub totp_backup_hashes: Vec<String>,
    pub totp_last_used_step: Option<i64>,
    pub setup_completed: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl<'r> FromRow<'r, PgRow> for UserRow {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            username: row.try_get("username")?,
            display_name: row.try_get("display_name")?,
            password_hash: row.try_get("password_hash")?,
            role: row.try_get("role")?,
            totp_enabled: row.try_get("totp_enabled")?,
            totp_secret_enc: row.try_get("totp_secret_enc")?,
            totp_backup_hashes: row.try_get("totp_backup_hashes")?,
            totp_last_used_step: row.try_get("totp_last_used_step").ok().flatten(),
            setup_completed: row.try_get("setup_completed")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone)]
struct SetupKeyRow {
    id: String,
    used_at: Option<DateTime<Utc>>,
    user_id: Option<String>,
}

impl<'r> FromRow<'r, PgRow> for SetupKeyRow {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            used_at: row.try_get("used_at")?,
            user_id: row.try_get("user_id")?,
        })
    }
}

/// Convert a DB `UserRow` + WebAuthn credential count into public `AuthUserInfo`.
pub fn user_row_to_info(row: &UserRow, webauthn_count: i64) -> AuthUserInfo {
    AuthUserInfo {
        id: row.id.clone(),
        username: row.username.clone(),
        display_name: row.display_name.clone(),
        role: row.role.clone(),
        has_password: row.password_hash.is_some(),
        totp_enabled: row.totp_enabled,
        webauthn_count,
        setup_completed: row.setup_completed,
        created_at: row.created_at.to_rfc3339(),
    }
}

pub async fn fetch_user_by_id(pool: &PgPool, user_id: &str) -> AppResult<Option<UserRow>> {
    sqlx::query_as::<_, UserRow>(
        r#"
        SELECT id, username, display_name, password_hash, role,
               totp_enabled, totp_secret_enc, totp_backup_hashes, totp_last_used_step,
               setup_completed, created_at, updated_at
        FROM users
        WHERE id = $1
        "#,
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to load user: {e}")))
}

pub async fn count_webauthn_credentials(pool: &PgPool, user_id: &str) -> AppResult<i64> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_webauthn_credentials WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to count WebAuthn credentials: {e}")))?;
    Ok(count)
}

pub async fn fetch_user_info(pool: &PgPool, user_id: &str) -> AppResult<AuthUserInfo> {
    let user = fetch_user_by_id(pool, user_id)
        .await?
        .ok_or_else(|| AppError::not_found("ユーザーが見つかりません"))?;
    let webauthn_count = count_webauthn_credentials(pool, user_id).await?;
    Ok(user_row_to_info(&user, webauthn_count))
}

/// Create a 30-day session row in `auth_sessions` and return `(AuthUserInfo, raw_session_token)`.
pub async fn create_session(
    pool: &PgPool,
    user_id: &str,
    user_agent: &str,
    ip_addr: &str,
) -> AppResult<(AuthUserInfo, String)> {
    let raw_token = generate_random_token(32);
    let token_hash = sha256_hex(&raw_token);
    let session_id = Uuid::new_v4().to_string();
    let expires_at = Utc::now() + Duration::days(SESSION_TTL_DAYS);

    let ua: String = user_agent.chars().take(256).collect();
    let ip: String = ip_addr.chars().take(64).collect();

    // Opportunistically purge expired sessions.
    let _ = sqlx::query("DELETE FROM auth_sessions WHERE expires_at <= now()")
        .execute(pool)
        .await;

    sqlx::query(
        r#"
        INSERT INTO auth_sessions (id, token_hash, user_id, user_agent, ip_addr, expires_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(&session_id)
    .bind(&token_hash)
    .bind(user_id)
    .bind(&ua)
    .bind(&ip)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to create session: {e}")))?;

    let info = fetch_user_info(pool, user_id).await?;
    Ok((info, raw_token))
}

/// Validate a raw `lawide_session` cookie token against `auth_sessions`.
/// Returns `Ok(Some(UserRow))` if active and unexpired, `Ok(None)` otherwise.
pub async fn validate_session_token(pool: &PgPool, raw_token: &str) -> AppResult<Option<UserRow>> {
    let trimmed = raw_token.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    let token_hash = sha256_hex(trimmed);
    let row = sqlx::query_as::<_, UserRow>(
        r#"
        SELECT u.id, u.username, u.display_name, u.password_hash, u.role,
               u.totp_enabled, u.totp_secret_enc, u.totp_backup_hashes, u.totp_last_used_step,
               u.setup_completed, u.created_at, u.updated_at
        FROM auth_sessions s
        JOIN users u ON u.id = s.user_id
        WHERE s.token_hash = $1 AND s.expires_at > now()
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to validate session: {e}")))?;

    if row.is_some() {
        // Touch `last_seen_at` at most once every 5 minutes to avoid unnecessary write churn.
        let _ = sqlx::query(
            r#"
            UPDATE auth_sessions
            SET last_seen_at = now()
            WHERE token_hash = $1 AND last_seen_at < now() - INTERVAL '5 minutes'
            "#,
        )
        .bind(&token_hash)
        .execute(pool)
        .await;
    }

    Ok(row)
}

/// Delete a session by raw cookie token (logout).
pub async fn revoke_session(pool: &PgPool, raw_token: &str) -> AppResult<()> {
    let trimmed = raw_token.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let token_hash = sha256_hex(trimmed);
    sqlx::query("DELETE FROM auth_sessions WHERE token_hash = $1")
        .bind(&token_hash)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to revoke session: {e}")))?;
    Ok(())
}

/// Revoke every session and pending 2FA challenge of `user_id` except the session identified
/// by `keep_raw_token` (called after a password change so a stolen session cannot outlive it).
pub async fn revoke_other_sessions(
    pool: &PgPool,
    user_id: &str,
    keep_raw_token: Option<&str>,
) -> AppResult<u64> {
    let keep_hash = keep_raw_token
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(sha256_hex)
        .unwrap_or_default();

    let revoked = sqlx::query("DELETE FROM auth_sessions WHERE user_id = $1 AND token_hash <> $2")
        .bind(user_id)
        .bind(&keep_hash)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to revoke other sessions: {e}")))?
        .rows_affected();

    sqlx::query("DELETE FROM auth_pending_2fa WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to revoke pending 2FA tokens: {e}")))?;

    Ok(revoked)
}

/// Inspect first-time setup status and current authentication state.
pub async fn get_setup_status(
    pool: &PgPool,
    session_token: Option<&str>,
    auth_enabled: bool,
) -> AppResult<AuthSetupStatusResponse> {
    let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to query user count: {e}")))?;

    let has_issued_key: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM auth_setup_keys WHERE used_at IS NULL)",
    )
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to query setup key status: {e}")))?;

    let mut authenticated = false;
    let mut user_info = None;

    if let Some(tok) = session_token {
        if let Some(user_row) = validate_session_token(pool, tok).await? {
            let webauthn_count = count_webauthn_credentials(pool, &user_row.id).await?;
            authenticated = true;
            user_info = Some(user_row_to_info(&user_row, webauthn_count));
        }
    }

    Ok(AuthSetupStatusResponse {
        needs_setup: user_count == 0,
        has_issued_key,
        auth_enabled,
        authenticated,
        user: user_info,
    })
}

/// Issue a one-time First-Time Setup Key (`LAWIDE-XXXX-XXXX-XXXX-XXXX`).
/// Allowed ONLY when no users exist yet (`needs_setup == true`).
pub async fn issue_setup_key(pool: &PgPool) -> AppResult<AuthIssueKeyResponse> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal(format!("Failed to begin transaction: {e}")))?;

    let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::internal(format!("Failed to check user count: {e}")))?;

    if user_count > 0 {
        return Err(AppError::forbidden(
            "初期セットアップはすでに完了しています。ログイン後、セキュリティ設定からリカバリーキーを再発行してください。",
        ));
    }

    // Replace any prior unused setup key.
    sqlx::query("DELETE FROM auth_setup_keys WHERE used_at IS NULL")
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::internal(format!("Failed to replace prior setup key: {e}")))?;

    let (setup_key, key_hint) = generate_setup_key();
    let canonical = normalize_setup_key(&setup_key);
    let key_hash = sha256_hex(&canonical);
    let key_id = Uuid::new_v4().to_string();

    sqlx::query(
        r#"
        INSERT INTO auth_setup_keys (id, key_hash, key_hint, used_at, user_id)
        VALUES ($1, $2, $3, NULL, NULL)
        "#,
    )
    .bind(&key_id)
    .bind(&key_hash)
    .bind(&key_hint)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::internal(format!("Failed to persist setup key: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| AppError::internal(format!("Failed to commit setup key: {e}")))?;

    tracing::info!("Issued initial LawIDE setup key (hint: {key_hint})");

    Ok(AuthIssueKeyResponse {
        setup_key,
        key_hint,
        message: "初回セットアップキーを発行しました。このキーは一度しか表示されないため、安全な場所に保管してください。"
            .to_string(),
    })
}

/// Step-up re-authentication for sensitive account operations (recovery key regeneration,
/// WebAuthn/YubiKey enrollment).
///
/// - Before the user sets a password or TOTP (immediately after initial setup-key login),
///   onboarding operations are allowed without blocking first-time setup.
/// - Once a password (or TOTP) is configured, the caller must prove fresh possession of the
///   current password or a non-replayed live 6-digit TOTP code.
pub async fn verify_step_up_reauth(
    pool: &PgPool,
    user: &UserRow,
    current_password: Option<&str>,
    totp_code: Option<&str>,
) -> AppResult<()> {
    let has_pw = user.password_hash.is_some();
    let has_totp = user.totp_enabled && user.totp_secret_enc.is_some();
    if !has_pw && !has_totp {
        return Ok(());
    }

    let provided_pw = current_password.map(str::trim).filter(|s| !s.is_empty());
    let provided_totp = totp_code.map(str::trim).filter(|s| !s.is_empty());
    if provided_pw.is_none() && provided_totp.is_none() {
        return Err(AppError::bad_request(
            "本人確認のため、現在のパスワード（または 6 桁の認証コード）を入力してください",
        ));
    }

    if let Some(wait) = REAUTH_FAILURES.retry_after(&user.id) {
        return Err(too_many_attempts_error(wait));
    }

    let mut authorized = false;
    if let (Some(pw), Some(ref stored_hash)) = (provided_pw, &user.password_hash) {
        if verify_password(pw, stored_hash) {
            authorized = true;
        }
    }

    let mut matched_step: Option<i64> = None;
    if !authorized {
        if let (Some(code), Some(ref secret_enc)) = (provided_totp, &user.totp_secret_enc) {
            if user.totp_enabled {
                let secret = decrypt_secret(secret_enc)?;
                if let Some(step) = verify_totp_now_step(&secret, code) {
                    matched_step = Some(step);
                    authorized = true;
                }
            }
        }
    }

    if !authorized {
        REAUTH_FAILURES.record_failure(&user.id);
        return Err(AppError::unauthorized(
            "現在のパスワードまたは認証コードが正しくありません",
        ));
    }

    if let Some(step) = matched_step {
        let updated = sqlx::query(
            r#"
            UPDATE users
            SET totp_last_used_step = $2, updated_at = now()
            WHERE id = $1 AND (totp_last_used_step IS NULL OR totp_last_used_step < $2)
            "#,
        )
        .bind(&user.id)
        .bind(step)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to record TOTP step: {e}")))?
        .rows_affected();
        if updated == 0 {
            return Err(AppError::unauthorized(
                "この認証コードはすでに使用済みです。次のコードが生成されるまでお待ちください",
            ));
        }
    }

    REAUTH_FAILURES.reset(&user.id);
    Ok(())
}

/// Regenerate a fresh single-use recovery/login key for an authenticated user.
pub async fn regenerate_recovery_key(
    pool: &PgPool,
    user_id: &str,
) -> AppResult<AuthIssueKeyResponse> {
    // Ensure user exists.
    if fetch_user_by_id(pool, user_id).await?.is_none() {
        return Err(AppError::not_found("ユーザーが見つかりません"));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal(format!("Failed to begin transaction: {e}")))?;

    sqlx::query("DELETE FROM auth_setup_keys WHERE user_id = $1 AND used_at IS NULL")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::internal(format!("Failed to rotate recovery keys: {e}")))?;

    let (setup_key, key_hint) = generate_setup_key();
    let canonical = normalize_setup_key(&setup_key);
    let key_hash = sha256_hex(&canonical);
    let key_id = Uuid::new_v4().to_string();

    sqlx::query(
        r#"
        INSERT INTO auth_setup_keys (id, key_hash, key_hint, used_at, user_id)
        VALUES ($1, $2, $3, NULL, $4)
        "#,
    )
    .bind(&key_id)
    .bind(&key_hash)
    .bind(&key_hint)
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::internal(format!("Failed to store recovery key: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| AppError::internal(format!("Failed to commit recovery key: {e}")))?;

    tracing::info!("Regenerated recovery key for user {user_id} (hint: {key_hint})");

    Ok(AuthIssueKeyResponse {
        setup_key,
        key_hint,
        message: "新しいリカバリーキーを発行しました。このキーは一度しか表示されないため、安全な場所に保管してください。"
            .to_string(),
    })
}

/// Log in using a First-Time Setup Key or a regenerated single-use Recovery Key.
pub async fn login_with_setup_key(
    pool: &PgPool,
    raw_key: &str,
    user_agent: &str,
    ip_addr: &str,
) -> AppResult<(AuthLoginResponse, String)> {
    let canonical = normalize_setup_key(raw_key);
    if canonical.is_empty() {
        return Err(AppError::bad_request("セットアップキーを入力してください"));
    }
    let key_hash = sha256_hex(&canonical);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal(format!("Failed to begin transaction: {e}")))?;

    let key_row = sqlx::query_as::<_, SetupKeyRow>(
        r#"
        SELECT id, used_at, user_id
        FROM auth_setup_keys
        WHERE key_hash = $1
        FOR UPDATE
        "#,
    )
    .bind(&key_hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::internal(format!("Failed to look up setup key: {e}")))?
    .ok_or_else(|| {
        AppError::unauthorized("セットアップキーまたはリカバリーキーが正しくありません")
    })?;

    let target_user_id = if key_row.used_at.is_none() {
        if let Some(existing_uid) = key_row.user_id {
            // Unused regenerated recovery key bound to an existing user -> single-use consume.
            sqlx::query("UPDATE auth_setup_keys SET used_at = now() WHERE id = $1")
                .bind(&key_row.id)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::internal(format!("Failed to mark recovery key used: {e}")))?;
            existing_uid
        } else {
            // Initial setup key. Check whether any user exists yet.
            let existing_admin: Option<String> = sqlx::query_scalar(
                "SELECT id FROM users ORDER BY created_at ASC LIMIT 1",
            )
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| AppError::internal(format!("Failed to query existing admin: {e}")))?;

            let uid = if let Some(admin_id) = existing_admin {
                admin_id
            } else {
                let new_uid = Uuid::new_v4().to_string();
                sqlx::query(
                    r#"
                    INSERT INTO users (id, display_name, role, setup_completed)
                    VALUES ($1, '管理者', 'admin', FALSE)
                    "#,
                )
                .bind(&new_uid)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    AppError::internal(format!("Failed to create initial admin user: {e}"))
                })?;
                new_uid
            };

            sqlx::query("UPDATE auth_setup_keys SET used_at = now(), user_id = $2 WHERE id = $1")
                .bind(&key_row.id)
                .bind(&uid)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::internal(format!("Failed to consume setup key: {e}")))?;
            uid
        }
    } else {
        // Key was already used. Allow re-entry ONLY if the bound admin has NOT yet completed
        // password/username setup (prevents accidental self-lockout before setting a password).
        let Some(bound_uid) = key_row.user_id else {
            return Err(AppError::unauthorized(
                "このセットアップキーはすでに使用済みです",
            ));
        };

        let row: Option<(bool, Option<String>)> = sqlx::query_as(
            "SELECT setup_completed, password_hash FROM users WHERE id = $1",
        )
        .bind(&bound_uid)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| AppError::internal(format!("Failed to check user setup state: {e}")))?;

        match row {
            Some((false, None)) => bound_uid,
            _ => {
                return Err(AppError::unauthorized(
                    "このセットアップキーはすでに使用済みです。ユーザー名・パスワードまたは新しいリカバリーキーでログインしてください。",
                ));
            }
        }
    };

    tx.commit()
        .await
        .map_err(|e| AppError::internal(format!("Failed to commit setup key login: {e}")))?;

    let (user_info, raw_session_token) =
        create_session(pool, &target_user_id, user_agent, ip_addr).await?;

    Ok((
        AuthLoginResponse {
            authenticated: true,
            requires_2fa: false,
            pending_token: None,
            methods: Vec::new(),
            user: Some(user_info),
        },
        raw_session_token,
    ))
}

/// Validate a username (`3..=40` chars, ASCII alphanumeric plus `_`, `-`, `.`).
pub fn validate_username(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    let len = trimmed.len();
    if !(MIN_USERNAME_LEN..=MAX_USERNAME_LEN).contains(&len) {
        return Err(AppError::bad_request(format!(
            "ユーザー名は{MIN_USERNAME_LEN}〜{MAX_USERNAME_LEN}文字で入力してください"
        )));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
    {
        return Err(AppError::bad_request(
            "ユーザー名は半角英数字および `_` `-` `.` のみ使用できます",
        ));
    }
    Ok(trimmed.to_string())
}

/// Update username, display_name, and/or password for an authenticated user.
/// Sets `setup_completed = true` automatically once both username and password are present.
pub async fn update_profile(
    pool: &PgPool,
    user_id: &str,
    req: AuthProfileUpdateRequest,
) -> AppResult<AuthUserInfo> {
    let user = fetch_user_by_id(pool, user_id)
        .await?
        .ok_or_else(|| AppError::not_found("ユーザーが見つかりません"))?;

    let next_username = match req.username {
        Some(ref raw) if !raw.trim().is_empty() => {
            let valid = validate_username(raw)?;
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM users WHERE LOWER(username) = LOWER($1) AND id <> $2)",
            )
            .bind(&valid)
            .bind(user_id)
            .fetch_one(pool)
            .await
            .map_err(|e| AppError::internal(format!("Failed to check username uniqueness: {e}")))?;

            if taken {
                return Err(AppError::conflict("このユーザー名はすでに使用されています"));
            }
            Some(valid)
        }
        _ => user.username.clone(),
    };

    let next_display_name = match req.display_name {
        Some(ref raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 80 {
                return Err(AppError::bad_request(
                    "表示名は1〜80文字で入力してください",
                ));
            }
            trimmed.to_string()
        }
        None => user.display_name.clone(),
    };

    let next_password_hash = match req.new_password {
        Some(ref new_pw) if !new_pw.is_empty() => {
            if new_pw.chars().count() < MIN_PASSWORD_LEN {
                return Err(AppError::bad_request(format!(
                    "パスワードは{MIN_PASSWORD_LEN}文字以上で入力してください"
                )));
            }
            if let Some(ref existing_hash) = user.password_hash {
                if let Some(wait) = REAUTH_FAILURES.retry_after(user_id) {
                    return Err(too_many_attempts_error(wait));
                }
                let current_pw = req.current_password.as_deref().unwrap_or("");
                if current_pw.is_empty() || !verify_password(current_pw, existing_hash) {
                    REAUTH_FAILURES.record_failure(user_id);
                    return Err(AppError::bad_request(
                        "現在のパスワードが正しくありません",
                    ));
                }
                REAUTH_FAILURES.reset(user_id);
            }
            Some(hash_password(new_pw)?)
        }
        _ => user.password_hash.clone(),
    };

    let next_setup_completed =
        user.setup_completed || (next_username.is_some() && next_password_hash.is_some());

    sqlx::query(
        r#"
        UPDATE users
        SET username = $2,
            display_name = $3,
            password_hash = $4,
            setup_completed = $5,
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(user_id)
    .bind(&next_username)
    .bind(&next_display_name)
    .bind(&next_password_hash)
    .bind(next_setup_completed)
    .execute(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to update user profile: {e}")))?;

    fetch_user_info(pool, user_id).await
}

/// Authenticate with username and password (Argon2id).
/// If 2FA (TOTP and/or registered WebAuthn credentials) is enabled, issues a 5-minute
/// `pending_token` instead of a full session.
pub async fn login_password(
    pool: &PgPool,
    req: AuthLoginRequest,
    user_agent: &str,
    ip_addr: &str,
) -> AppResult<(AuthLoginResponse, Option<String>)> {
    let username = req.username.trim();
    if username.is_empty() || req.password.is_empty() {
        return Err(AppError::bad_request(
            "ユーザー名とパスワードを入力してください",
        ));
    }

    // A name that can never be a valid username cannot belong to an account: answer exactly
    // like a wrong password without touching the database or the failure limiter.
    if validate_username(username).is_err() {
        burn_password_verification(&req.password);
        return Err(AppError::unauthorized(LOGIN_FAILED_MESSAGE));
    }

    let limiter_key = username.to_ascii_lowercase();
    if let Some(wait) = LOGIN_FAILURES.retry_after(&limiter_key) {
        return Err(too_many_attempts_error(wait));
    }

    let user = sqlx::query_as::<_, UserRow>(
        r#"
        SELECT id, username, display_name, password_hash, role,
               totp_enabled, totp_secret_enc, totp_backup_hashes, totp_last_used_step,
               setup_completed, created_at, updated_at
        FROM users
        WHERE LOWER(username) = LOWER($1)
        "#,
    )
    .bind(username)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to query user: {e}")))?;

    // Unknown user, user without a password and wrong password are indistinguishable to the
    // caller (same status, same message, comparable timing).
    let password_ok = match user.as_ref().and_then(|u| u.password_hash.as_deref()) {
        Some(stored_hash) => verify_password(&req.password, stored_hash),
        None => {
            burn_password_verification(&req.password);
            false
        }
    };

    let user = match user {
        Some(user) if password_ok => user,
        _ => {
            LOGIN_FAILURES.record_failure(&limiter_key);
            return Err(AppError::unauthorized(LOGIN_FAILED_MESSAGE));
        }
    };
    LOGIN_FAILURES.reset(&limiter_key);

    let webauthn_count = count_webauthn_credentials(pool, &user.id).await?;
    let mut methods = Vec::new();
    if user.totp_enabled && user.totp_secret_enc.is_some() {
        methods.push("totp".to_string());
    }
    if webauthn_count > 0 {
        methods.push("webauthn".to_string());
    }

    if !methods.is_empty() {
        // Opportunistically clean expired pending 2FA challenges.
        let _ = sqlx::query("DELETE FROM auth_pending_2fa WHERE expires_at <= now()")
            .execute(pool)
            .await;

        let pending_token = generate_random_token(32);
        let token_hash = sha256_hex(&pending_token);
        let pending_id = Uuid::new_v4().to_string();
        let expires_at = Utc::now() + Duration::minutes(PENDING_2FA_TTL_MINUTES);

        sqlx::query(
            r#"
            INSERT INTO auth_pending_2fa (id, token_hash, user_id, expires_at)
            VALUES ($1, $2, $3, $4)
            "#,
        )
        .bind(&pending_id)
        .bind(&token_hash)
        .bind(&user.id)
        .bind(expires_at)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to create pending 2FA token: {e}")))?;

        return Ok((
            AuthLoginResponse {
                authenticated: false,
                requires_2fa: true,
                pending_token: Some(pending_token),
                methods,
                user: None,
            },
            None,
        ));
    }

    let (user_info, session_token) = create_session(pool, &user.id, user_agent, ip_addr).await?;
    Ok((
        AuthLoginResponse {
            authenticated: true,
            requires_2fa: false,
            pending_token: None,
            methods: Vec::new(),
            user: Some(user_info),
        },
        Some(session_token),
    ))
}

/// Begin TOTP 2FA setup: generates a fresh secret, QR SVG, and 8 backup recovery codes.
/// Stores encrypted secret + hashed backup codes while keeping `totp_enabled = false`
/// until verified by [`enable_totp`].
pub async fn setup_totp(pool: &PgPool, user_id: &str) -> AppResult<TotpSetupResponse> {
    let user = fetch_user_by_id(pool, user_id)
        .await?
        .ok_or_else(|| AppError::not_found("ユーザーが見つかりません"))?;

    if user.totp_enabled {
        return Err(AppError::bad_request(
            "2段階認証（TOTP）はすでに有効です。再設定するには一度無効化してください。",
        ));
    }

    let secret = generate_totp_secret();
    let secret_enc = encrypt_secret(&secret)?;
    let backup_codes = generate_backup_codes(BACKUP_CODE_COUNT);
    let backup_hashes: Vec<String> = backup_codes
        .iter()
        .map(|code| hash_backup_code(user_id, code))
        .collect();

    sqlx::query(
        r#"
        UPDATE users
        SET totp_secret_enc = $2,
            totp_backup_hashes = $3,
            totp_enabled = FALSE,
            totp_last_used_step = NULL,
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(user_id)
    .bind(&secret_enc)
    .bind(&backup_hashes)
    .execute(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to store pending TOTP secret: {e}")))?;

    let account_label = user
        .username
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(&user.display_name);
    let otpauth_uri = build_otpauth_uri(account_label, &secret);
    let qr_svg = render_qr_svg(&otpauth_uri)?;

    Ok(TotpSetupResponse {
        secret,
        otpauth_uri,
        qr_svg,
        backup_codes,
    })
}

/// Confirm and enable TOTP 2FA by verifying a live 6-digit code against the pending secret.
pub async fn enable_totp(
    pool: &PgPool,
    user_id: &str,
    code: &str,
) -> AppResult<AuthStatusMessageResponse> {
    let user = fetch_user_by_id(pool, user_id)
        .await?
        .ok_or_else(|| AppError::not_found("ユーザーが見つかりません"))?;

    let Some(ref secret_enc) = user.totp_secret_enc else {
        return Err(AppError::bad_request(
            "先に「2段階認証を設定」を実行してQRコードを生成してください",
        ));
    };

    let secret = decrypt_secret(secret_enc)?;
    let Some(matched_step) = verify_totp_now_step(&secret, code) else {
        return Err(AppError::bad_request(
            "6桁の確認コードが正しくありません（端末の時刻同期もご確認ください）",
        ));
    };

    // Record the step used for activation so that same 30s code cannot be replayed on login.
    sqlx::query(
        "UPDATE users SET totp_enabled = TRUE, totp_last_used_step = $2, updated_at = now() WHERE id = $1",
    )
    .bind(user_id)
    .bind(matched_step)
    .execute(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to enable TOTP: {e}")))?;

    Ok(AuthStatusMessageResponse {
        ok: true,
        message: "2段階認証（TOTP）を有効化しました。".to_string(),
    })
}

/// Complete 2FA login with either a live 6-digit TOTP code OR a one-time backup recovery code.
pub async fn verify_2fa_code(
    pool: &PgPool,
    pending_token: &str,
    code: &str,
    user_agent: &str,
    ip_addr: &str,
) -> AppResult<(AuthLoginResponse, String)> {
    let pending_trimmed = pending_token.trim();
    if pending_trimmed.is_empty() || code.trim().is_empty() {
        return Err(AppError::bad_request(
            "認証トークンと確認コードを入力してください",
        ));
    }

    let pending_hash = sha256_hex(pending_trimmed);
    let pending_row: Option<(String, String)> = sqlx::query_as(
        r#"
        SELECT id, user_id
        FROM auth_pending_2fa
        WHERE token_hash = $1 AND expires_at > now()
        "#,
    )
    .bind(&pending_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to look up pending 2FA token: {e}")))?;

    let Some((pending_id, user_id)) = pending_row else {
        return Err(AppError::unauthorized(
            "2段階認証の有効期限が切れています。最初からログインし直してください。",
        ));
    };

    let user = fetch_user_by_id(pool, &user_id)
        .await?
        .ok_or_else(|| AppError::unauthorized("ユーザーが見つかりません"))?;

    if !user.totp_enabled {
        return Err(AppError::bad_request("2段階認証（TOTP）が有効ではありません"));
    }

    if let Some(wait) = SECOND_FACTOR_FAILURES.retry_after(&user.id) {
        return Err(too_many_attempts_error(wait));
    }

    let mut verified = false;
    let mut matched_totp_step: Option<i64> = None;
    let mut consumed_backup_idx: Option<usize> = None;

    if let Some(ref secret_enc) = user.totp_secret_enc {
        let secret = decrypt_secret(secret_enc)?;
        if let Some(step) = verify_totp_now_step(&secret, code) {
            // Fast pre-check against last used step before consuming the pending token.
            if user
                .totp_last_used_step
                .is_some_and(|last_step| step <= last_step)
            {
                return Err(AppError::unauthorized(
                    "この認証コードはすでに使用済みです。次のコードが生成されるまでお待ちください",
                ));
            }
            verified = true;
            matched_totp_step = Some(step);
        }
    }

    if !verified {
        if let Some(idx) = find_matching_backup_hash(&user.id, code, &user.totp_backup_hashes) {
            verified = true;
            consumed_backup_idx = Some(idx);
        }
    }

    if !verified {
        SECOND_FACTOR_FAILURES.record_failure(&user.id);
        // A 6-digit code must not be guessable by replaying one password login: burn the
        // pending token after a handful of misses so the password step has to be repeated.
        if PENDING_2FA_FAILURES.record_failure(&pending_hash) >= MAX_PENDING_2FA_ATTEMPTS {
            PENDING_2FA_FAILURES.reset(&pending_hash);
            delete_pending_2fa(pool, &pending_id).await?;
            return Err(AppError::unauthorized(
                "認証コードの試行回数が上限に達しました。最初からログインし直してください。",
            ));
        }
        return Err(AppError::unauthorized(
            "認証コードまたはバックアップコードが正しくありません",
        ));
    }
    SECOND_FACTOR_FAILURES.reset(&user.id);
    PENDING_2FA_FAILURES.reset(&pending_hash);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::internal(format!("Failed to begin 2FA commit: {e}")))?;

    if let Some(step) = matched_totp_step {
        // Atomically advance `totp_last_used_step` so two concurrent requests using the same
        // 30-second TOTP code can never both succeed.
        let claimed = sqlx::query(
            r#"
            UPDATE users
            SET totp_last_used_step = $2, updated_at = now()
            WHERE id = $1 AND (totp_last_used_step IS NULL OR totp_last_used_step < $2)
            "#,
        )
        .bind(&user.id)
        .bind(step)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::internal(format!("Failed to advance TOTP step: {e}")))?
        .rows_affected();
        if claimed == 0 {
            return Err(AppError::unauthorized(
                "この認証コードはすでに使用済みです。次のコードが生成されるまでお待ちください",
            ));
        }
    }

    // Consume the pending token: if a concurrent request already used it, stop here so
    // one password login can never yield two sessions.
    let consumed_pending = sqlx::query("DELETE FROM auth_pending_2fa WHERE id = $1")
        .bind(&pending_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::internal(format!("Failed to delete pending 2FA token: {e}")))?
        .rows_affected();
    if consumed_pending == 0 {
        return Err(AppError::unauthorized(
            "2段階認証の有効期限が切れています。最初からログインし直してください。",
        ));
    }

    if let Some(idx) = consumed_backup_idx {
        // `array_remove` on the stored hash keeps backup codes strictly one-time even when two
        // requests race with the same code.
        let consumed_hash = user.totp_backup_hashes[idx].clone();
        let consumed = sqlx::query(
            r#"
            UPDATE users
            SET totp_backup_hashes = array_remove(totp_backup_hashes, $2), updated_at = now()
            WHERE id = $1 AND $2 = ANY(totp_backup_hashes)
            "#,
        )
        .bind(&user.id)
        .bind(&consumed_hash)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::internal(format!("Failed to consume backup code: {e}")))?
        .rows_affected();
        if consumed == 0 {
            return Err(AppError::unauthorized(
                "認証コードまたはバックアップコードが正しくありません",
            ));
        }
    }

    tx.commit()
        .await
        .map_err(|e| AppError::internal(format!("Failed to commit 2FA verification: {e}")))?;

    let (user_info, session_token) = create_session(pool, &user.id, user_agent, ip_addr).await?;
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

/// Disable TOTP 2FA after verifying either the user's current password OR a valid TOTP/backup code.
pub async fn disable_totp(
    pool: &PgPool,
    user_id: &str,
    req: TotpDisableRequest,
) -> AppResult<AuthStatusMessageResponse> {
    let user = fetch_user_by_id(pool, user_id)
        .await?
        .ok_or_else(|| AppError::not_found("ユーザーが見つかりません"))?;

    if !user.totp_enabled {
        // Clear any abandoned pending secret cleanly.
        sqlx::query(
            "UPDATE users SET totp_secret_enc = NULL, totp_backup_hashes = '{}', updated_at = now() WHERE id = $1",
        )
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to clear pending TOTP state: {e}")))?;

        return Ok(AuthStatusMessageResponse {
            ok: true,
            message: "2段階認証（TOTP）は無効です。".to_string(),
        });
    }

    let provided_pw = req.password.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let provided_code = req.code.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if provided_pw.is_none() && provided_code.is_none() {
        return Err(AppError::bad_request(
            "2段階認証を無効化するには、現在のパスワードまたは6桁の認証コードを入力してください",
        ));
    }

    if let Some(wait) = REAUTH_FAILURES.retry_after(user_id) {
        return Err(too_many_attempts_error(wait));
    }

    let mut authorized = false;
    let mut matched_totp_step: Option<i64> = None;

    if let (Some(pw), Some(ref stored_hash)) = (provided_pw, &user.password_hash) {
        if verify_password(pw, stored_hash) {
            authorized = true;
        }
    }

    if !authorized {
        if let Some(code) = provided_code {
            if let Some(ref secret_enc) = user.totp_secret_enc {
                let secret = decrypt_secret(secret_enc)?;
                if let Some(step) = verify_totp_now_step(&secret, code) {
                    if user
                        .totp_last_used_step
                        .is_some_and(|last_step| step <= last_step)
                    {
                        return Err(AppError::bad_request(
                            "この認証コードはすでに使用済みです。次のコードが生成されるまでお待ちください",
                        ));
                    }
                    matched_totp_step = Some(step);
                    authorized = true;
                }
            }
            if !authorized && find_matching_backup_hash(user_id, code, &user.totp_backup_hashes).is_some()
            {
                authorized = true;
            }
        }
    }

    if !authorized {
        REAUTH_FAILURES.record_failure(user_id);
        return Err(AppError::bad_request(
            "パスワードまたは認証コードが正しくありません",
        ));
    }
    REAUTH_FAILURES.reset(user_id);

    let updated = if let Some(step) = matched_totp_step {
        sqlx::query(
            r#"
            UPDATE users
            SET totp_enabled = FALSE,
                totp_secret_enc = NULL,
                totp_backup_hashes = '{}',
                totp_last_used_step = NULL,
                updated_at = now()
            WHERE id = $1 AND (totp_last_used_step IS NULL OR totp_last_used_step < $2)
            "#,
        )
        .bind(user_id)
        .bind(step)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to disable TOTP: {e}")))?
        .rows_affected()
    } else {
        sqlx::query(
            r#"
            UPDATE users
            SET totp_enabled = FALSE,
                totp_secret_enc = NULL,
                totp_backup_hashes = '{}',
                totp_last_used_step = NULL,
                updated_at = now()
            WHERE id = $1
            "#,
        )
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to disable TOTP: {e}")))?
        .rows_affected()
    };

    if updated == 0 {
        return Err(AppError::bad_request(
            "この認証コードはすでに使用済みです。次のコードが生成されるまでお待ちください",
        ));
    }

    Ok(AuthStatusMessageResponse {
        ok: true,
        message: "2段階認証（TOTP）を無効化しました。".to_string(),
    })
}

/// Look up and verify a pending 2FA token, returning `(pending_id, user_id)` if still active.
pub async fn resolve_pending_2fa(pool: &PgPool, pending_token: &str) -> AppResult<(String, String)> {
    let trimmed = pending_token.trim();
    if trimmed.is_empty() {
        return Err(AppError::unauthorized("2段階認証トークンが無効です"));
    }
    let token_hash = sha256_hex(trimmed);
    let row: Option<(String, String)> = sqlx::query_as(
        r#"
        SELECT id, user_id
        FROM auth_pending_2fa
        WHERE token_hash = $1 AND expires_at > now()
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::internal(format!("Failed to query pending 2FA token: {e}")))?;

    row.ok_or_else(|| {
        AppError::unauthorized(
            "2段階認証の有効期限が切れています。最初からログインし直してください。",
        )
    })
}

/// Delete a consumed pending 2FA token.
pub async fn delete_pending_2fa(pool: &PgPool, pending_id: &str) -> AppResult<()> {
    sqlx::query("DELETE FROM auth_pending_2fa WHERE id = $1")
        .bind(pending_id)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("Failed to delete pending 2FA token: {e}")))?;
    Ok(())
}
