//! HTTP hardening layers for `lawide-server`:
//!
//! - [`request_guard_middleware`] — `Host` header allow-list (DNS-rebinding defence) and
//!   `Origin` / `Sec-Fetch-Site` validation for state-changing requests (CSRF defence).
//! - [`security_headers_middleware`] — Content-Security-Policy and friends on every response,
//!   plus `Cache-Control: no-store` for `/api/*`.

use std::net::IpAddr;

use axum::{
    extract::{Request, State},
    http::{
        header::{self, HeaderName, HeaderValue},
        HeaderMap, Method,
    },
    middleware::Next,
    response::{IntoResponse, Response},
};
use lawide_models::AppError;

/// Content-Security-Policy for the bundled SPA.
///
/// - Scripts: same-origin bundles only (no inline script, no `eval`).
/// - Styles / fonts: same-origin only. Fonts are bundled (`@fontsource`), so no third-party
///   origin is contacted; React applies `style={{..}}` through the CSSOM, which CSP allows
///   without `'unsafe-inline'`.
/// - Images: same-origin, `data:` (inline SVG / QR code) and `blob:` (exports).
/// - Network: same-origin API only, which also blocks exfiltration via `fetch`/`<img>` beacons
///   injected through untrusted Markdown (LLM output, third-party law data).
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; \
script-src 'self'; \
style-src 'self'; \
font-src 'self' data:; \
img-src 'self' data: blob:; \
connect-src 'self'; \
worker-src 'self' blob:; \
object-src 'none'; \
base-uri 'self'; \
form-action 'self'; \
frame-ancestors 'none'";

const PERMISSIONS_POLICY: &str = "accelerometer=(), camera=(), geolocation=(), gyroscope=(), \
magnetometer=(), microphone=(), payment=(), usb=(), \
publickey-credentials-get=(self), publickey-credentials-create=(self)";

/// Configuration for [`request_guard_middleware`].
#[derive(Debug, Clone, Default)]
pub struct RequestGuardConfig {
    /// Extra host names (lower-case, no port) accepted in the `Host` header in addition to
    /// IP literals and `localhost`. An entry starting with `.` also matches sub-domains.
    allowed_hosts: Vec<String>,
    /// `true` when `LAWIDE_ALLOWED_HOSTS` contains `*` (host validation disabled).
    allow_any_host: bool,
    /// Normalised (`scheme://host[:port]`, lower-case) origins trusted for cross-origin
    /// state-changing requests (CORS dev origins + `LAWIDE_ALLOWED_ORIGINS`).
    trusted_origins: Vec<String>,
}

impl RequestGuardConfig {
    pub fn new<H, O>(allowed_hosts: H, trusted_origins: O) -> Self
    where
        H: IntoIterator,
        H::Item: AsRef<str>,
        O: IntoIterator,
        O::Item: AsRef<str>,
    {
        let mut hosts = Vec::new();
        let mut allow_any_host = false;
        for raw in allowed_hosts {
            let h = raw.as_ref().trim().trim_end_matches('.').to_ascii_lowercase();
            if h.is_empty() {
                continue;
            }
            if h == "*" {
                allow_any_host = true;
            } else {
                hosts.push(h);
            }
        }

        let trusted_origins = trusted_origins
            .into_iter()
            .filter_map(|o| normalize_origin(o.as_ref()))
            .collect();

        Self {
            allowed_hosts: hosts,
            allow_any_host,
            trusted_origins,
        }
    }

    /// Whether `hostname` (no port) may appear in the `Host` header.
    ///
    /// IP literals are always accepted: a DNS-rebinding attack necessarily presents the
    /// attacker's *domain name* in `Host`, never the victim's IP address.
    pub fn is_host_allowed(&self, hostname: &str) -> bool {
        if self.allow_any_host {
            return true;
        }
        let host = hostname.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() {
            return false;
        }
        if host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .is_ok()
        {
            return true;
        }
        if host == "localhost" || host.ends_with(".localhost") {
            return true;
        }
        self.allowed_hosts.iter().any(|allowed| {
            if let Some(suffix) = allowed.strip_prefix('.') {
                host == suffix || host.ends_with(allowed.as_str())
            } else {
                host == *allowed
            }
        })
    }

