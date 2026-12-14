//! Master encryption key management (AES-256-GCM), Argon2id password hashing,
//! SHA-256 token hashing, and unambiguous setup/recovery key helpers.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL};
use base64::Engine;
use lawide_models::{AppError, AppResult};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};

const MASTER_KEY_LEN: usize = 32;
const AES_GCM_NONCE_LEN: usize = 12;
const AES_GCM_TAG_LEN: usize = 16;
const CIPHERTEXT_PREFIX: &str = "v1:";

/// Unambiguous uppercase alphanumeric alphabet (omits 0/O, 1/I/L).
const UNAMBIGUOUS_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";

static MASTER_KEY: OnceLock<[u8; MASTER_KEY_LEN]> = OnceLock::new();

/// Default on-disk location for the local master key:
/// `backend-rs/.lawide-master.key` (resolved from crate manifest dir or `LAWIDE_MASTER_KEY_FILE`).
pub fn default_master_key_path() -> PathBuf {
    if let Ok(override_path) = std::env::var("LAWIDE_MASTER_KEY_FILE") {
        let trimmed = override_path.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    if let Some(workspace_root) = manifest_dir.parent().and_then(Path::parent) {
        if workspace_root.is_dir() {
            return workspace_root.join(".lawide-master.key");
        }
    }

    PathBuf::from(".lawide-master.key")
}

/// Decode a raw or encoded master key (raw 32 bytes, 64-char hex, base64 of 32 bytes,
/// or SHA-256 fallback for arbitrary passphrases).
fn parse_master_key_bytes(raw: &[u8]) -> [u8; MASTER_KEY_LEN] {
    if raw.len() == MASTER_KEY_LEN {
        let mut out = [0u8; MASTER_KEY_LEN];
        out.copy_from_slice(raw);
        return out;
    }

    if let Ok(text) = std::str::from_utf8(raw) {
        let trimmed = text.trim();
        if trimmed.len() == 64 {
            if let Ok(decoded) = hex::decode(trimmed) {
                if decoded.len() == MASTER_KEY_LEN {
                    let mut out = [0u8; MASTER_KEY_LEN];
                    out.copy_from_slice(&decoded);
                    return out;
                }
            }
        }
        if let Ok(decoded) = B64_STD.decode(trimmed).or_else(|_| B64_URL.decode(trimmed)) {
            if decoded.len() == MASTER_KEY_LEN {
                let mut out = [0u8; MASTER_KEY_LEN];
                out.copy_from_slice(&decoded);
                return out;
            }
        }
        return derive_key_sha256(trimmed.as_bytes());
    }

    derive_key_sha256(raw)
}

fn derive_key_sha256(bytes: &[u8]) -> [u8; MASTER_KEY_LEN] {
    let digest = Sha256::digest(bytes);
    let mut out = [0u8; MASTER_KEY_LEN];
    out.copy_from_slice(&digest);
    out
}

/// Load a 32-byte master key from `path`, or atomically create a new random key
/// with `0600` permissions if missing.
pub fn load_or_create_master_key_at(path: &Path) -> AppResult<[u8; MASTER_KEY_LEN]> {
    if path.exists() {
        let bytes = fs::read(path).map_err(|e| {
            AppError::internal(format!(
                "Failed to read master key file {}: {e}",
                path.display()
            ))
        })?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            return Err(AppError::internal(format!(
                "Master key file {} is empty",
                path.display()
            )));
        }
        ensure_owner_only_permissions(path);
        return Ok(parse_master_key_bytes(&bytes));
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                AppError::internal(format!(
                    "Failed to create master key parent dir {}: {e}",
                    parent.display()
                ))
            })?;
        }
    }

    let mut key = [0u8; MASTER_KEY_LEN];
    OsRng.fill_bytes(&mut key);
    let encoded = format!("{}\n", hex::encode(key));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    match opts.open(path) {
        Ok(mut file) => {
            file.write_all(encoded.as_bytes()).map_err(|e| {
                AppError::internal(format!(
                    "Failed to write master key file {}: {e}",
                    path.display()
                ))
            })?;
            file.sync_all().ok();
            ensure_owner_only_permissions(path);
            tracing::info!("Generated new local master key at {}", path.display());
            Ok(key)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // Another process created the key concurrently; read and share it.
            let bytes = fs::read(path).map_err(|err| {
                AppError::internal(format!(
                    "Failed to read master key file after concurrent creation {}: {err}",
                    path.display()
                ))
            })?;
            if bytes.iter().all(|b| b.is_ascii_whitespace()) {
                return Err(AppError::internal(format!(
                    "Master key file {} is empty (concurrent creation still in progress?)",
                    path.display()
                )));
            }
            ensure_owner_only_permissions(path);
            Ok(parse_master_key_bytes(&bytes))
        }
        Err(e) => Err(AppError::internal(format!(
            "Failed to create master key file {}: {e}",
            path.display()
        ))),
    }
}

