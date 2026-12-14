//! Enterprise-grade Authentication, First-Time Setup Key, TOTP 2FA, and
//! WebAuthn / FIDO2 (YubiKey / Passkey) crate for Japan Law IDE Viewer.

pub mod crypto;
pub mod middleware;
pub mod ratelimit;
pub mod router;
pub mod service;
pub mod totp;
pub mod webauthn;

pub use crypto::{
    decrypt_secret, decrypt_secret_with_key, encrypt_secret, encrypt_secret_with_key,
    hash_password, sha256_hex, verify_password,
};
pub use middleware::{
    require_auth_middleware, AuthMiddlewareState, AuthUserContext, SESSION_COOKIE_NAME,
};
pub use router::{auth_api_router, auth_router};
