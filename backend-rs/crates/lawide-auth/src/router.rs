//! Axum HTTP router exposing all `/api/auth/*` endpoints.

use std::net::SocketAddr;

use axum::{
    body::Bytes,
    extract::{ConnectInfo, Extension, Path, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use chrono::Utc;
use lawide_models::{
    AppError, AppResult, AuthIssueKeyResponse, AuthLoginRequest, AuthProfileUpdateRequest,
    AuthSetupLoginRequest, AuthSetupStatusResponse, AuthStatusMessageResponse, AuthStepUpRequest,
    AuthUserInfo, AuthVerify2faRequest, TotpConfirmRequest, TotpDisableRequest, TotpSetupResponse,
    WebAuthnCredentialInfo, WebAuthnCredentialsResponse, WebAuthnFinishRequest,
    WebAuthnRenameRequest, WebAuthnStartRequest, WebAuthnStartResponse,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use sqlx::PgPool;

use crate::middleware::{
    build_clear_session_cookie, build_session_set_cookie, extract_session_token,
    is_https_request_with_proxy,
};
use crate::service::{self, UserRow};
use crate::webauthn;

/// Environment variable that re-enables issuing the first-time setup key to non-loopback
/// clients (e.g. when the very first setup has to be done through a reverse proxy).
pub const ALLOW_REMOTE_SETUP_ENV: &str = "LAWIDE_ALLOW_REMOTE_SETUP";

/// Environment variable opting into trusting reverse-proxy forwarding headers
/// (`X-Forwarded-For`, `X-Real-IP`, `X-Forwarded-Proto`) for session client IP / scheme detection.
/// Off by default so untrusted clients cannot spoof their recorded IP or force Secure cookies.
pub const TRUST_PROXY_ENV: &str = "LAWIDE_TRUST_PROXY";

#[derive(Clone)]
struct AuthRouterState {
    pool: PgPool,
    auth_enabled: bool,
    allow_remote_setup: bool,
    trust_proxy: bool,
}

fn env_flag_enabled(key: &str) -> bool {
    std::env::var(key)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false)
}

/// Whether a request for the first-time setup key demonstrably originates from this machine.
///
/// The setup key turns whoever receives it into the administrator, so by default it is only
/// handed to loopback clients. A request relayed by a reverse proxy (any forwarding header)
/// is treated as remote because the real client address is not the loopback peer.
/// `peer == None` means the router is driven in-process without a TCP peer (tests).
fn is_local_setup_request(peer: Option<SocketAddr>, headers: &HeaderMap) -> bool {
    let Some(addr) = peer else {
        return true;
    };
    let forwarded = ["x-forwarded-for", "x-real-ip", "forwarded"]
        .iter()
        .any(|name| headers.contains_key(*name));
    addr.ip().to_canonical().is_loopback() && !forwarded
}

fn extract_client_meta(
    peer: Option<SocketAddr>,
    headers: &HeaderMap,
    trust_proxy: bool,
) -> (String, String) {
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let peer_ip = peer.map(|addr| addr.ip().to_canonical().to_string());
    let forwarded_ip = if trust_proxy {
        headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .or_else(|| headers.get("x-real-ip").and_then(|v| v.to_str().ok()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    } else {
        None
    };

    let ip = forwarded_ip
        .or(peer_ip)
        .unwrap_or_else(|| "127.0.0.1".to_string());
    (ua, ip)
}

fn extract_origin_meta(
    headers: &HeaderMap,
    trust_proxy: bool,
) -> (Option<&str>, Option<&str>, Option<&str>) {
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let proto = if trust_proxy {
        headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
    } else {
        None
    };
    (origin, host, proto)
}

fn parse_optional_json<T: DeserializeOwned + Default>(body: &Bytes) -> AppResult<T> {
    if body.is_empty() || body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(T::default());
    }
    serde_json::from_slice(body)
        .map_err(|e| AppError::bad_request(format!("Invalid JSON body: {e}")))
}

fn json_with_cookie<T: Serialize>(body: T, cookie_header: &str) -> Response {
    let mut resp = (StatusCode::OK, Json(body)).into_response();
    if let Ok(val) = HeaderValue::from_str(cookie_header) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    resp
}

async fn require_authenticated_user(
    state: &AuthRouterState,
    headers: &HeaderMap,
) -> AppResult<UserRow> {
    let token = extract_session_token(headers)
        .ok_or_else(|| AppError::unauthorized("Authentication required"))?;
    service::validate_session_token(&state.pool, &token)
        .await?
        .ok_or_else(|| AppError::unauthorized("Authentication required"))
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

async fn handle_setup_status(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
) -> AppResult<Json<AuthSetupStatusResponse>> {
    let token = extract_session_token(&headers);
    let resp = service::get_setup_status(&state.pool, token.as_deref(), state.auth_enabled).await?;
    Ok(Json(resp))
}

async fn handle_issue_setup_key(
    State(state): State<AuthRouterState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
) -> AppResult<Json<AuthIssueKeyResponse>> {
    let peer_addr = peer.map(|Extension(ConnectInfo(addr))| addr);
    if !state.allow_remote_setup && !is_local_setup_request(peer_addr, &headers) {
        tracing::warn!(
            peer = ?peer_addr,
            "refused to issue the first-time setup key to a non-local client"
        );
        return Err(AppError::forbidden(
            "初回セットアップキーは、サーバーを実行している端末（localhost）からのみ発行できます。リモートから初期設定を行う場合は LAWIDE_ALLOW_REMOTE_SETUP=1 を設定して再起動してください。",
        ));
    }
    let resp = service::issue_setup_key(&state.pool).await?;
    Ok(Json(resp))
}

async fn handle_login_with_setup_key(
    State(state): State<AuthRouterState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(req): Json<AuthSetupLoginRequest>,
) -> AppResult<Response> {
    let peer_addr = peer.map(|Extension(ConnectInfo(addr))| addr);
    let (ua, ip) = extract_client_meta(peer_addr, &headers, state.trust_proxy);
    let (resp, session_token) =
        service::login_with_setup_key(&state.pool, &req.setup_key, &ua, &ip).await?;
    let cookie = build_session_set_cookie(
        &session_token,
        is_https_request_with_proxy(&headers, state.trust_proxy),
    );
    Ok(json_with_cookie(resp, &cookie))
}

async fn handle_regenerate_recovery_key(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<AuthIssueKeyResponse>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let req: AuthStepUpRequest = parse_optional_json(&body)?;
    service::verify_step_up_reauth(
        &state.pool,
        &user,
        req.current_password.as_deref(),
        req.totp_code.as_deref(),
    )
    .await?;
    let resp = service::regenerate_recovery_key(&state.pool, &user.id).await?;
    Ok(Json(resp))
}

async fn handle_login_password(
    State(state): State<AuthRouterState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(req): Json<AuthLoginRequest>,
) -> AppResult<Response> {
    let peer_addr = peer.map(|Extension(ConnectInfo(addr))| addr);
    let (ua, ip) = extract_client_meta(peer_addr, &headers, state.trust_proxy);
    let (resp, session_token_opt) = service::login_password(&state.pool, req, &ua, &ip).await?;
    if let Some(session_token) = session_token_opt {
        let cookie = build_session_set_cookie(
            &session_token,
            is_https_request_with_proxy(&headers, state.trust_proxy),
        );
        Ok(json_with_cookie(resp, &cookie))
    } else {
        Ok((StatusCode::OK, Json(resp)).into_response())
    }
}

async fn handle_verify_2fa(
    State(state): State<AuthRouterState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(req): Json<AuthVerify2faRequest>,
) -> AppResult<Response> {
    let peer_addr = peer.map(|Extension(ConnectInfo(addr))| addr);
    let (ua, ip) = extract_client_meta(peer_addr, &headers, state.trust_proxy);
    let (resp, session_token) =
        service::verify_2fa_code(&state.pool, &req.pending_token, &req.code, &ua, &ip).await?;
    let cookie = build_session_set_cookie(
        &session_token,
        is_https_request_with_proxy(&headers, state.trust_proxy),
    );
    Ok(json_with_cookie(resp, &cookie))
}

async fn handle_logout(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
) -> AppResult<Response> {
    if let Some(token) = extract_session_token(&headers) {
        let _ = service::revoke_session(&state.pool, &token).await;
    }
    let clear_cookie =
        build_clear_session_cookie(is_https_request_with_proxy(&headers, state.trust_proxy));
    let body = AuthStatusMessageResponse {
        ok: true,
        message: "ログアウトしました。".to_string(),
    };
    Ok(json_with_cookie(body, &clear_cookie))
}

async fn handle_me(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
) -> AppResult<Json<AuthUserInfo>> {
    if let Some(token) = extract_session_token(&headers) {
        if let Some(user) = service::validate_session_token(&state.pool, &token).await? {
            let webauthn_count = service::count_webauthn_credentials(&state.pool, &user.id).await?;
            return Ok(Json(service::user_row_to_info(&user, webauthn_count)));
        }
    }

    if !state.auth_enabled {
        return Ok(Json(AuthUserInfo {
            id: "default".to_string(),
            username: Some("local".to_string()),
            display_name: "ローカルユーザー".to_string(),
            role: "admin".to_string(),
            has_password: false,
            totp_enabled: false,
            webauthn_count: 0,
            setup_completed: true,
            created_at: Utc::now().to_rfc3339(),
        }));
    }

    Err(AppError::unauthorized("Authentication required"))
}

async fn handle_update_profile(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
    Json(req): Json<AuthProfileUpdateRequest>,
) -> AppResult<Json<AuthUserInfo>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let password_changed = req.new_password.as_deref().is_some_and(|p| !p.is_empty());
    let info = service::update_profile(&state.pool, &user.id, req).await?;
    if password_changed {
        // A password change must lock out every other (possibly stolen) session.
        let current_token = extract_session_token(&headers);
        let revoked =
            service::revoke_other_sessions(&state.pool, &user.id, current_token.as_deref())
                .await?;
        if revoked > 0 {
            tracing::info!(user_id = %user.id, revoked, "revoked other sessions after password change");
        }
    }
    Ok(Json(info))
}

async fn handle_totp_setup(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
) -> AppResult<Json<TotpSetupResponse>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let resp = service::setup_totp(&state.pool, &user.id).await?;
    Ok(Json(resp))
}

async fn handle_totp_enable(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
    Json(req): Json<TotpConfirmRequest>,
) -> AppResult<Json<AuthStatusMessageResponse>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let resp = service::enable_totp(&state.pool, &user.id, &req.code).await?;
    Ok(Json(resp))
}

async fn handle_totp_disable(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<AuthStatusMessageResponse>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let req: TotpDisableRequest = parse_optional_json(&body)?;
    let resp = service::disable_totp(&state.pool, &user.id, req).await?;
    Ok(Json(resp))
}

async fn handle_webauthn_list(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
) -> AppResult<Json<WebAuthnCredentialsResponse>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let resp = webauthn::list_credentials(&state.pool, &user.id).await?;
    Ok(Json(resp))
}