#[cfg(unix)]
fn ensure_owner_only_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path) {
        let mode = meta.permissions().mode() & 0o777;
        if mode != 0o600 {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
    }
}

#[cfg(not(unix))]
fn ensure_owner_only_permissions(_path: &Path) {}

/// Resolve and cache the process-wide 32-byte AES-256 master key from
/// `LAWIDE_MASTER_KEY` or the local `.lawide-master.key` file.
pub fn master_key() -> AppResult<&'static [u8; MASTER_KEY_LEN]> {
    if let Some(key) = MASTER_KEY.get() {
        return Ok(key);
    }

    let resolved = if let Ok(env_val) = std::env::var("LAWIDE_MASTER_KEY") {
        let trimmed = env_val.trim();
        if !trimmed.is_empty() {
            parse_master_key_bytes(trimmed.as_bytes())
        } else {
            load_or_create_master_key_at(&default_master_key_path())?
        }
    } else {
        load_or_create_master_key_at(&default_master_key_path())?
    };

    let _ = MASTER_KEY.set(resolved);
    MASTER_KEY
        .get()
        .ok_or_else(|| AppError::internal("Failed to initialize master key cache"))
}

/// Encrypt a plaintext UTF-8 secret with an explicit 32-byte AES-256-GCM key.
pub fn encrypt_secret_with_key(key: &[u8; MASTER_KEY_LEN], plaintext: &str) -> AppResult<String> {
    let cipher = Aes256Gcm::new(key.into());
    let mut nonce_bytes = [0u8; AES_GCM_NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|_| AppError::internal("AES-256-GCM encryption failed"))?;

    let mut payload = Vec::with_capacity(AES_GCM_NONCE_LEN + ciphertext.len());
    payload.extend_from_slice(&nonce_bytes);
    payload.extend_from_slice(&ciphertext);
    Ok(format!("{CIPHERTEXT_PREFIX}{}", B64_STD.encode(payload)))
}

/// Decrypt a secret encrypted by [`encrypt_secret_with_key`].
pub fn decrypt_secret_with_key(key: &[u8; MASTER_KEY_LEN], ciphertext: &str) -> AppResult<String> {
    let encoded = ciphertext
        .trim()
        .strip_prefix(CIPHERTEXT_PREFIX)
        .unwrap_or_else(|| ciphertext.trim());

    let raw = B64_STD
        .decode(encoded)
        .or_else(|_| B64_URL.decode(encoded))
        .map_err(|_| AppError::internal("Invalid encrypted secret encoding"))?;

    if raw.len() < AES_GCM_NONCE_LEN + AES_GCM_TAG_LEN {
        return Err(AppError::internal("Encrypted secret payload is truncated"));
    }

    let (nonce_bytes, ct_bytes) = raw.split_at(AES_GCM_NONCE_LEN);
    let cipher = Aes256Gcm::new(key.into());
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ct_bytes)
        .map_err(|_| AppError::internal("Failed to decrypt secret (authentication tag mismatch)"))?;

    String::from_utf8(plaintext)
        .map_err(|_| AppError::internal("Decrypted secret is not valid UTF-8"))
}

/// Encrypt a secret at rest using the application's AES-256-GCM master key.
pub fn encrypt_secret(plaintext: &str) -> AppResult<String> {
    let key = master_key()?;
    encrypt_secret_with_key(key, plaintext)
}

/// Decrypt a secret encrypted by [`encrypt_secret`].
pub fn decrypt_secret(ciphertext: &str) -> AppResult<String> {
    let key = master_key()?;
    decrypt_secret_with_key(key, ciphertext)
}

/// Hash a user password using Argon2id with a fresh cryptographic salt.
pub fn hash_password(password: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(password.as_bytes(), &salt)
        .map(|ph| ph.to_string())
        .map_err(|e| AppError::internal(format!("Failed to hash password: {e}")))
}

/// Verify a plaintext password against a stored Argon2id PHC hash string.
pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Compute lowercase hex SHA-256 digest (used for session, 2FA, setup-key, and backup-code hashes).
pub fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    hex::encode(digest)
}

/// Constant-time byte-slice equality check.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Generate a URL-safe base64 cryptographic token with `num_bytes` of OS entropy.
pub fn generate_random_token(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    OsRng.fill_bytes(&mut buf);
    B64_URL.encode(buf)
}

