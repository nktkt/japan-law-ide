//! Comprehensive end-to-end PostgreSQL + Axum HTTP integration tests for `lawide-auth`.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    body::{to_bytes, Body},
    extract::Extension,
    http::{header, Request, StatusCode},
    middleware,
    routing::get,
    Json, Router,
};
use lawide_auth::{
    auth_router, require_auth_middleware,
    totp::totp_code_at,
    AuthMiddlewareState, AuthUserContext, SESSION_COOKIE_NAME,
};
use lawide_models::{
    AuthIssueKeyResponse, AuthLoginResponse, AuthSetupStatusResponse, AuthUserInfo,
    TotpSetupResponse, WebAuthnCredentialsResponse, WebAuthnStartResponse,
};
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tower::ServiceExt;

fn extract_db_name(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("postgres://")
        .or_else(|| trimmed.strip_prefix("postgresql://"))?;
    let idx = rest.find('/')?;
    let name = rest[idx + 1..]
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_matches('/');
    (!name.is_empty()).then(|| name.to_string())
}

fn resolve_safe_test_db_url() -> String {
    let url = std::env::var("LAWIDE_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("TEST_DATABASE_URL"))
        .or_else(|_| std::env::var("DATABASE_URL"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .expect(
            "Refusing to run destructive lawide-auth integration tests without LAWIDE_TEST_DATABASE_URL \
             (e.g. LAWIDE_TEST_DATABASE_URL=postgres://lawide:lawide@127.0.0.1:5433/lawide_test).",
        );

    let allow_destructive = std::env::var("LAWIDE_ALLOW_DESTRUCTIVE_TESTS")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    let db_name = extract_db_name(&url).unwrap_or_default().to_ascii_lowercase();
    let is_test = db_name.ends_with("_test")
        || db_name.ends_with("-test")
        || db_name.starts_with("test_")
        || db_name.starts_with("test-");
    assert!(
        allow_destructive || is_test,
        "Refusing to TRUNCATE non-test database `{db_name}`. Point LAWIDE_TEST_DATABASE_URL to a dedicated `*_test` database."
    );
    url
}

async fn connect_test_db() -> PgPool {
    let url = resolve_safe_test_db_url();
    PgPoolOptions::new()
        .max_connections(5)
        .connect(&url)
        .await
        .expect("Failed to connect to dedicated PostgreSQL test DB for lawide-auth tests")
}

async fn cleanup_auth_tables(pool: &PgPool) {
    sqlx::query(
        "TRUNCATE auth_pending_2fa, auth_sessions, webauthn_challenges, user_webauthn_credentials, auth_setup_keys, users CASCADE",
    )
    .execute(pool)
    .await
    .expect("Failed to clean auth tables");
}

fn build_test_app(pool: PgPool, auth_enabled: bool) -> Router {
    let mw_state = AuthMiddlewareState::new(pool.clone(), auth_enabled);

    Router::new()
        .route("/api/health", get(|| async { Json(json!({ "ok": true })) }))
        .route(
            "/api/protected",
            get(|Extension(ctx): Extension<AuthUserContext>| async move {
                Json(json!({
                    "user_id": ctx.user_id,
                    "username": ctx.username,
                    "is_anonymous": ctx.is_anonymous,
                }))
            }),
        )
        .route("/index.html", get(|| async { "<html>SPA</html>" }))
        .nest("/api/auth", auth_router(pool, auth_enabled))
        .layer(middleware::from_fn_with_state(
            mw_state,
            require_auth_middleware,
        ))
}

fn extract_cookie_value(resp: &axum::response::Response) -> Option<String> {
    for val in resp.headers().get_all(header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            let prefix = format!("{SESSION_COOKIE_NAME}=");
            if let Some(rest) = s.strip_prefix(&prefix) {
                let raw = rest.split(';').next().unwrap_or("");
                return Some(raw.to_string());
            }
        }
    }
    None
}

async fn send_req(
    app: &Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body_json: Option<Value>,
) -> (StatusCode, axum::http::HeaderMap, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8016")
        .header(header::USER_AGENT, "lawide-auth-test/1.0");

    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, format!("{SESSION_COOKIE_NAME}={c}"));
    }

    let req = if let Some(val) = body_json {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&val).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let parsed = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
    (status, headers, parsed)
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[tokio::test]
async fn test_full_auth_setup_password_totp_webauthn_lifecycle() {
    let pool = connect_test_db().await;
    cleanup_auth_tables(&pool).await;

    let result = run_full_lifecycle(&pool).await;

    // Always restore pristine auth tables regardless of assertion outcomes!
    cleanup_auth_tables(&pool).await;

    if let Err(err) = result {
        panic!("Auth integration test failed: {err}");
    }
}

async fn run_full_lifecycle(pool: &PgPool) -> Result<(), String> {
    let app = build_test_app(pool.clone(), true);

    // 1. Middleware checks: public paths allowed, protected /api/* -> 401
    let (status, _, _) = send_req(&app, "GET", "/api/health", None, None).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, _) = send_req(&app, "GET", "/index.html", None, None).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, body) = send_req(&app, "GET", "/api/protected", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["detail"], "Authentication required");

    // Disabled auth mode passes through with anonymous context
    let disabled_app = build_test_app(pool.clone(), false);
    let (status, _, body) = send_req(&disabled_app, "GET", "/api/protected", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["is_anonymous"], true);

    // 2. Initial setup status -> needs_setup: true, has_issued_key: false
    let (status, _, body) = send_req(&app, "GET", "/api/auth/setup-status", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let setup_status: AuthSetupStatusResponse = serde_json::from_value(body).unwrap();
    assert!(setup_status.needs_setup);
    assert!(!setup_status.has_issued_key);
    assert!(setup_status.auth_enabled);
    assert!(!setup_status.authenticated);
    assert!(setup_status.user.is_none());

    // 3. Issue setup key, then replace it (old key must become invalid)
    let (status, _, body) = send_req(&app, "POST", "/api/auth/setup/issue-key", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let first_key: AuthIssueKeyResponse = serde_json::from_value(body).unwrap();
    assert!(first_key.setup_key.starts_with("LAWIDE-"));
    assert!(first_key.key_hint.starts_with("LAWIDE-••••-"));

    let (status, _, body) = send_req(&app, "GET", "/api/auth/setup-status", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let setup_status: AuthSetupStatusResponse = serde_json::from_value(body).unwrap();
    assert!(setup_status.has_issued_key);

    let (status, _, body) = send_req(&app, "POST", "/api/auth/setup/issue-key", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let active_key: AuthIssueKeyResponse = serde_json::from_value(body).unwrap();
    assert_ne!(first_key.setup_key, active_key.setup_key);

    // Old replaced key must fail
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/setup/login-with-key",
        None,
        Some(json!({ "setup_key": first_key.setup_key })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 4. Log in with active setup key using lowercase + spaces (tolerant normalization)
    let messy_key = active_key.setup_key.to_lowercase().replace('-', "  ");
    let req = Request::builder()
        .method("POST")
        .uri("/api/auth/setup/login-with-key")
        .header(header::HOST, "127.0.0.1:8016")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(&json!({ "setup_key": messy_key })).unwrap(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let set_cookie_hdr = resp
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(set_cookie_hdr.contains("HttpOnly"));
    assert!(set_cookie_hdr.contains("SameSite=Strict"));
    assert!(set_cookie_hdr.contains("Path=/"));
    let session_cookie = extract_cookie_value(&resp).expect("session cookie missing");
    assert!(!session_cookie.is_empty());

    let body_bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let login_resp: AuthLoginResponse = serde_json::from_slice(&body_bytes).unwrap();
    assert!(login_resp.authenticated);
    assert!(!login_resp.requires_2fa);
    let initial_user = login_resp.user.expect("user missing");
    assert_eq!(initial_user.display_name, "管理者");
    assert_eq!(initial_user.role, "admin");
    assert!(!initial_user.setup_completed);
    assert!(!initial_user.has_password);

    // 5. Issuing another first-time setup key is now FORBIDDEN (403)
    let (status, _, _) = send_req(&app, "POST", "/api/auth/setup/issue-key", None, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Before setup_completed == true (no password set yet), the setup key still allows re-entry
    // so an admin cannot accidentally lock themselves out before setting a password.
    let (status, _, body) = send_req(
        &app,
        "POST",
        "/api/auth/setup/login-with-key",
        None,
        Some(json!({ "setup_key": active_key.setup_key })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["authenticated"], true);

    // Protected route now succeeds with session cookie
    let (status, _, body) =
        send_req(&app, "GET", "/api/protected", Some(&session_cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user_id"], initial_user.id);
    assert_eq!(body["is_anonymous"], false);

    // 6. Set initial username & password via PATCH /api/auth/profile
    // Reject short password (< 8 chars)
    let (status, _, _) = send_req(
        &app,
        "PATCH",
        "/api/auth/profile",
        Some(&session_cookie),
        Some(json!({ "username": "lawide_admin", "new_password": "short" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Reject invalid username
    let (status, _, _) = send_req(
        &app,
        "PATCH",
        "/api/auth/profile",
        Some(&session_cookie),
        Some(json!({ "username": "ab", "new_password": "StrongPassword!2026" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Valid initial setup (no current_password required when password_hash is NULL)
    let (status, _, body) = send_req(
        &app,
        "PATCH",
        "/api/auth/profile",
        Some(&session_cookie),
        Some(json!({
            "username": "lawide_admin",
            "display_name": "法律太郎",
            "new_password": "StrongPassword!2026"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let updated_user: AuthUserInfo = serde_json::from_value(body).unwrap();
    assert_eq!(updated_user.username.as_deref(), Some("lawide_admin"));
    assert_eq!(updated_user.display_name, "法律太郎");
    assert!(updated_user.has_password);
    assert!(updated_user.setup_completed);

    // Changing existing password without correct current_password must fail with 400
    let (status, _, _) = send_req(
        &app,
        "PATCH",
        "/api/auth/profile",
        Some(&session_cookie),
        Some(json!({
            "current_password": "WrongPassword!",
            "new_password": "NewPassword!2027"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Changing existing password WITH valid current_password succeeds, then restore password
    let (status, _, _) = send_req(
        &app,
        "PATCH",
        "/api/auth/profile",
        Some(&session_cookie),
        Some(json!({
            "current_password": "StrongPassword!2026",
            "new_password": "RotatedPassword!2027"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, _) = send_req(
        &app,
        "PATCH",
        "/api/auth/profile",
        Some(&session_cookie),
        Some(json!({
            "current_password": "RotatedPassword!2027",
            "new_password": "StrongPassword!2026"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Reusing initial setup key after setup_completed == true must fail (single-use!)
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/setup/login-with-key",
        None,
        Some(json!({ "setup_key": active_key.setup_key })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 7. Regenerate recovery key requires step-up re-auth once password is set,
    //    then works ONCE and is rejected on second attempt.
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/recovery-key/regenerate",
        Some(&session_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/recovery-key/regenerate",
        Some(&session_cookie),
        Some(json!({ "current_password": "wrong-step-up-password" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _, body) = send_req(
        &app,
        "POST",
        "/api/auth/recovery-key/regenerate",
        Some(&session_cookie),
        Some(json!({ "current_password": "StrongPassword!2026" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let recovery: AuthIssueKeyResponse = serde_json::from_value(body).unwrap();

    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/setup/login-with-key",
        None,
        Some(json!({ "setup_key": recovery.setup_key })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Second attempt with the same recovery key MUST fail
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/setup/login-with-key",
        None,
        Some(json!({ "setup_key": recovery.setup_key })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 8. Logout invalidates the session cookie
    let (status, headers, _) =
        send_req(&app, "POST", "/api/auth/logout", Some(&session_cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let clear_hdr = headers
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(clear_hdr.contains("Max-Age=0"));

    let (status, _, _) =
        send_req(&app, "GET", "/api/protected", Some(&session_cookie), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 9. Expired session check in PostgreSQL
    let expired_token = "expired-session-test-token";
    let expired_hash = lawide_auth::sha256_hex(expired_token);
    sqlx::query(
        r#"
        INSERT INTO auth_sessions (id, token_hash, user_id, expires_at)
        VALUES ('expired-sess-1', $1, $2, now() - INTERVAL '1 minute')
        "#,
    )
    .bind(&expired_hash)
    .bind(&updated_user.id)
    .execute(pool)
    .await
    .map_err(|e| format!("insert expired session: {e}"))?;

    let (status, _, _) = send_req(&app, "GET", "/api/protected", Some(expired_token), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 10. Password login (wrong password -> 401; right password -> 200 + cookie)
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(json!({ "username": "lawide_admin", "password": "wrong" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let req = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header(header::HOST, "127.0.0.1:8016")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(&json!({
                "username": "lawide_admin",
                "password": "StrongPassword!2026"
            }))
            .unwrap(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let session_cookie = extract_cookie_value(&resp).expect("login cookie missing");

    // 11. TOTP 2FA setup, enable, login 2FA, backup-code single-use consumption, disable
    let (status, _, body) =
        send_req(&app, "POST", "/api/auth/totp/setup", Some(&session_cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let totp_setup: TotpSetupResponse = serde_json::from_value(body).unwrap();
    assert!(!totp_setup.secret.is_empty());
    assert!(totp_setup.otpauth_uri.starts_with("otpauth://totp/LawIDE:lawide_admin?"));
    assert!(totp_setup.qr_svg.contains("<svg"));
    assert_eq!(totp_setup.backup_codes.len(), 8);

    // Invalid code rejected
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/totp/enable",
        Some(&session_cookie),
        Some(json!({ "code": "000000" })),
    )
    .await;
    // Extremely rare 1-in-1e6 collision guard
    let live_code = totp_code_at(&totp_setup.secret, now_unix_secs()).unwrap();
    if live_code != "000000" {
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    // Valid live RFC 6238 code enables TOTP
    let (status, _, body) = send_req(
        &app,
        "POST",
        "/api/auth/totp/enable",
        Some(&session_cookie),
        Some(json!({ "code": live_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    // Verify /api/auth/me reports totp_enabled: true
    let (status, _, body) =
        send_req(&app, "GET", "/api/auth/me", Some(&session_cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let me: AuthUserInfo = serde_json::from_value(body).unwrap();
    assert!(me.totp_enabled);

    // Logout, then password login must require 2FA
    let _ = send_req(&app, "POST", "/api/auth/logout", Some(&session_cookie), None).await;

    let (status, headers, body) = send_req(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(json!({
            "username": "lawide_admin",
            "password": "StrongPassword!2026"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers.get(header::SET_COOKIE).is_none());
    let pending_resp: AuthLoginResponse = serde_json::from_value(body).unwrap();
    assert!(!pending_resp.authenticated);
    assert!(pending_resp.requires_2fa);
    assert_eq!(pending_resp.methods, vec!["totp".to_string()]);
    let pending_token = pending_resp.pending_token.expect("pending_token missing");

    // Replaying the exact same TOTP code used during enable_totp within the same 30s window MUST fail!
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/login/verify-2fa",
        None,
        Some(json!({
            "pending_token": pending_token,
            "code": live_code
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Next time-step (+30s, within ±1 skew window) succeeds and advances `totp_last_used_step`
    let next_step_code = totp_code_at(&totp_setup.secret, now_unix_secs() + 30).unwrap();
    let req = Request::builder()
        .method("POST")
        .uri("/api/auth/login/verify-2fa")
        .header(header::HOST, "127.0.0.1:8016")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(&json!({
                "pending_token": pending_token,
                "code": next_step_code
            }))
            .unwrap(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let session_cookie = extract_cookie_value(&resp).expect("2fa session cookie missing");

    // Replaying that +30s code on a fresh login MUST also be rejected!
    let (_, _, body_replay) = send_req(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(json!({
            "username": "lawide_admin",
            "password": "StrongPassword!2026"
        })),
    )
    .await;
    let pending_replay = serde_json::from_value::<AuthLoginResponse>(body_replay)
        .unwrap()
        .pending_token
        .unwrap();
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/login/verify-2fa",
        None,
        Some(json!({
            "pending_token": pending_replay,
            "code": next_step_code
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Test one-time backup recovery code consumption!
    let _ = send_req(&app, "POST", "/api/auth/logout", Some(&session_cookie), None).await;
    let (_, _, body) = send_req(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(json!({
            "username": "lawide_admin",
            "password": "StrongPassword!2026"
        })),
    )
    .await;
    let p2: AuthLoginResponse = serde_json::from_value(body).unwrap();
    let pending_2 = p2.pending_token.unwrap();

    let backup_0 = &totp_setup.backup_codes[0];
    let (status, _, body) = send_req(
        &app,
        "POST",
        "/api/auth/login/verify-2fa",
        None,
        Some(json!({ "pending_token": pending_2, "code": backup_0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["authenticated"], true);

    // Reusing the SAME backup code must now fail!
    let (_, _, body) = send_req(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(json!({
            "username": "lawide_admin",
            "password": "StrongPassword!2026"
        })),
    )
    .await;
    let p3: AuthLoginResponse = serde_json::from_value(body).unwrap();
    let pending_3 = p3.pending_token.unwrap();

    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/login/verify-2fa",
        None,
        Some(json!({ "pending_token": pending_3, "code": backup_0 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Second unused backup code still succeeds
    let req = Request::builder()
        .method("POST")
        .uri("/api/auth/login/verify-2fa")
        .header(header::HOST, "127.0.0.1:8016")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(&json!({
                "pending_token": pending_3,
                "code": totp_setup.backup_codes[1]
            }))
            .unwrap(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let session_cookie = extract_cookie_value(&resp).expect("backup login cookie missing");

    // Disable TOTP (wrong password -> 400; correct password -> 200)
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/totp/disable",
        Some(&session_cookie),
        Some(json!({ "password": "wrong" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, body) = send_req(
        &app,
        "POST",
        "/api/auth/totp/disable",
        Some(&session_cookie),
        Some(json!({ "password": "StrongPassword!2026" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    // 12. WebAuthn challenge generation requires step-up re-auth when password is set
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/webauthn/register/start",
        Some(&session_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/webauthn/register/start",
        Some(&session_cookie),
        Some(json!({ "current_password": "wrong-password" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _, body) = send_req(
        &app,
        "POST",
        "/api/auth/webauthn/register/start",
        Some(&session_cookie),
        Some(json!({ "current_password": "StrongPassword!2026" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let wa_start: WebAuthnStartResponse = serde_json::from_value(body).unwrap();
    assert!(!wa_start.challenge_id.is_empty());
    assert!(wa_start.public_key.get("challenge").is_some());
    assert_eq!(wa_start.public_key["rp"]["id"], "localhost");
    assert_eq!(wa_start.public_key["user"]["name"], "lawide_admin");

    let (status, _, body) = send_req(
        &app,
        "GET",
        "/api/auth/webauthn/credentials",
        Some(&session_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let creds: WebAuthnCredentialsResponse = serde_json::from_value(body).unwrap();
    assert!(creds.credentials.is_empty());

    // Starting WebAuthn login with 0 registered credentials returns clean 400
    let (status, _, _) = send_req(
        &app,
        "POST",
        "/api/auth/webauthn/login/start",
        None,
        Some(json!({ "username": "lawide_admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Deleting unknown credential returns 404
    let (status, _, _) = send_req(
        &app,
        "DELETE",
        "/api/auth/webauthn/credentials/does-not-exist",
        Some(&session_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Verify WebAuthn credential list / rename / delete & 2FA method advertisement on a DB row
    sqlx::query(
        r#"
        INSERT INTO user_webauthn_credentials
            (id, user_id, credential_id, label, passkey_json, transports)
        VALUES ('wa-test-1', $1, 'dummy-cred-id', 'YubiKey 5C', '{}'::jsonb, ARRAY['usb', 'nfc'])
        "#,
    )
    .bind(&updated_user.id)
    .execute(pool)
    .await
    .map_err(|e| format!("insert dummy webauthn cred: {e}"))?;

    let (status, _, body) =
        send_req(&app, "GET", "/api/auth/me", Some(&session_cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let me_with_key: AuthUserInfo = serde_json::from_value(body).unwrap();
    assert_eq!(me_with_key.webauthn_count, 1);

    // Password login now requires 2FA with "webauthn" method
    let (status, _, body) = send_req(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(json!({
            "username": "lawide_admin",
            "password": "StrongPassword!2026"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let wa_2fa: AuthLoginResponse = serde_json::from_value(body).unwrap();
    assert!(wa_2fa.requires_2fa);
    assert_eq!(wa_2fa.methods, vec!["webauthn".to_string()]);

    // Rename & delete credential
    let (status, _, body) = send_req(
        &app,
        "PATCH",
        "/api/auth/webauthn/credentials/wa-test-1",
        Some(&session_cookie),
        Some(json!({ "label": "YubiKey 5C NFC (メイン)" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["label"], "YubiKey 5C NFC (メイン)");

    let (status, _, body) = send_req(
        &app,
        "DELETE",
        "/api/auth/webauthn/credentials/wa-test-1",
        Some(&session_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    let (status, _, body) = send_req(
        &app,
        "GET",
        "/api/auth/webauthn/credentials",
        Some(&session_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let empty_creds: WebAuthnCredentialsResponse = serde_json::from_value(body).unwrap();
    assert!(empty_creds.credentials.is_empty());

    Ok(())
}