async fn handle_webauthn_rename(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<WebAuthnRenameRequest>,
) -> AppResult<Json<WebAuthnCredentialInfo>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let info = webauthn::rename_credential(&state.pool, &user.id, &id, &req.label).await?;
    Ok(Json(info))
}

async fn handle_webauthn_delete(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> AppResult<Json<AuthStatusMessageResponse>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let resp = webauthn::delete_credential(&state.pool, &user.id, &id).await?;
    Ok(Json(resp))
}

async fn handle_webauthn_register_start(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<WebAuthnStartResponse>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let req: WebAuthnStartRequest = parse_optional_json(&body)?;
    service::verify_step_up_reauth(
        &state.pool,
        &user,
        req.current_password.as_deref(),
        req.totp_code.as_deref(),
    )
    .await?;
    let (origin, host, proto) = extract_origin_meta(&headers, state.trust_proxy);
    let resp = webauthn::start_register(&state.pool, &user, origin, host, proto).await?;
    Ok(Json(resp))
}

async fn handle_webauthn_register_finish(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
    Json(req): Json<WebAuthnFinishRequest>,
) -> AppResult<Json<WebAuthnCredentialInfo>> {
    let user = require_authenticated_user(&state, &headers).await?;
    let (origin, host, proto) = extract_origin_meta(&headers, state.trust_proxy);
    let info = webauthn::finish_register(
        &state.pool,
        &user.id,
        &req.challenge_id,
        req.label.as_deref(),
        req.credential,
        origin,
        host,
        proto,
    )
    .await?;
    Ok(Json(info))
}