    fn is_trusted_origin(&self, normalized_origin: &str) -> bool {
        self.trusted_origins.iter().any(|o| o == normalized_origin)
    }
}

/// Normalise an origin into lower-case `scheme://host[:port]` (default ports removed).
/// Returns `None` for `null`, non-HTTP(S) schemes, or anything carrying a path/userinfo.
pub fn normalize_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let lower = trimmed.to_ascii_lowercase();
    let (scheme, rest) = lower.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    if rest.is_empty()
        || rest
            .bytes()
            .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b'\\') || b <= 0x20 || b == 0x7f)
    {
        return None;
    }
    let authority = strip_default_port(scheme, rest);
    let (host, _port) = split_host_port(authority)?;
    if host.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

fn strip_default_port<'a>(scheme: &str, authority: &'a str) -> &'a str {
    let default_suffix = match scheme {
        "http" => ":80",
        "https" => ":443",
        _ => return authority,
    };
    match authority.strip_suffix(default_suffix) {
        // Do not mistake the tail of a bare IPv6 literal for a port.
        Some(stripped) if !stripped.is_empty() && (stripped.ends_with(']') || !stripped.contains(':')) => {
            stripped
        }
        _ => authority,
    }
}

/// Split `host[:port]` / `[v6]:port` into `(host, port)`. `None` when malformed.
fn split_host_port(authority: &str) -> Option<(&str, Option<&str>)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &authority[..end + 2];
        let tail = &rest[end + 1..];
        return match tail.strip_prefix(':') {
            Some(port) if is_port(port) => Some((host, Some(port))),
            None if tail.is_empty() => Some((host, None)),
            _ => None,
        };
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if is_port(port) && !host.contains(':') => Some((host, Some(port))),
        Some(_) => None,
        None => Some((authority, None)),
    }
}

fn is_port(s: &str) -> bool {
    !s.is_empty() && s.len() <= 5 && s.bytes().all(|b| b.is_ascii_digit())
}

/// The request authority: `Host` header (HTTP/1.x) or `:authority` (HTTP/2), lower-cased.
/// `Ok(None)` when the client sent neither; `Err(())` when the header is not valid text.
fn request_authority(req: &Request) -> Result<Option<String>, ()> {
    if let Some(raw) = req.headers().get(header::HOST) {
        let text = raw.to_str().map_err(|_| ())?.trim();
        if text.is_empty() {
            return Err(());
        }
        return Ok(Some(text.to_ascii_lowercase()));
    }
    Ok(req
        .uri()
        .authority()
        .map(|a| a.as_str().to_ascii_lowercase()))
}

fn is_state_changing(method: &Method) -> bool {
    !matches!(
        *method,
        Method::GET | Method::HEAD | Method::OPTIONS | Method::TRACE
    )
}

/// Does `origin` (already normalised) denote the same host/port as the request authority?
fn origin_matches_authority(origin: &str, authority: &str) -> bool {
    let Some((scheme, origin_authority)) = origin.split_once("://") else {
        return false;
    };
    origin_authority == strip_default_port(scheme, authority)
}

fn forbidden(detail: &str) -> Response {
    AppError::forbidden(detail).into_response()
}

/// Decide whether a state-changing request was initiated by a foreign web origin (CSRF).
///
/// 1. `Sec-Fetch-Site` is set by the browser and cannot be forged by page script. `same-origin`
///    (a page of the very origin the request is addressed to) and `none` (direct user action)
///    are accepted. This stays correct behind proxies that rewrite `Host`, such as the Vite dev
///    server or a reverse proxy.
/// 2. Otherwise `Origin` must equal the request's own origin or a trusted origin.
/// 3. Without `Origin`, only requests the browser itself labels as cross-origin are refused;
///    non-browser clients send neither header and are not exposed to CSRF.
fn is_cross_origin_write(
    cfg: &RequestGuardConfig,
    authority: Option<&str>,
    headers: &HeaderMap,
) -> bool {
    let fetch_site = headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim().to_ascii_lowercase());
    if matches!(fetch_site.as_deref(), Some("same-origin" | "none")) {
        return false;
    }

    if let Some(raw_origin) = headers.get(header::ORIGIN) {
        let allowed = raw_origin
            .to_str()
            .ok()
            .and_then(normalize_origin)
            .is_some_and(|origin| {
                cfg.is_trusted_origin(&origin)
                    || authority.is_some_and(|a| origin_matches_authority(&origin, a))
            });
        return !allowed;
    }

    matches!(fetch_site.as_deref(), Some("cross-site" | "same-site"))
}

