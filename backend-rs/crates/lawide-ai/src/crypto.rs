//! Self-contained AES-256-GCM encryption helper for persisted AI API keys.
//!
//! Reads the shared 32-byte master key from `LAWIDE_MASTER_KEY` env var or
//! `backend-rs/.lawide-master.key` (auto-creating with `0600` permissions if absent),
//! keeping `lawide-ai` cleanly decoupled from `lawide-auth` with zero circular dependencies.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};

const MASTER_KEY_FILENAME: &str = ".lawide-master.key";
const CIPHER_PREFIX: &str = "v1:";
const NONCE_LEN: usize = 12;

/// Derive a deterministic 32-byte AES-256 key from raw string material (64-char hex,
/// 32-byte base64, raw 32 bytes, or SHA-256 digest fallback).
pub fn derive_key_bytes(raw: &[u8]) -> [u8; 32] {
    if raw.len() == 32 {
        let mut out = [0u8; 32];
        out.copy_from_slice(raw);
        return out;
    }

    if let Ok(as_str) = std::str::from_utf8(raw) {
        let trimmed = as_str.trim();
        if trimmed.len() == 64 {
            if let Ok(decoded) = hex::decode(trimmed) {
                if decoded.len() == 32 {
                    let mut out = [0u8; 32];
                    out.copy_from_slice(&decoded);
                    return out;
                }
            }
        }
        for decoded in [
            B64_STD.decode(trimmed),
            URL_SAFE.decode(trimmed),
            URL_SAFE_NO_PAD.decode(trimmed),
        ]
        .into_iter()
        .flatten()
        {
            if decoded.len() == 32 {
                let mut out = [0u8; 32];
                out.copy_from_slice(&decoded);
                return out;
            }
        }
        let digest = Sha256::digest(trimmed.as_bytes());
        let mut out = [0u8; 32];
        out.copy_from_slice(&digest);
        return out;
    }

    let digest = Sha256::digest(raw);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// Resolve the path to `.lawide-master.key` consistently with `lawide-auth`.
pub fn resolve_master_key_path() -> PathBuf {
    if let Ok(override_path) = std::env::var("LAWIDE_MASTER_KEY_FILE") {
        let trimmed = override_path.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    let cwd_local = PathBuf::from(MASTER_KEY_FILENAME);
    if cwd_local.is_file() {
        return cwd_local;
    }
    let cwd_backend = PathBuf::from("backend-rs").join(MASTER_KEY_FILENAME);
    if cwd_backend.is_file() {
        return cwd_backend;
    }
    if Path::new("backend-rs").is_dir() {
        return cwd_backend;
    }
    if Path::new("crates").is_dir() {
        return cwd_local;
    }

    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(MASTER_KEY_FILENAME)
}

fn is_blank_key_material(bytes: &[u8]) -> bool {
    bytes.iter().all(|b| b.is_ascii_whitespace())
}

/// Load the 32-byte master key from a specific file path, atomically generating and
/// persisting it with `0600` permissions if missing.
pub fn load_or_create_master_key_at(path: &Path) -> Result<[u8; 32], String> {
    if path.is_file() {
        let bytes = fs::read(path)
            .map_err(|e| format!("Failed to read master key file {}: {e}", path.display()))?;
        // An empty / whitespace-only key file (interrupted first write, `touch`, full disk)
        // must never be used: hashing it would yield the publicly known SHA-256("") key.
        if is_blank_key_material(&bytes) {
            return Err(format!(
                "Master key file {} is empty; delete it (or restore the original key) and restart",
                path.display()
            ));
        }
        return Ok(derive_key_bytes(&bytes));
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }

    let mut key_bytes = [0u8; 32];
    OsRng.fill_bytes(&mut key_bytes);
    let encoded_hex = format!("{}\n", hex::encode(key_bytes));

    let mut open_opts = OpenOptions::new();
    open_opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open_opts.mode(0o600);
    }

    match open_opts.open(path) {
        Ok(mut file) => {
            file.write_all(encoded_hex.as_bytes())
                .map_err(|e| format!("Failed to write master key file {}: {e}", path.display()))?;
            let _ = file.sync_all();
            Ok(key_bytes)
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            let bytes = fs::read(path)
                .map_err(|e| format!("Failed to read raced master key {}: {e}", path.display()))?;
            if is_blank_key_material(&bytes) {
                return Err(format!(
                    "Master key file {} is empty (concurrent creation still in progress?)",
                    path.display()
                ));
            }
            Ok(derive_key_bytes(&bytes))
        }
        Err(err) => Err(format!(
            "Failed to create master key file {}: {err}",
            path.display()
        )),
    }
}

/// Load the active 32-byte master key (`LAWIDE_MASTER_KEY` env var takes precedence over file).
pub fn load_master_key() -> Result<[u8; 32], String> {
    if let Ok(env_key) = std::env::var("LAWIDE_MASTER_KEY") {
        let trimmed = env_key.trim();
        if !trimmed.is_empty() {
            return Ok(derive_key_bytes(trimmed.as_bytes()));
        }
    }
    let path = resolve_master_key_path();
    load_or_create_master_key_at(&path)
}

/// Encrypt a UTF-8 plaintext secret using AES-256-GCM with an explicit 32-byte key.
pub fn encrypt_secret_with_key(key: &[u8; 32], plaintext: &str) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("Invalid AES key: {e}"))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| format!("AES-256-GCM encryption failed: {e}"))?;

    let mut combined = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(format!("{CIPHER_PREFIX}{}", B64_STD.encode(combined)))
}

/// Decrypt an AES-256-GCM ciphertext produced by `encrypt_secret_with_key` (accepts both
/// `"v1:<base64>"` and raw `<base64>` containing `12B nonce || ciphertext`).
pub fn decrypt_secret_with_key(key: &[u8; 32], encoded: &str) -> Result<String, String> {
    let trimmed = encoded.trim();
    let payload = trimmed.strip_prefix(CIPHER_PREFIX).unwrap_or(trimmed);
    let combined = B64_STD
        .decode(payload)
        .or_else(|_| URL_SAFE.decode(payload))
        .or_else(|_| URL_SAFE_NO_PAD.decode(payload))
        .map_err(|e| format!("Invalid base64 ciphertext: {e}"))?;

    if combined.len() <= NONCE_LEN {
        return Err("Ciphertext payload too short".to_string());
    }

    let (nonce_bytes, ct) = combined.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("Invalid AES key: {e}"))?;
    let plain_bytes = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ct)
        .map_err(|_| "AES-256-GCM decryption failed (wrong key or tampered ciphertext)".to_string())?;

    String::from_utf8(plain_bytes).map_err(|e| format!("Decrypted secret is not valid UTF-8: {e}"))
}

/// Encrypt a plaintext secret using the configured/persisted master key.
pub fn encrypt_secret(plaintext: &str) -> Result<String, String> {
    let key = load_master_key()?;
    encrypt_secret_with_key(&key, plaintext)
}

/// Decrypt a ciphertext secret using the configured/persisted master key.
pub fn decrypt_secret(encoded: &str) -> Result<String, String> {
    let key = load_master_key()?;
    decrypt_secret_with_key(&key, encoded)
}
