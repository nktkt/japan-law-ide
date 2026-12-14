//! Resilient Axum query & JSON extractors and empty-string serde deserializers.
//!
//! Frontend `URLSearchParams` or external callers may send `?kind=&year=&date=&law=&file=`.
//! In standard `serde` query deserialization, empty strings fail for `Option<i32>` or `bool`.
//! These helpers cleanly normalize empty strings to `None` or defaults, and format
//! extractor errors as FastAPI-compatible `{"detail": "..."}` JSON with HTTP 400.

use std::fmt::Display;
use std::str::FromStr;

use axum::{
    extract::{FromRequest, FromRequestParts, Json, Query, Request},
    http::request::Parts,
};
use lawide_models::AppError;
use serde::{de, Deserialize, Deserializer};

/// Deserialize an optional typed value where `""` or whitespace-only maps to `None`.
pub fn empty_string_as_none<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: FromStr,
    T::Err: Display,
{
    let opt = Option::<String>::deserialize(de)?;
    match opt {
        None => Ok(None),
        Some(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                trimmed.parse::<T>().map(Some).map_err(de::Error::custom)
            }
        }
    }
}

/// Deserialize an optional `String` where `""` maps to `None`.
pub fn empty_string_as_none_str<'de, D>(de: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(de)?;
    Ok(opt.and_then(|s| if s.trim().is_empty() { None } else { Some(s) }))
}

/// Deserialize a `bool` query param where missing or `""` maps to `false`,
/// and accepts `"true"`, `"1"`, `"yes"`, `"on"` (case-insensitive) / `"false"`, `"0"`, `"no"`, `"off"`.
pub fn empty_string_as_false<'de, D>(de: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(de)?;
    match opt {
        None => Ok(false),
        Some(s) => match s.trim().to_ascii_lowercase().as_str() {
            "" | "false" | "0" | "no" | "off" => Ok(false),
            "true" | "1" | "yes" | "on" => Ok(true),
            other => Err(de::Error::custom(format!("Invalid boolean value: {other}"))),
        },
    }
}

/// Deserialize an `i64` query param where missing or `""` maps to `default_val`.
pub fn parse_opt_i64_with_default(val: Option<i64>, default_val: i64, min: i64, max: i64, name: &str) -> Result<i64, AppError> {
    let v = val.unwrap_or(default_val);
    if v < min || v > max {
        return Err(AppError::BadRequest(format!(
            "{name} must be between {min} and {max} (got {v})"
        )));
    }
    Ok(v)
}

/// Deserialize an `i32` query param with optional range bounds when present.
pub fn validate_opt_i32_range(val: Option<i32>, min: i32, max: i32, name: &str) -> Result<Option<i32>, AppError> {
    if let Some(v) = val {
        if v < min || v > max {
            return Err(AppError::BadRequest(format!(
                "{name} must be between {min} and {max} (got {v})"
            )));
        }
    }
    Ok(val)
}

/// Axum `Query<T>` wrapper that converts deserialization failures into
/// `AppError::BadRequest` (`400 {"detail": "..."}`).
pub struct AppQuery<T>(pub T);

impl<S, T> FromRequestParts<S> for AppQuery<T>
where
    S: Send + Sync,
    T: de::DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(val)) => Ok(AppQuery(val)),
            Err(err) => Err(AppError::BadRequest(err.body_text())),
        }
    }
}

/// Axum `Json<T>` wrapper that converts malformed JSON / invalid fields into
/// `AppError::BadRequest` (`400 {"detail": "..."}`).
pub struct AppJson<T>(pub T);

impl<S, T> FromRequest<S> for AppJson<T>
where
    S: Send + Sync,
    T: de::DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(val)) => Ok(AppJson(val)),
            Err(err) => Err(AppError::BadRequest(err.body_text())),
        }
    }
}

/// Optional JSON extractor: an empty body maps cleanly to `T::default()`,
/// while non-empty bodies are parsed strictly as JSON (`400 {"detail": "..."}` on error).
pub struct OptionalAppJson<T>(pub T);

impl<S, T> FromRequest<S> for OptionalAppJson<T>
where
    S: Send + Sync,
    T: de::DeserializeOwned + Default,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = axum::body::Bytes::from_request(req, state)
            .await
            .map_err(|err| AppError::BadRequest(err.body_text()))?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(OptionalAppJson(T::default()));
        }
        serde_json::from_slice::<T>(&bytes)
            .map(OptionalAppJson)
            .map_err(|err| AppError::BadRequest(format!("Invalid JSON payload: {err}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Deserialize)]
    struct SampleQuery {
        #[serde(default)]
        q: String,
        #[serde(default, deserialize_with = "empty_string_as_none")]
        year: Option<i32>,
        #[serde(default, deserialize_with = "empty_string_as_none")]
        limit: Option<i64>,
        #[serde(default, deserialize_with = "empty_string_as_false")]
        featured: bool,
        #[serde(default, deserialize_with = "empty_string_as_none_str")]
        date: Option<String>,
    }

    #[test]
    fn test_empty_string_query_params_deserialize_cleanly() {
        let uri: axum::http::Uri = "/api/cases?q=&year=&limit=&featured=&date=".parse().unwrap();
        let Query(parsed) = Query::<SampleQuery>::try_from_uri(&uri).unwrap();
        assert_eq!(parsed.q, "");
        assert_eq!(parsed.year, None);
        assert_eq!(parsed.limit, None);
        assert!(!parsed.featured);
        assert_eq!(parsed.date, None);
    }

    #[test]
    fn test_populated_query_params_deserialize_cleanly() {
        let uri: axum::http::Uri =
            "/api/cases?q=民法&year=2020&limit=50&featured=true&date=2018-01-01"
                .parse()
                .unwrap();
        let Query(parsed) = Query::<SampleQuery>::try_from_uri(&uri).unwrap();
        assert_eq!(parsed.q, "民法");
        assert_eq!(parsed.year, Some(2020));
        assert_eq!(parsed.limit, Some(50));
        assert!(parsed.featured);
        assert_eq!(parsed.date.as_deref(), Some("2018-01-01"));
    }

    #[test]
    fn test_invalid_numeric_query_param_rejected() {
        let uri: axum::http::Uri = "/api/cases?year=notanumber".parse().unwrap();
        assert!(Query::<SampleQuery>::try_from_uri(&uri).is_err());
    }
}
