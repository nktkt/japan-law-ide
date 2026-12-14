//! In-memory failed-attempt limiter protecting password, TOTP / backup-code and
//! re-authentication checks against online brute force.
//!
//! Each key (account name, user id or pending-2FA token hash) gets a fixed window that opens
//! at its first failure. Once `max_failures` failures accumulate inside the window, further
//! attempts are refused until the window expires. A success clears the key.
//!
//! State is process-local on purpose: `lawide-server` is a single process, and losing the
//! counters on restart only ever relaxes the limit for one window.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use lawide_models::AppError;

/// Upper bound on tracked keys so unauthenticated callers cannot grow the map without limit.
const DEFAULT_MAX_ENTRIES: usize = 10_000;

#[derive(Debug, Clone, Copy)]
struct Entry {
    failures: u32,
    window_start: Instant,
}

#[derive(Debug)]
pub struct FailureLimiter {
    max_failures: u32,
    window: Duration,
    max_entries: usize,
    entries: Mutex<HashMap<String, Entry>>,
}

impl FailureLimiter {
    pub fn new(max_failures: u32, window: Duration) -> Self {
        Self::with_capacity(max_failures, window, DEFAULT_MAX_ENTRIES)
    }

    pub fn with_capacity(max_failures: u32, window: Duration, max_entries: usize) -> Self {
        Self {
            max_failures: max_failures.max(1),
            window,
            max_entries: max_entries.max(1),
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        // The map holds plain counters, so a poisoned lock is still safe to reuse.
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `Some(remaining)` while `key` is locked out, `None` when another attempt is allowed.
    pub fn retry_after(&self, key: &str) -> Option<Duration> {
        self.retry_after_at(key, Instant::now())
    }

    fn retry_after_at(&self, key: &str, now: Instant) -> Option<Duration> {
        let mut map = self.lock();
        let entry = *map.get(key)?;
        let elapsed = now.saturating_duration_since(entry.window_start);
        if elapsed >= self.window {
            map.remove(key);
            return None;
        }
        if entry.failures >= self.max_failures {
            Some(self.window - elapsed)
        } else {
            None
        }
    }

    /// Record one failed attempt for `key` and return the failure count in its current window.
    pub fn record_failure(&self, key: &str) -> u32 {
        self.record_failure_at(key, Instant::now())
    }

    fn record_failure_at(&self, key: &str, now: Instant) -> u32 {
        let mut map = self.lock();

        if let Some(entry) = map.get_mut(key) {
            if now.saturating_duration_since(entry.window_start) >= self.window {
                *entry = Entry {
                    failures: 1,
                    window_start: now,
                };
            } else {
                entry.failures = entry.failures.saturating_add(1);
            }
            return entry.failures;
        }

        if map.len() >= self.max_entries {
            let window = self.window;
            map.retain(|_, e| now.saturating_duration_since(e.window_start) < window);
            if map.len() >= self.max_entries {
                // Still full of live windows: drop the oldest one to make room.
                if let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, e)| e.window_start)
                    .map(|(k, _)| k.clone())
                {
                    map.remove(&oldest);
                }
            }
        }

        map.insert(
            key.to_string(),
            Entry {
                failures: 1,
                window_start: now,
            },
        );
        1
    }

    /// Forget `key` (call after a successful verification).
    pub fn reset(&self, key: &str) {
        self.lock().remove(key);
    }

    /// Forget every key (test helper / administrative reset).
    pub fn clear(&self) {
        self.lock().clear();
    }
}

/// Failed username + password logins, keyed by lower-cased username.
pub static LOGIN_FAILURES: LazyLock<FailureLimiter> =
    LazyLock::new(|| FailureLimiter::new(10, Duration::from_secs(15 * 60)));

/// Failed TOTP / backup-code verifications during login, keyed by user id.
pub static SECOND_FACTOR_FAILURES: LazyLock<FailureLimiter> =
    LazyLock::new(|| FailureLimiter::new(10, Duration::from_secs(15 * 60)));

/// Failed TOTP / backup-code verifications per pending-2FA token, keyed by token hash.
/// Reaching the limit burns the pending token so the password step must be repeated.
pub static PENDING_2FA_FAILURES: LazyLock<FailureLimiter> =
    LazyLock::new(|| FailureLimiter::new(5, Duration::from_secs(10 * 60)));

/// Failed re-authentication (current password / TOTP code) inside an authenticated session,
/// keyed by user id.
pub static REAUTH_FAILURES: LazyLock<FailureLimiter> =
    LazyLock::new(|| FailureLimiter::new(10, Duration::from_secs(15 * 60)));

/// Reset all global limiters (integration-test helper).
pub fn reset_all_limiters() {
    LOGIN_FAILURES.clear();
    SECOND_FACTOR_FAILURES.clear();
    PENDING_2FA_FAILURES.clear();
    REAUTH_FAILURES.clear();
}

/// Build the `429 Too Many Requests` error returned while a key is locked out.
pub fn too_many_attempts_error(retry_after: Duration) -> AppError {
    let minutes = retry_after.as_secs().div_ceil(60).max(1);
    AppError::too_many_requests(format!(
        "試行回数が上限に達しました。約{minutes}分後にもう一度お試しください。"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_after_max_failures_and_unlocks_after_window() {
        let limiter = FailureLimiter::new(3, Duration::from_secs(60));
        let t0 = Instant::now();

        assert!(limiter.retry_after_at("alice", t0).is_none());
        assert_eq!(limiter.record_failure_at("alice", t0), 1);
        assert_eq!(limiter.record_failure_at("alice", t0 + Duration::from_secs(1)), 2);
        assert!(limiter.retry_after_at("alice", t0 + Duration::from_secs(2)).is_none());
        assert_eq!(limiter.record_failure_at("alice", t0 + Duration::from_secs(2)), 3);

        let wait = limiter
            .retry_after_at("alice", t0 + Duration::from_secs(10))
            .expect("locked after 3 failures");
        assert_eq!(wait, Duration::from_secs(50));

        // Other keys are unaffected.
        assert!(limiter.retry_after_at("bob", t0 + Duration::from_secs(10)).is_none());

        // Window expiry unlocks and restarts the count.
        assert!(limiter.retry_after_at("alice", t0 + Duration::from_secs(61)).is_none());
        assert_eq!(limiter.record_failure_at("alice", t0 + Duration::from_secs(62)), 1);
    }

    #[test]
    fn reset_clears_failures() {
        let limiter = FailureLimiter::new(2, Duration::from_secs(60));
        limiter.record_failure("carol");
        limiter.record_failure("carol");
        assert!(limiter.retry_after("carol").is_some());
        limiter.reset("carol");
        assert!(limiter.retry_after("carol").is_none());
        assert_eq!(limiter.record_failure("carol"), 1);
    }

    #[test]
    fn bounded_number_of_tracked_keys() {
        let limiter = FailureLimiter::with_capacity(3, Duration::from_secs(60), 4);
        let t0 = Instant::now();
        for i in 0..50u64 {
            limiter.record_failure_at(&format!("user-{i}"), t0 + Duration::from_millis(i));
        }
        assert!(limiter.lock().len() <= 4);
        // The most recent key is still tracked.
        assert_eq!(
            limiter.record_failure_at("user-49", t0 + Duration::from_secs(1)),
            2
        );
    }

    #[test]
    fn too_many_attempts_error_is_429() {
        let err = too_many_attempts_error(Duration::from_secs(61));
        assert_eq!(err.status_code().as_u16(), 429);
        assert!(err.detail().contains("2分"));
    }
}