/// Reject requests whose `Host` is not an expected name (DNS rebinding) and state-changing
/// requests initiated by a foreign web origin (CSRF).
///
/// Non-browser clients (no `Origin` / `Sec-Fetch-Site` header) are unaffected.
pub async fn request_guard_middleware(
    State(cfg): State<RequestGuardConfig>,
    req: Request,
    next: Next,
) -> Response {
    let authority = match request_authority(&req) {
        Ok(a) => a,
        Err(()) => return AppError::bad_request("Invalid Host header").into_response(),
    };

    if let Some(ref authority) = authority {
        let hostname = match split_host_port(authority) {
            Some((host, _)) => host,
            None => return AppError::bad_request("Invalid Host header").into_response(),
        };
        if !cfg.is_host_allowed(hostname) {
            tracing::warn!(host = %authority, "blocked request with disallowed Host header");
            return forbidden(
                "Host not allowed. Add it to LAWIDE_ALLOWED_HOSTS to serve this hostname.",
            );
        }
    }

    if is_state_changing(req.method())
        && is_cross_origin_write(&cfg, authority.as_deref(), req.headers())
    {
        tracing::warn!(
            origin = ?req.headers().get(header::ORIGIN),
            path = %req.uri().path(),
            "blocked cross-origin state-changing request"
        );
        return forbidden("Cross-origin request blocked");
    }

    next.run(req).await
}

fn set_if_absent(headers: &mut HeaderMap, name: HeaderName, value: &'static str) {
    if !headers.contains_key(&name) {
        headers.insert(name, HeaderValue::from_static(value));
    }
}

