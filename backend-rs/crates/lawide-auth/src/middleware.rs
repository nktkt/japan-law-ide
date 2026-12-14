//! Axum authentication middleware and session cookie helpers.

use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, Method},
    middleware::Next,
    response::{IntoResponse, Response},
};
use axum_extra::extract::CookieJar;
use lawide_models::AppError;
use sqlx::PgPool;

use crate::service::{validate_session_token, SESSION_TTL_DAYS};

pub const SESSION_COOKIE_NAME: &str = "lawide_session";

/// Authenticated user identity attached to Axum request `Extensions` by
/// [`require_auth_middleware`].
#[derive(Debug, Clone)]
pub struct AuthUserContext {
    pub user_id: String,
    pub username: Option<String>,
    pub display_name: String,
    pub role: String,
    pub is_anonymous: bool,
}

impl AuthUserContext {
    /// Default user context attached when authentication is disabled (`LAWIDE_DISABLE_AUTH=1`).
    pub fn anonymous() -> Self {
        Self {
            user_id: "default".to_string(),
            username: Some("local".to_string()),
            display_name: "ローカルユーザー".to_string(),
            role: "admin".to_string(),
            is_anonymous: true,
        }
    }
}

/// Shared state passed to [`require_auth_middleware`] via `axum::middleware::from_fn_with_state`.
#[derive(Clone)]
pub struct AuthMiddlewareState {
    pub pool: PgPool,
    pub auth_enabled: bool,
}

impl AuthMiddlewareState {
    pub fn new(pool: PgPool, auth_enabled: bool) -> Self {
        Self { pool, auth_enabled }
    }
}

/// Extract the raw session token from the `lawide_session` Cookie header
/// (with optional `Authorization: Bearer <token>` fallback).
pub fn extract_session_token(headers: &HeaderMap) -> Option<String> {
    let jar = CookieJar::from_headers(headers);
    if let Some(cookie) = jar.get(SESSION_COOKIE_NAME) {
        let val = cookie.value().trim();
        if !val.is_empty() {
            return Some(val.to_string());
        }
    }

    if let Some(auth_hdr) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(bearer) = auth_hdr
            .strip_prefix("Bearer ")
            .or_else(|| auth_hdr.strip_prefix("bearer "))
        {
            let trimmed = bearer.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }

    None
}

/// Detect whether the request arrived via HTTPS (directly or behind a trusted reverse proxy).
pub fn is_https_request(headers: &HeaderMap) -> bool {
    is_https_request_with_proxy(headers, false)
}

/// Detect whether the request arrived via HTTPS, honoring `X-Forwarded-Proto` only when
/// `trust_proxy` is explicitly enabled (`LAWIDE_TRUST_PROXY=1`).
pub fn is_https_request_with_proxy(headers: &HeaderMap, trust_proxy: bool) -> bool {
    if trust_proxy {
        if let Some(proto) = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
        {
            if proto.trim().eq_ignore_ascii_case("https") {
                return true;
            }
        }
    }
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        if origin.trim().starts_with("https://") {
            return true;
        }
    }
    false
}

/// Format an `HttpOnly; SameSite=Strict; Path=/` Set-Cookie value for `lawide_session`.
pub fn build_session_set_cookie(raw_token: &str, secure: bool) -> String {
    let max_age = SESSION_TTL_DAYS * 86_400;
    if secure {
        format!(
            "{SESSION_COOKIE_NAME}={raw_token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={max_age}; Secure"
        )
    } else {
        format!(
            "{SESSION_COOKIE_NAME}={raw_token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={max_age}"
        )
    }
}

/// Format an expiring `Set-Cookie` header that clears `lawide_session`.
pub fn build_clear_session_cookie(secure: bool) -> String {
    if secure {
        format!("{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0; Secure")
    } else {
        format!("{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0")
    }
}

fn is_public_path(path: &str) -> bool {
    // Non-API routes (SPA HTML, /assets/*, favicon, etc.) are always publicly served.
    if path != "/api" && !path.starts_with("/api/") {
        return true;
    }
    // Health check & Auth endpoints are always accessible without a pre-existing session.
    path == "/api/health" || path == "/api/auth" || path.starts_with("/api/auth/")
}

/// Axum middleware enforcing session authentication on all protected `/api/*` routes.
///
/// - Always allows non-`/api/*` frontend/static routes, `/api/health`, `/api/auth/*`, and `OPTIONS`.
/// - When `auth_enabled == false` (`LAWIDE_DISABLE_AUTH=1`), attaches either the logged-in user
///   (if a valid cookie is present) or [`AuthUserContext::anonymous()`] and passes through.
/// - When `auth_enabled == true`, validates the `lawide_session` cookie against `auth_sessions`
///   (`expires_at > now()`), attaches [`AuthUserContext`] to `req.extensions()`, or returns
///   `401 {"detail": "Authentication required"}`.
pub async fn require_auth_middleware(
    State(state): State<AuthMiddlewareState>,
    mut req: Request,
    next: Next,
) -> Response {
    if req.method() == Method::OPTIONS {
        return next.run(req).await;
    }

    let path = req.uri().path();
    if is_public_path(path) {
        return next.run(req).await;
    }

    let token_opt = extract_session_token(req.headers());

    if !state.auth_enabled {
        let ctx = if let Some(ref tok) = token_opt {
            match validate_session_token(&state.pool, tok).await {
                Ok(Some(user)) => AuthUserContext {
                    user_id: user.id,
                    username: user.username,
                    display_name: user.display_name,
                    role: user.role,
                    is_anonymous: false,
                },
                _ => AuthUserContext::anonymous(),
            }
        } else {
            AuthUserContext::anonymous()
        };
        req.extensions_mut().insert(ctx);
        return next.run(req).await;
    }

    let Some(token) = token_opt else {
        return AppError::unauthorized("Authentication required").into_response();
    };

    match validate_session_token(&state.pool, &token).await {
        Ok(Some(user)) => {
            req.extensions_mut().insert(AuthUserContext {
                user_id: user.id,
                username: user.username,
                display_name: user.display_name,
                role: user.role,
                is_anonymous: false,
            });
            next.run(req).await
        }
        Ok(None) => AppError::unauthorized("Authentication required").into_response(),
        Err(err) => err.into_response(),
    }
}
