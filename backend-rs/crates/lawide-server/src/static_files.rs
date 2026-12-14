//! CORS configuration, `/assets` static serving, safe root static files, and SPA fallback.

use std::path::{Path, PathBuf};

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderValue, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use lawide_models::AppError;
use tower_http::cors::{AllowHeaders, CorsLayer};

use crate::config::CORS_ORIGINS;

/// Build a CORS layer allowing only the given exact origins (see
/// [`crate::config::ServerConfig::trusted_origins`]).
pub fn build_cors_layer_for<I>(origins: I) -> CorsLayer
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    let origins: Vec<HeaderValue> = origins
        .into_iter()
        .filter_map(|o| HeaderValue::from_str(o.as_ref()).ok())
        .collect();

    CorsLayer::new()
        .allow_origin(origins)
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
            Method::HEAD,
        ])
        .allow_headers(AllowHeaders::mirror_request())
}

/// Build a CORS layer allowing the built-in local dev & prod origins.
pub fn build_cors_layer() -> CorsLayer {
    build_cors_layer_for(CORS_ORIGINS)
}

/// Determine a clean `Content-Type` header for static files served from `frontend/dist`.
fn guess_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("json") => "application/json; charset=utf-8",
        Some("txt") => "text/plain; charset=utf-8",
        Some("xml") => "application/xml; charset=utf-8",
        Some("webmanifest") => "application/manifest+json; charset=utf-8",
        _ => "application/octet-stream",
    }
}

async fn read_static_file_response(path: &Path) -> Response {
    match tokio::fs::read(path).await {
        Ok(bytes) => {
            let content_type = guess_content_type(path);
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, content_type)
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(_) => AppError::NotFound("File not found".to_string()).into_response(),
    }
}

/// Fallback handler matching Python `backend/app/main.py` `serve_spa`:
/// - Any unknown `/api` or `/api/*` path -> `404 {"detail": "API endpoint not found"}`
/// - Missing `frontend/dist` -> `404 {"detail": "Frontend build not found..."}`
/// - Existing static files directly inside `frontend/dist` (e.g. `/favicon.svg`) -> served safely
///   with strict canonical path containment (rejecting traversal with `400 {"detail": "Invalid path"}`)
/// - Any other client-side route -> serves `frontend/dist/index.html`
///
/// Core SPA & static-file serving helper usable both from `Router::fallback` and tests.
pub async fn serve_spa_dir(frontend_dist_dir: &Path, uri: &Uri) -> Response {
    let raw_path = uri.path();
    let decoded = match urlencoding::decode(raw_path) {
        Ok(cow) => cow.into_owned(),
        Err(_) => return AppError::BadRequest("Invalid path encoding".to_string()).into_response(),
    };
    let trimmed = decoded.trim_start_matches('/');

    if trimmed == "api" || trimmed.starts_with("api/") {
        return AppError::NotFound("API endpoint not found".to_string()).into_response();
    }

    if !frontend_dist_dir.is_dir() {
        return AppError::NotFound(
            "Frontend build not found (run `npm run build` in frontend/)".to_string(),
        )
        .into_response();
    }

    // Reject obvious traversal or control/backslash tricks before touching the filesystem
    if !trimmed.is_empty() {
        if trimmed.contains('\\')
            || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
            || trimmed.split('/').any(|seg| seg == "..")
        {
            return AppError::BadRequest("Invalid path".to_string()).into_response();
        }

        if let Ok(canon_dist) = tokio::fs::canonicalize(frontend_dist_dir).await {
            let joined = canon_dist.join(trimmed);
            if let Ok(canon_candidate) = tokio::fs::canonicalize(&joined).await {
                if !canon_candidate.starts_with(&canon_dist) {
                    return AppError::BadRequest("Invalid path".to_string()).into_response();
                }
                if canon_candidate.is_file() {
                    return read_static_file_response(&canon_candidate).await;
                }
            }
        }
    }

    let index_html = frontend_dist_dir.join("index.html");
    if index_html.is_file() {
        return read_static_file_response(&index_html).await;
    }

    AppError::NotFound("index.html not found".to_string()).into_response()
}

pub async fn spa_fallback(State(frontend_dist_dir): State<PathBuf>, uri: Uri) -> Response {
    serve_spa_dir(&frontend_dist_dir, &uri).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use tokio::net::TcpListener;

    async fn spawn_spa(dist: PathBuf) -> String {
        let app = Router::new().fallback(spa_fallback).with_state(dist);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn test_spa_fallback_and_security() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<html>SPA</html>").unwrap();
        std::fs::write(dir.path().join("favicon.svg"), "<svg/>").unwrap();

        let base = spawn_spa(dir.path().to_path_buf()).await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();

        // Unknown /api/* -> 404 JSON
        let r_api = client.get(format!("{base}/api/nope")).send().await.unwrap();
        assert_eq!(r_api.status(), 404);
        let v: serde_json::Value = r_api.json().await.unwrap();
        assert_eq!(v["detail"], "API endpoint not found");

        // Root static file -> 200 with image/svg+xml
        let r_svg = client.get(format!("{base}/favicon.svg")).send().await.unwrap();
        assert_eq!(r_svg.status(), 200);
        assert_eq!(
            r_svg.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/svg+xml"
        );
        assert_eq!(r_svg.text().await.unwrap(), "<svg/>");

        // SPA client route -> 200 index.html
        let r_spa = client
            .get(format!("{base}/law/act/1947/049"))
            .send()
            .await
            .unwrap();
        assert_eq!(r_spa.status(), 200);
        assert_eq!(r_spa.text().await.unwrap(), "<html>SPA</html>");

        // Percent-encoded traversal (`%2f` is not collapsed by WHATWG URL parser) -> 400
        let r_trav = client
            .get(format!("{base}/..%2f..%2fetc%2fpasswd"))
            .send()
            .await
            .unwrap();
        assert_eq!(r_trav.status(), 400);

        // Raw socket traversal (`curl --path-as-is` equivalent: `GET /../../etc/passwd`) -> 400
        let addr_str = base.strip_prefix("http://").unwrap();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr_str).await.unwrap();
        stream
            .write_all(b"GET /../../etc/passwd HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut resp_buf = String::new();
        stream.read_to_string(&mut resp_buf).await.unwrap();
        assert!(
            resp_buf.starts_with("HTTP/1.1 400"),
            "expected HTTP 400 for raw traversal, got: {resp_buf}"
        );
    }
}