/// Generate `len` unbiased random characters from [`UNAMBIGUOUS_ALPHABET`].
pub fn generate_unambiguous_code(len: usize) -> String {
    let alphabet_len = UNAMBIGUOUS_ALPHABET.len() as u8; // 31
    // Largest multiple of alphabet_len fitting in u8 (248 for 31) to eliminate modulo bias.
    let limit = (u8::MAX / alphabet_len) * alphabet_len;
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 32];

    while out.len() < len {
        OsRng.fill_bytes(&mut buf);
        for &b in &buf {
            if b < limit {
                out.push(UNAMBIGUOUS_ALPHABET[(b % alphabet_len) as usize] as char);
                if out.len() == len {
                    break;
                }
            }
        }
    }
    out
}

/// Generate a first-time setup / recovery key formatted as `LAWIDE-XXXX-XXXX-XXXX-XXXX`
/// along with its masked hint `LAWIDE-••••-XXXX`.
pub fn generate_setup_key() -> (String, String) {
    let body = generate_unambiguous_code(16);
    let g1 = &body[0..4];
    let g2 = &body[4..8];
    let g3 = &body[8..12];
    let g4 = &body[12..16];
    let raw_key = format!("LAWIDE-{g1}-{g2}-{g3}-{g4}");
    let hint = format!("LAWIDE-••••-{g4}");
    (raw_key, hint)
}

/// Normalize a user-entered setup/recovery key so validation is case-insensitive and
/// whitespace/hyphen tolerant.
pub fn normalize_setup_key(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();

    if cleaned.is_empty() {
        return String::new();
    }

    let body = cleaned.strip_prefix("LAWIDE").unwrap_or(&cleaned);
    if body.is_empty() {
        return String::new();
    }
    format!("LAWIDE-{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aes_256_gcm_roundtrip_and_tamper_detection() {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join(".lawide-master.key");

        let key1 = load_or_create_master_key_at(&key_path).unwrap();
        let key2 = load_or_create_master_key_at(&key_path).unwrap();
        assert_eq!(key1, key2);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&key_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let secret = "sk-ant-test-super-secret-日本語-🔑";
        let ct1 = encrypt_secret_with_key(&key1, secret).unwrap();
        let ct2 = encrypt_secret_with_key(&key1, secret).unwrap();
        // Random 96-bit nonce must produce distinct ciphertexts.
        assert_ne!(ct1, ct2);
        assert!(ct1.starts_with("v1:"));

        let pt1 = decrypt_secret_with_key(&key1, &ct1).unwrap();
        let pt2 = decrypt_secret_with_key(&key2, &ct2).unwrap();
        assert_eq!(pt1, secret);
        assert_eq!(pt2, secret);

        // Wrong key fails authentication tag verification.
        let mut wrong_key = key1;
        wrong_key[0] ^= 0xff;
        assert!(decrypt_secret_with_key(&wrong_key, &ct1).is_err());

        // Tampered ciphertext fails.
        let mut tampered = ct1.clone();
        let last = tampered.pop().unwrap();
        tampered.push(if last == 'A' { 'B' } else { 'A' });
        assert!(decrypt_secret_with_key(&key1, &tampered).is_err());
    }

    #[test]
    fn test_argon2id_password_hashing() {
        let pw = "CorrectHorseBatteryStaple!2026";
        let h1 = hash_password(pw).unwrap();
        let h2 = hash_password(pw).unwrap();
        assert!(h1.starts_with("$argon2id$"));
        assert_ne!(h1, h2);
        assert!(verify_password(pw, &h1));
        assert!(verify_password(pw, &h2));
        assert!(!verify_password("wrong-password", &h1));
        assert!(!verify_password(pw, "not-a-valid-phc"));
    }

    #[test]
    fn test_setup_key_generation_and_normalization() {
        let (key, hint) = generate_setup_key();
        assert!(key.starts_with("LAWIDE-"));
        assert_eq!(key.len(), "LAWIDE-XXXX-XXXX-XXXX-XXXX".len());
        assert!(hint.starts_with("LAWIDE-••••-"));
        assert_eq!(&hint[hint.len() - 4..], &key[key.len() - 4..]);

        let canonical = normalize_setup_key(&key);
        let lower_spaced = key.to_lowercase().replace('-', "   ");
        assert_eq!(normalize_setup_key(&lower_spaced), canonical);

        let no_prefix = key.strip_prefix("LAWIDE-").unwrap().replace('-', "");
        assert_eq!(normalize_setup_key(&no_prefix), canonical);

        assert_eq!(sha256_hex(&canonical).len(), 64);
    }

    #[test]
    fn test_global_encrypt_decrypt_secret_roundtrip() {
        let original = "sk-proj-test-key-1234567890-日本語";
        let encrypted = encrypt_secret(original).unwrap();
        assert_ne!(encrypted, original);
        assert!(encrypted.starts_with("v1:"));
        let decrypted = decrypt_secret(&encrypted).unwrap();
        assert_eq!(decrypted, original);
    }
}