async fn handle_webauthn_login_start(
    State(state): State<AuthRouterState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<WebAuthnStartResponse>> {
    let req: WebAuthnStartRequest = parse_optional_json(&body)?;
    let (origin, host, proto) = extract_origin_meta(&headers, state.trust_proxy);
    let resp = webauthn::start_login(
        &state.pool,
        req.username.as_deref(),
        req.pending_token.as_deref(),
        origin,
        host,
        proto,
    )
    .await?;
    Ok(Json(resp))
}

async fn handle_webauthn_login_finish(
    State(state): State<AuthRouterState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(req): Json<WebAuthnFinishRequest>,
) -> AppResult<Response> {
    let peer_addr = peer.map(|Extension(ConnectInfo(addr))| addr);
    let (origin, host, proto) = extract_origin_meta(&headers, state.trust_proxy);
    let (ua, ip) = extract_client_meta(peer_addr, &headers, state.trust_proxy);
    let (resp, session_token) = webauthn::finish_login(
        &state.pool,
        &req.challenge_id,
        req.pending_token.as_deref(),
        req.credential,
        origin,
        host,
        proto,
        &ua,
        &ip,
    )
    .await?;
    let cookie = build_session_set_cookie(
        &session_token,
        is_https_request_with_proxy(&headers, state.trust_proxy),
    );
    Ok(json_with_cookie(resp, &cookie))
}

// ---------------------------------------------------------------------------
// Public Router Builders
// ---------------------------------------------------------------------------

/// Build the relative auth sub-router meant to be mounted at `/api/auth` via
/// `router.nest("/api/auth", lawide_auth::router::auth_router(pool, auth_enabled))`.
pub fn auth_router(pool: PgPool, auth_enabled: bool) -> Router {
    let state = AuthRouterState {
        pool,
        auth_enabled,
        allow_remote_setup: env_flag_enabled(ALLOW_REMOTE_SETUP_ENV),
        trust_proxy: env_flag_enabled(TRUST_PROXY_ENV),
    };

    Router::new()
        .route("/setup-status", get(handle_setup_status))
        .route("/setup/issue-key", post(handle_issue_setup_key))
        .route("/setup/login-with-key", post(handle_login_with_setup_key))
        .route(
            "/recovery-key/regenerate",
            post(handle_regenerate_recovery_key),
        )
        .route("/login", post(handle_login_password))
        .route("/login/verify-2fa", post(handle_verify_2fa))
        .route("/logout", post(handle_logout))
        .route("/me", get(handle_me))
        .route("/profile", patch(handle_update_profile))
        .route("/totp/setup", post(handle_totp_setup))
        .route("/totp/enable", post(handle_totp_enable))
        .route("/totp/disable", post(handle_totp_disable))
        .route("/webauthn/credentials", get(handle_webauthn_list))
        .route(
            "/webauthn/credentials/{id}",
            patch(handle_webauthn_rename).delete(handle_webauthn_delete),
        )
        .route(
            "/webauthn/register/start",
            post(handle_webauthn_register_start),
        )
        .route(
            "/webauthn/register/finish",
            post(handle_webauthn_register_finish),
        )
        .route("/webauthn/login/start", post(handle_webauthn_login_start))
        .route("/webauthn/login/finish", post(handle_webauthn_login_finish))
        .with_state(state)
}

/// Convenience wrapper that nests [`auth_router`] under `/api/auth` directly so a parent
/// router can mount it via `.merge(lawide_auth::router::auth_api_router(pool, auth_enabled))`.
pub fn auth_api_router(pool: PgPool, auth_enabled: bool) -> Router {
    Router::new().nest("/api/auth", auth_router(pool, auth_enabled))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (k, v) in pairs {
            map.insert(*k, HeaderValue::from_static(v));
        }
        map
    }

    #[test]
    fn setup_key_is_only_issued_to_local_clients() {
        let none = headers(&[]);
        let loopback_v4: SocketAddr = "127.0.0.1:50000".parse().unwrap();
        let loopback_v6: SocketAddr = "[::1]:50000".parse().unwrap();
        let mapped_v4: SocketAddr = "[::ffff:127.0.0.1]:50000".parse().unwrap();
        let lan: SocketAddr = "192.168.1.50:50000".parse().unwrap();
        let public: SocketAddr = "203.0.113.9:50000".parse().unwrap();

        assert!(is_local_setup_request(None, &none));
        assert!(is_local_setup_request(Some(loopback_v4), &none));
        assert!(is_local_setup_request(Some(loopback_v6), &none));
        assert!(is_local_setup_request(Some(mapped_v4), &none));
        assert!(!is_local_setup_request(Some(lan), &none));
        assert!(!is_local_setup_request(Some(public), &none));

        // Relayed through a local reverse proxy: the real client is not the loopback peer.
        for name in ["x-forwarded-for", "x-real-ip", "forwarded"] {
            let relayed = headers(&[(name, "203.0.113.9")]);
            assert!(!is_local_setup_request(Some(loopback_v4), &relayed), "{name}");
        }
    }

    #[test]
    fn client_ip_ignores_spoofed_forwarded_headers_unless_trusted() {
        let peer: SocketAddr = "192.168.1.42:54321".parse().unwrap();
        let spoofed = headers(&[
            ("x-forwarded-for", "203.0.113.99, 10.0.0.1"),
            ("x-real-ip", "198.51.100.7"),
        ]);

        // Default (`trust_proxy = false`): must record the real TCP peer, ignoring headers.
        let (_, ip_untrusted) = extract_client_meta(Some(peer), &spoofed, false);
        assert_eq!(ip_untrusted, "192.168.1.42");

        // Explicit opt-in (`trust_proxy = true`): reads the first X-Forwarded-For hop.
        let (_, ip_trusted) = extract_client_meta(Some(peer), &spoofed, true);
        assert_eq!(ip_trusted, "203.0.113.99");
    }
}
