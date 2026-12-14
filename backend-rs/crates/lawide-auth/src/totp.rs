//! RFC 6238 TOTP (30-second step, 6 digits, HMAC-SHA1, ±1 step skew),
//! inline SVG QR code rendering, and one-time backup recovery codes.

use std::time::{SystemTime, UNIX_EPOCH};

use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use lawide_models::{AppError, AppResult};
use qrcode::render::svg;
use qrcode::QrCode;
use rand::rngs::OsRng;
use rand::RngCore;
use sha1::Sha1;

use crate::crypto::{constant_time_eq, generate_unambiguous_code, sha256_hex};

pub const TOTP_PERIOD_SECS: u64 = 30;
pub const TOTP_DIGITS: u32 = 6;
pub const TOTP_SKEW_STEPS: i64 = 1;
pub const TOTP_ISSUER: &str = "LawIDE";
pub const BACKUP_CODE_COUNT: usize = 8;

type HmacSha1 = Hmac<Sha1>;

/// Generate a 160-bit (20-byte) RFC 4226 / RFC 6238 secret encoded as unpadded Base32.
pub fn generate_totp_secret() -> String {
    let mut raw = [0u8; 20];
    OsRng.fill_bytes(&mut raw);
    BASE32_NOPAD.encode(&raw)
}

/// Decode a Base32 TOTP secret (case-insensitive, tolerant of spaces and trailing `=`).
pub fn decode_base32_secret(secret_base32: &str) -> AppResult<Vec<u8>> {
    let cleaned: String = secret_base32
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '=' && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if cleaned.is_empty() {
        return Err(AppError::bad_request("Empty TOTP secret"));
    }
    BASE32_NOPAD
        .decode(cleaned.as_bytes())
        .map_err(|_| AppError::internal("Invalid Base32 TOTP secret"))
}

/// Compute the 6-digit RFC 4226 HOTP code for an arbitrary counter.
pub fn hotp_code(secret_bytes: &[u8], counter: u64) -> AppResult<String> {
    let mut mac = HmacSha1::new_from_slice(secret_bytes)
        .map_err(|_| AppError::internal("Failed to initialize HMAC-SHA1"))?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();

    let offset = (digest[digest.len() - 1] & 0x0f) as usize;
    let bin_code: u32 = (((digest[offset] & 0x7f) as u32) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);

    let modulo = 10u32.pow(TOTP_DIGITS);
    Ok(format!("{:06}", bin_code % modulo))
}

/// Compute the 6-digit RFC 6238 TOTP code at `unix_secs`.
pub fn totp_code_at(secret_base32: &str, unix_secs: u64) -> AppResult<String> {
    let secret_bytes = decode_base32_secret(secret_base32)?;
    let counter = unix_secs / TOTP_PERIOD_SECS;
    hotp_code(&secret_bytes, counter)
}

/// Normalize a user-supplied 6-digit TOTP code (strips spaces/hyphens).
pub fn normalize_totp_code(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect()
}

/// Verify a 6-digit TOTP code at `unix_secs` with ±1 time-step (±30s) clock skew tolerance,
/// returning the matched 30-second time-step counter for replay prevention.
pub fn verify_totp_at_step(secret_base32: &str, code: &str, unix_secs: u64) -> Option<i64> {
    let normalized = normalize_totp_code(code);
    if normalized.len() != TOTP_DIGITS as usize || !normalized.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let Ok(secret_bytes) = decode_base32_secret(secret_base32) else {
        return None;
    };

    let base_counter = (unix_secs / TOTP_PERIOD_SECS) as i64;
    for delta in -TOTP_SKEW_STEPS..=TOTP_SKEW_STEPS {
        let counter = base_counter + delta;
        if counter < 0 {
            continue;
        }
        if let Ok(expected) = hotp_code(&secret_bytes, counter as u64) {
            if constant_time_eq(expected.as_bytes(), normalized.as_bytes()) {
                return Some(counter);
            }
        }
    }
    None
}

/// Verify a 6-digit TOTP code at `unix_secs` with ±1 time-step (±30s) clock skew tolerance.
pub fn verify_totp_at(secret_base32: &str, code: &str, unix_secs: u64) -> bool {
    verify_totp_at_step(secret_base32, code, unix_secs).is_some()
}

/// Verify a 6-digit TOTP code against current wall-clock UTC time, returning the matched step.
pub fn verify_totp_now_step(secret_base32: &str, code: &str) -> Option<i64> {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    verify_totp_at_step(secret_base32, code, now_secs)
}

/// Verify a 6-digit TOTP code against current wall-clock UTC time.
pub fn verify_totp_now(secret_base32: &str, code: &str) -> bool {
    verify_totp_now_step(secret_base32, code).is_some()
}

/// Build a standard `otpauth://totp/...` provisioning URI.
pub fn build_otpauth_uri(account_name: &str, secret_base32: &str) -> String {
    let trimmed = account_name.trim();
    let account = if trimmed.is_empty() { "admin" } else { trimmed };
    let encoded_account = urlencoding::encode(account);
    format!(
        "otpauth://totp/{TOTP_ISSUER}:{encoded_account}?secret={secret_base32}&issuer={TOTP_ISSUER}&digits={TOTP_DIGITS}&period={TOTP_PERIOD_SECS}"
    )
}

