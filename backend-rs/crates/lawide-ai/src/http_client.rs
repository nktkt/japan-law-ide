//! Shared `reqwest::Client` builder with custom CA bundle support (`SSL_CERT_FILE`,
//! `CURL_CA_BUNDLE`, `REQUESTS_CA_BUNDLE`, `NODE_EXTRA_CA_CERTS`, `CARGO_HTTP_CAINFO`).
//!
//! Because `reqwest` with `rustls-tls` (`webpki-roots`) ignores environment CA bundle
//! variables by default, explicitly loading PEM certificates from those variables ensures
//! outbound HTTPS works seamlessly behind corporate or sandbox HTTPS proxies.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use lawide_models::is_blocked_outbound_ip;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// Maximum buffered response body for non-streaming LLM JSON responses (4 MiB).
pub const MAX_LLM_JSON_BODY_BYTES: usize = 4 * 1024 * 1024;
/// Maximum buffered response body for upstream error responses (64 KiB).
pub const MAX_LLM_ERROR_BODY_BYTES: usize = 64 * 1024;
/// Maximum buffered response body for Global Law API responses (4 MiB).
pub const MAX_GLOBAL_LAW_BODY_BYTES: usize = 4 * 1024 * 1024;

const CA_ENV_VARS: &[&str] = &[
    "SSL_CERT_FILE",
    "CURL_CA_BUNDLE",
    "REQUESTS_CA_BUNDLE",
    "NODE_EXTRA_CA_CERTS",
    "CARGO_HTTP_CAINFO",
];

/// Load additional trusted root CA certificates from standard CA bundle environment variables.
pub fn load_extra_ca_certs() -> Vec<reqwest::Certificate> {
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut certs: Vec<reqwest::Certificate> = Vec::new();

    for var in CA_ENV_VARS {
        let Ok(raw) = std::env::var(var) else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        if !seen_paths.insert(path.clone()) {
            continue;
        }
        let Ok(pem_bytes) = std::fs::read(&path) else {
            tracing::warn!(env_var = var, path = %path.display(), "CA bundle file could not be read");
            continue;
        };
        match reqwest::Certificate::from_pem_bundle(&pem_bytes) {
            Ok(mut bundle) => {
                tracing::debug!(
                    env_var = var,
                    path = %path.display(),
                    count = bundle.len(),
                    "loaded custom root CA certificates"
                );
                certs.append(&mut bundle);
            }
            Err(_) => match reqwest::Certificate::from_pem(&pem_bytes) {
                Ok(cert) => certs.push(cert),
                Err(err) => {
                    tracing::warn!(
                        env_var = var,
                        path = %path.display(),
                        error = %err,
                        "failed to parse PEM certificate from CA bundle"
                    );
                }
            },
        }
    }

    certs
}

/// DNS resolver that refuses to hand out link-local / cloud-metadata addresses.
///
/// URL validation can only inspect the *name* in a base URL; a hostname that resolves (or is
/// later re-pointed) to `169.254.169.254` would otherwise still reach the instance-metadata
/// service. Filtering at resolution time closes that gap for every outbound request.
#[derive(Debug, Default, Clone, Copy)]
pub struct MetadataGuardResolver;

impl Resolve for MetadataGuardResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let resolved = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let allowed: Vec<SocketAddr> = resolved
                .filter(|addr| !is_blocked_outbound_ip(addr.ip()))
                .collect();
            if allowed.is_empty() {
                return Err(format!(
                    "refusing to connect to {host}: it resolves only to link-local / metadata addresses"
                )
                .into());
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

/// Build a `reqwest::Client` configured with timeout, User-Agent, optional loopback `no_proxy()`,
/// and any extra root CA certificates specified via environment variables.
///
/// `follow_redirects = false` must be used for clients that attach credentials: reqwest only
/// strips `Authorization` / `Cookie` on cross-host redirects, so provider key headers such as
/// `x-api-key` / `x-goog-api-key` would follow a redirect to another host, and a redirect is
/// also a way around base-URL validation.
pub fn build_http_client(
    timeout: Duration,
    user_agent: &str,
    no_proxy: bool,
    follow_redirects: bool,
) -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(user_agent)
        .dns_resolver(Arc::new(MetadataGuardResolver));

    if !follow_redirects {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }

    if no_proxy {
        builder = builder.no_proxy();
    }

    for cert in load_extra_ca_certs() {
        builder = builder.add_root_certificate(cert);
    }

    builder.build().expect("failed to build reqwest client")
}

/// Read an upstream HTTP response body as UTF-8 text while strictly enforcing `max_bytes`
/// so a runaway or malicious endpoint cannot exhaust server memory.
pub async fn read_response_text_limited(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<String, String> {
    if let Some(len) = resp.content_length() {
        if len > max_bytes as u64 {
            return Err(format!(
                "Upstream response too large ({len} bytes, limit {max_bytes} bytes)"
            ));
        }
    }

    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("Failed reading upstream response: {e}"))?;
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(format!(
                "Upstream response exceeded size limit ({max_bytes} bytes)"
            ));
        }
        buf.extend_from_slice(&chunk);
    }

    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Read at most `MAX_LLM_ERROR_BODY_BYTES` of an upstream error body, truncating cleanly
/// instead of buffering arbitrarily large payloads.
pub async fn read_error_body_snippet(resp: reqwest::Response) -> String {
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    while let Some(Ok(chunk)) = stream.next().await {
        let remaining = MAX_LLM_ERROR_BODY_BYTES.saturating_sub(buf.len());
        if remaining == 0 {
            break;
        }
        let take = chunk.len().min(remaining);
        buf.extend_from_slice(&chunk[..take]);
        if buf.len() >= MAX_LLM_ERROR_BODY_BYTES {
            break;
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}
