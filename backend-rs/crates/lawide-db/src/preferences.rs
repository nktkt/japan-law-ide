//! Persistent PostgreSQL User Reading & UX Preferences (`user_preferences`).

use std::sync::OnceLock;

use lawide_models::{AppError, AppResult, UserPreferences};
use regex::Regex;
use serde_json::Value;
use sqlx::PgPool;
use unicode_normalization::UnicodeNormalization;

/// Default preferences key when authentication is disabled or user_id is omitted.
pub const DEFAULT_PREFS_USER_ID: &str = "default";

fn control_all_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\x00-\x1f\x7f]").unwrap())
}

fn clean_token(raw: &str, default_val: &str, max_len: usize) -> String {
    let normalized: String = raw.nfc().collect();
    let cleaned = control_all_re().replace_all(&normalized, "");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return default_val.to_string();
    }
    trimmed.chars().take(max_len).collect()
}

fn normalize_user_id(user_id: &str) -> String {
    let cleaned = clean_token(user_id, DEFAULT_PREFS_USER_ID, 128);
    if cleaned.is_empty() {
        DEFAULT_PREFS_USER_ID.to_string()
    } else {
        cleaned
    }
}

/// Sanitize and clamp `UserPreferences` values while preserving valid frontend tokens.
pub fn sanitize_preferences(prefs: &UserPreferences) -> UserPreferences {
    let defaults = UserPreferences::default();
    let thinking = match prefs.default_thinking_mode.trim().to_ascii_lowercase().as_str() {
        "fast" => "fast".to_string(),
        "deep" => "deep".to_string(),
        _ => "balanced".to_string(),
    };

    UserPreferences {
        layout_preset: clean_token(&prefs.layout_preset, &defaults.layout_preset, 40),
        font_family: clean_token(&prefs.font_family, &defaults.font_family, 40),
        font_size: prefs.font_size.clamp(11, 28),
        line_height: clean_token(&prefs.line_height, &defaults.line_height, 40),
        max_width: clean_token(&prefs.max_width, &defaults.max_width, 40),
        okurigana_mode: clean_token(&prefs.okurigana_mode, &defaults.okurigana_mode, 40),
        legal_terms_guide: prefs.legal_terms_guide,
        ruby_guide: prefs.ruby_guide,
        default_thinking_mode: thinking,
        zen_mode: prefs.zen_mode,
        active_project_id: clean_token(&prefs.active_project_id, &defaults.active_project_id, 128),
    }
}

/// Load user reading/UX preferences, returning clean defaults if not saved yet.
pub async fn get_preferences(pool: &PgPool, user_id: &str) -> AppResult<UserPreferences> {
    let uid = normalize_user_id(user_id);
    let raw: Option<Value> =
        sqlx::query_scalar("SELECT prefs FROM user_preferences WHERE user_id = $1")
            .bind(&uid)
            .fetch_optional(pool)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to load user preferences: {e}")))?;

    match raw {
        Some(val) => {
            let parsed: UserPreferences = serde_json::from_value(val).unwrap_or_default();
            Ok(sanitize_preferences(&parsed))
        }
        None => Ok(UserPreferences::default()),
    }
}

/// Persist user reading/UX preferences via `INSERT ... ON CONFLICT DO UPDATE`.
pub async fn save_preferences(
    pool: &PgPool,
    user_id: &str,
    prefs: &UserPreferences,
) -> AppResult<UserPreferences> {
    let uid = normalize_user_id(user_id);
    let sanitized = sanitize_preferences(prefs);
    let json_val = serde_json::to_value(&sanitized)?;

    sqlx::query(
        r#"
        INSERT INTO user_preferences (user_id, prefs, updated_at)
        VALUES ($1, $2, now())
        ON CONFLICT (user_id) DO UPDATE
        SET prefs = EXCLUDED.prefs,
            updated_at = now()
        "#,
    )
    .bind(&uid)
    .bind(&json_val)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("Failed to save user preferences: {e}")))?;

    Ok(sanitized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_preferences_clamps_and_defaults() {
        let raw = UserPreferences {
            layout_preset: "".to_string(),
            font_family: "serif".to_string(),
            font_size: 99,
            line_height: "relaxed".to_string(),
            max_width: "wide".to_string(),
            okurigana_mode: "both".to_string(),
            legal_terms_guide: false,
            ruby_guide: true,
            default_thinking_mode: "DEEP".to_string(),
            zen_mode: true,
            active_project_id: "".to_string(),
        };
        let s = sanitize_preferences(&raw);
        assert_eq!(s.layout_preset, "standard");
        assert_eq!(s.font_family, "serif");
        assert_eq!(s.font_size, 28);
        assert_eq!(s.default_thinking_mode, "deep");
        assert_eq!(s.active_project_id, "default");
        assert!(s.ruby_guide);
        assert!(!s.legal_terms_guide);
        assert!(s.zen_mode);
    }
}