/// Render a crisp inline SVG QR code with pure Rust (`qrcode` crate, zero raster deps).
pub fn render_qr_svg(data: &str) -> AppResult<String> {
    let code = QrCode::new(data.as_bytes())
        .map_err(|e| AppError::internal(format!("Failed to generate QR code: {e}")))?;
    let xml = code
        .render::<svg::Color>()
        .min_dimensions(220, 220)
        .quiet_zone(true)
        .dark_color(svg::Color("#0f172a"))
        .light_color(svg::Color("#ffffff"))
        .build();
    Ok(xml)
}

/// Generate `count` one-time backup recovery codes formatted as `XXXX-XXXX`.
pub fn generate_backup_codes(count: usize) -> Vec<String> {
    (0..count)
        .map(|_| {
            let body = generate_unambiguous_code(8);
            format!("{}-{}", &body[0..4], &body[4..8])
        })
        .collect()
}

/// Normalize a user-entered backup recovery code (case-insensitive, hyphen/space tolerant).
pub fn normalize_backup_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Salted SHA-256 digest of a one-time backup recovery code scoped to `user_id`.
pub fn hash_backup_code(user_id: &str, code: &str) -> String {
    let normalized = normalize_backup_code(code);
    sha256_hex(&format!("lawide-backup:{user_id}:{normalized}"))
}

/// Check if `code` matches any stored backup hash and return the matching index.
pub fn find_matching_backup_hash(user_id: &str, code: &str, stored_hashes: &[String]) -> Option<usize> {
    let normalized = normalize_backup_code(code);
    if normalized.len() != 8 {
        return None;
    }
    let candidate = sha256_hex(&format!("lawide-backup:{user_id}:{normalized}"));
    stored_hashes
        .iter()
        .position(|h| constant_time_eq(h.as_bytes(), candidate.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rfc6238_totp_test_vectors_and_skew() {
        // RFC 6238 Appendix B SHA-1 test seed: "12345678901234567890"
        let seed_b32 = BASE32_NOPAD.encode(b"12345678901234567890");
        // Official RFC 6238 SHA-1 (truncated to 6 digits):
        // T=59 -> 94287082 -> 287082
        // T=1111111109 -> 07081804 -> 081804
        // T=1111111111 -> 14050471 -> 050471
        // T=1234567890 -> 89005924 -> 005924
        assert_eq!(totp_code_at(&seed_b32, 59).unwrap(), "287082");
        assert_eq!(totp_code_at(&seed_b32, 1_111_111_109).unwrap(), "081804");
        assert_eq!(totp_code_at(&seed_b32, 1_111_111_111).unwrap(), "050471");
        assert_eq!(totp_code_at(&seed_b32, 1_234_567_890).unwrap(), "005924");

        // Exact step & ±1 step skew tolerance (±30s)
        let t = 1_700_000_010u64;
        let code_prev = totp_code_at(&seed_b32, t - 30).unwrap();
        let code_curr = totp_code_at(&seed_b32, t).unwrap();
        let code_next = totp_code_at(&seed_b32, t + 30).unwrap();
        let code_too_old = totp_code_at(&seed_b32, t - 60).unwrap();

        assert!(verify_totp_at(&seed_b32, &code_prev, t));
        assert!(verify_totp_at(&seed_b32, &code_curr, t));
        assert!(verify_totp_at(&seed_b32, &code_next, t));
        // Space/dash tolerant
        let formatted = format!("{} {}", &code_curr[0..3], &code_curr[3..6]);
        assert!(verify_totp_at(&seed_b32, &formatted, t));
        // Out-of-window rejected
        assert!(!verify_totp_at(&seed_b32, &code_too_old, t));
        assert!(!verify_totp_at(&seed_b32, "12345", t));
        assert!(!verify_totp_at(&seed_b32, "abcdef", t));
    }

    #[test]
    fn test_otpauth_uri_qr_svg_and_backup_codes() {
        let secret = generate_totp_secret();
        assert_eq!(decode_base32_secret(&secret).unwrap().len(), 20);

        let uri = build_otpauth_uri("admin_user", &secret);
        assert!(uri.starts_with("otpauth://totp/LawIDE:admin_user?secret="));
        assert!(uri.contains("&issuer=LawIDE&digits=6&period=30"));

        let svg = render_qr_svg(&uri).unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));

        let codes = generate_backup_codes(BACKUP_CODE_COUNT);
        assert_eq!(codes.len(), 8);
        let hashes: Vec<String> = codes.iter().map(|c| hash_backup_code("u1", c)).collect();

        // Case & dash insensitive match
        let lower_no_dash = codes[3].to_lowercase().replace('-', "");
        assert_eq!(find_matching_backup_hash("u1", &lower_no_dash, &hashes), Some(3));
        // Different user scope must not match
        assert_eq!(find_matching_backup_hash("u2", &codes[3], &hashes), None);
    }
}