/// Attach defensive response headers to every response.
pub async fn security_headers_middleware(req: Request, next: Next) -> Response {
    let is_api = {
        let path = req.uri().path();
        path == "/api" || path.starts_with("/api/")
    };
    let is_https = req
        .headers()
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"));

    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();

    set_if_absent(
        headers,
        header::CONTENT_SECURITY_POLICY,
        CONTENT_SECURITY_POLICY,
    );
    set_if_absent(headers, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set_if_absent(headers, header::X_FRAME_OPTIONS, "DENY");
    set_if_absent(headers, header::REFERRER_POLICY, "no-referrer");
    set_if_absent(
        headers,
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    );
    set_if_absent(
        headers,
        HeaderName::from_static("cross-origin-resource-policy"),
        "same-origin",
    );
    set_if_absent(
        headers,
        HeaderName::from_static("permissions-policy"),
        PERMISSIONS_POLICY,
    );
    if is_api {
        // API payloads carry credentials-equivalent material (setup keys, TOTP secrets,
        // session-bound data) and must never be written to shared or disk caches.
        set_if_absent(headers, header::CACHE_CONTROL, "no-store");
    }
    if is_https {
        set_if_absent(
            headers,
            header::STRICT_TRANSPORT_SECURITY,
            "max-age=31536000; includeSubDomains",
        );
    }

    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request as HttpRequest, StatusCode},
        middleware,
        routing::{get, post},
        Router,
    };
    use tower::ServiceExt;

    fn app(cfg: RequestGuardConfig) -> Router {
        Router::new()
            .route("/api/thing", get(|| async { "read" }).post(|| async { "written" }))
            .route("/api/other", post(|| async { "written" }))
            .route("/", get(|| async { "<html></html>" }))
            .layer(middleware::from_fn_with_state(cfg, request_guard_middleware))
            .layer(middleware::from_fn(security_headers_middleware))
    }

    fn default_cfg() -> RequestGuardConfig {
        RequestGuardConfig::new(
            Vec::<String>::new(),
            ["http://localhost:5173", "http://127.0.0.1:5173"],
        )
    }

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, HeaderMap) {
        let mut builder = HttpRequest::builder().method(method).uri(uri);
        for (k, v) in headers {
            builder = builder.header(*k, *v);
        }
        let resp = app
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        (resp.status(), resp.headers().clone())
    }

    #[test]
    fn normalizes_origins() {
        assert_eq!(
            normalize_origin("HTTP://LocalHost:8000/").as_deref(),
            Some("http://localhost:8000")
        );
        assert_eq!(
            normalize_origin("https://law.example.com:443").as_deref(),
            Some("https://law.example.com")
        );
        assert_eq!(
            normalize_origin("http://[::1]:8000").as_deref(),
            Some("http://[::1]:8000")
        );
        assert_eq!(normalize_origin("null"), None);
        assert_eq!(normalize_origin("file://"), None);
        assert_eq!(normalize_origin("chrome-extension://abcdef"), None);
        assert_eq!(normalize_origin("http://evil.example/path"), None);
        assert_eq!(normalize_origin("http://user@localhost:8000"), None);
        assert_eq!(normalize_origin("http://localhost:80:80"), None);
    }

    #[test]
    fn host_allow_list() {
        let cfg = default_cfg();
        assert!(cfg.is_host_allowed("localhost"));
        assert!(cfg.is_host_allowed("LOCALHOST"));
        assert!(cfg.is_host_allowed("app.localhost"));
        assert!(cfg.is_host_allowed("127.0.0.1"));
        assert!(cfg.is_host_allowed("192.168.1.20"));
        assert!(cfg.is_host_allowed("[::1]"));
        assert!(!cfg.is_host_allowed("evil.example"));
        assert!(!cfg.is_host_allowed("localhost.evil.example"));
        assert!(!cfg.is_host_allowed("127.0.0.1.nip.io"));
        assert!(!cfg.is_host_allowed(""));

        let custom = RequestGuardConfig::new(["Law.Example.com", ".corp.example"], [""; 0]);
        assert!(custom.is_host_allowed("law.example.com"));
        assert!(custom.is_host_allowed("a.corp.example"));
        assert!(custom.is_host_allowed("corp.example"));
        assert!(!custom.is_host_allowed("evilcorp.example"));
        assert!(!custom.is_host_allowed("other.example.com"));

        let any = RequestGuardConfig::new(["*"], [""; 0]);
        assert!(any.is_host_allowed("anything.example"));
    }

    #[tokio::test]
    async fn blocks_dns_rebinding_hosts() {
        let app = app(default_cfg());

        let (st, _) = call(&app, "GET", "/api/thing", &[("host", "127.0.0.1:8000")]).await;
        assert_eq!(st, StatusCode::OK);
        let (st, _) = call(&app, "GET", "/api/thing", &[("host", "localhost:8000")]).await;
        assert_eq!(st, StatusCode::OK);
        let (st, _) = call(&app, "GET", "/api/thing", &[("host", "[::1]:8000")]).await;
        assert_eq!(st, StatusCode::OK);
        // No Host at all (non-browser client) is tolerated.
        let (st, _) = call(&app, "GET", "/api/thing", &[]).await;
        assert_eq!(st, StatusCode::OK);

        let (st, _) = call(&app, "GET", "/api/thing", &[("host", "rebind.evil.example:8000")]).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        let (st, _) = call(&app, "GET", "/", &[("host", "rebind.evil.example")]).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        let (st, _) = call(&app, "GET", "/api/thing", &[("host", "localhost:80:80")]).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn blocks_cross_origin_state_changes() {
        let app = app(default_cfg());
        let host = ("host", "localhost:8000");

        // Same-origin browser POST.
        let (st, _) = call(&app, "POST", "/api/thing", &[host, ("origin", "http://localhost:8000")]).await;
        assert_eq!(st, StatusCode::OK);
        // Trusted dev origin (Vite) POST.
        let (st, _) = call(&app, "POST", "/api/thing", &[host, ("origin", "http://localhost:5173")]).await;
        assert_eq!(st, StatusCode::OK);
        // Non-browser client without Origin.
        let (st, _) = call(&app, "POST", "/api/thing", &[host]).await;
        assert_eq!(st, StatusCode::OK);
        // HTTPS origin behind a TLS-terminating proxy that preserves Host.
        let proxied = app_with_host("law.example.com");
        let (st, _) = call(
            &proxied,
            "POST",
            "/api/thing",
            &[("host", "law.example.com"), ("origin", "https://law.example.com")],
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        // Foreign site, same-site-but-different-port page, sandboxed/opaque origin.
        for origin in [
            "https://evil.example",
            "http://localhost:3000",
            "http://127.0.0.1:8000",
            "null",
        ] {
            let (st, _) = call(&app, "POST", "/api/thing", &[host, ("origin", origin)]).await;
            assert_eq!(st, StatusCode::FORBIDDEN, "origin {origin} must be blocked");
        }
        for method in ["PUT", "PATCH", "DELETE"] {
            let (st, _) = call(&app, method, "/api/thing", &[host, ("origin", "https://evil.example")]).await;
            assert_eq!(st, StatusCode::FORBIDDEN, "{method} must be blocked");
        }
        // Fetch-metadata fallback when Origin is missing.
        for site in ["cross-site", "same-site"] {
            let (st, _) = call(&app, "POST", "/api/thing", &[host, ("sec-fetch-site", site)]).await;
            assert_eq!(st, StatusCode::FORBIDDEN, "sec-fetch-site {site} must be blocked");
        }
        let (st, _) = call(&app, "POST", "/api/thing", &[host, ("sec-fetch-site", "same-origin")]).await;
        assert_eq!(st, StatusCode::OK);

        // Browser-attested same-origin request through a proxy that rewrites Host
        // (Vite dev server on a non-default port, reverse proxy).
        let (st, _) = call(
            &app,
            "POST",
            "/api/thing",
            &[
                ("host", "127.0.0.1:8000"),
                ("origin", "http://localhost:5174"),
                ("sec-fetch-site", "same-origin"),
            ],
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        // The same Origin without the browser's same-origin attestation stays blocked,
        // and a cross-site label is never overridden by a matching Origin claim elsewhere.
        for site in ["cross-site", "same-site"] {
            let (st, _) = call(
                &app,
                "POST",
                "/api/thing",
                &[
                    ("host", "127.0.0.1:8000"),
                    ("origin", "http://localhost:5174"),
                    ("sec-fetch-site", site),
                ],
            )
            .await;
            assert_eq!(st, StatusCode::FORBIDDEN, "{site} from untrusted origin");
        }

        // Safe methods are never subject to the Origin check.
        let (st, _) = call(&app, "GET", "/api/thing", &[host, ("origin", "https://evil.example")]).await;
        assert_eq!(st, StatusCode::OK);
    }

    fn app_with_host(host: &str) -> Router {
        app(RequestGuardConfig::new([host], [""; 0]))
    }

    #[tokio::test]
    async fn sets_security_headers() {
        let app = app(default_cfg());

        let (st, h) = call(&app, "GET", "/", &[("host", "localhost:8000")]).await;
        assert_eq!(st, StatusCode::OK);
        let csp = h.get("content-security-policy").unwrap().to_str().unwrap();
        assert!(csp.contains("script-src 'self'"));
        assert!(csp.contains("frame-ancestors 'none'"));
        assert!(csp.contains("object-src 'none'"));
        assert!(!csp.contains("unsafe-eval"));
        assert_eq!(h.get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(h.get("x-frame-options").unwrap(), "DENY");
        assert_eq!(h.get("referrer-policy").unwrap(), "no-referrer");
        assert_eq!(h.get("cross-origin-opener-policy").unwrap(), "same-origin");
        assert!(h.get("permissions-policy").is_some());
        assert!(h.get("cache-control").is_none());
        assert!(h.get("strict-transport-security").is_none());

        let (_, h) = call(
            &app,
            "GET",
            "/api/thing",
            &[("host", "localhost:8000"), ("x-forwarded-proto", "https")],
        )
        .await;
        assert_eq!(h.get("cache-control").unwrap(), "no-store");
        assert!(h.get("strict-transport-security").is_some());

        // Rejections carry the headers too.
        let (st, h) = call(&app, "GET", "/api/thing", &[("host", "evil.example")]).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        assert_eq!(h.get("x-content-type-options").unwrap(), "nosniff");
    }
}
