//! Feature 9: Hybrid AI Legal RAG Assistant + Live LLM Providers + Anthropic SSE Streaming.
//!
//! 1:1 Rust port of `backend/app/services/assistant_service.py` including all Wave 4 fixes:
//! - Thread-safe runtime configuration (`parking_lot::RwLock`) with 2026 provider presets.
//! - Fast 400ms Ollama loopback probe (`reqwest::Client::builder().no_proxy()`).
//! - API key whitespace/quote sanitization, masked hints (`sk-ant-•••xxxx`), and secret redaction.
//! - Live provider connectivity & model discovery (`test_provider` -> `POST /api/assistant/test`).
//! - Grounded Legal Context Assembler (`article`, `case`, `corpus`) capped at 12,000 chars.
//! - Built-in Local Grounded RAG Synthesis Engine (`explain`, `amendment_impact`, `case_summary`,
//!   `translate_en`, `custom`) with zero API keys required.
//! - Live LLM calls (`ollama`, `openai_compat`, `gemini`, `anthropic`) with 180s timeout,
//!   strict alternating-role coalescing, incremental Anthropic SSE (`stream: true`) reader,
//!   automatic `temperature` omission for Claude 5 / 4.7+ + HTTP 400 retry, and graceful
//!   fallback to local RAG on any provider failure.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures::{Stream, StreamExt};
use parking_lot::RwLock;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::mpsc;

use crate::comparative::ComparativeService;
use crate::http_client::{
    build_http_client, read_error_body_snippet, read_response_text_limited,
    MAX_LLM_JSON_BODY_BYTES,
};
use crate::persistence::{self, NewChatMessage, GLOBAL_CONFIG_ID};
use lawide_git::{compute_article_diff, kind_label, LawCatalog};
use lawide_models::{
    is_loopback_url, validate_article_file, validate_case_id, validate_case_path,
    validate_iso_date, validate_law_path, validate_provider_base_url, AppError, AppResult,
    ArticleDiagnosticsResponse, ArticleDiffResponse, ArticleJunyoResponse, ArticleSpan,
    AssistantAction, AssistantChatRequest, AssistantChatResponse, AssistantCitation,
    AssistantConfigRequest, AssistantContextPromptRequest, AssistantContextPromptResponse,
    AssistantHistoryMessage, AssistantProvider, AssistantRole, AssistantStatusResponse,
    AssistantTestResponse, BilingualArticleResponse, CaseDetailResponse, CaseSearchHit,
    CaseSummary, ChatSessionCreateRequest, ChatSessionDetailResponse, ChatSessionListResponse,
    ChatSessionSummary, ChatSessionUpdateRequest, CitedStatute, DefinitionInfo, DiffOp,
    DiffRowType, IncomingReference, LawSummary, ParagraphKind, ParsedArticleResult,
    ParsedParagraph, ReferenceSummary, RevisionEntry, SearchArticleHit, SearchResponse, TargetKind,
    ThinkingMode, ThinkingStep,
};
use lawide_parser::{
    analyze_article_junyo, build_source_url, extract_law_definitions_and_aliases,
    find_incoming_references, load_target_from_catalog, parse_article, sanitize_case_text,
    CaselawCitationResolver, LawCatalogIndex,
};

// ---------------------------------------------------------------------------
// Constants & Provider Metadata
// ---------------------------------------------------------------------------

pub const FAST_PROMPT_CHARS: usize = 6_000;
pub const MAX_PROMPT_CHARS: usize = 12_000;
pub const DEEP_PROMPT_CHARS: usize = 24_000;
pub const OLLAMA_PROBE_TIMEOUT_MS: u64 = 400;
pub const LIVE_LLM_TIMEOUT_SECS: u64 = 180;
pub const DEFAULT_LOCAL_MODEL: &str = "grounded-rag-v1";
pub const DEFAULT_OLLAMA_BASE_URL: &str = "http://127.0.0.1:11434";
const USER_AGENT: &str = "JapanLawIDE/1.0";

/// Real-time SSE events emitted by `AssistantService::chat_stream`.
/// Decoupled from `axum` so `lawide-server` maps directly via `event_name()` + `payload_json()`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", content = "data", rename_all = "snake_case")]
pub enum AssistantStreamEvent {
    Step(ThinkingStep),
    ThinkingDelta { delta: String },
    TextDelta { delta: String },
    Done(AssistantChatResponse),
    Error { message: String },
}

impl AssistantStreamEvent {
    /// Exact SSE `event:` field name (`step`, `thinking`, `delta`, `done`, `error`).
    pub fn event_name(&self) -> &'static str {
        match self {
            Self::Step(_) => "step",
            Self::ThinkingDelta { .. } => "thinking",
            Self::TextDelta { .. } => "delta",
            Self::Done(_) => "done",
            Self::Error { .. } => "error",
        }
    }

    /// JSON payload string for the SSE `data:` line.
    pub fn payload_json(&self) -> String {
        match self {
            Self::Step(step) => serde_json::to_string(step).unwrap_or_else(|_| "{}".to_string()),
            Self::ThinkingDelta { delta } => json!({ "delta": delta }).to_string(),
            Self::TextDelta { delta } => json!({ "delta": delta }).to_string(),
            Self::Done(resp) => serde_json::to_string(resp).unwrap_or_else(|_| "{}".to_string()),
            Self::Error { message } => json!({ "message": message }).to_string(),
        }
    }
}

/// Maximum byte length of a single buffered SSE line from an upstream LLM (512 KiB).
const MAX_SSE_LINE_BYTES: usize = 512 * 1024;
/// Maximum total accumulated text + thinking bytes from an upstream SSE stream (2 MiB).
const MAX_SSE_ACCUMULATED_BYTES: usize = 2 * 1024 * 1024;

/// Stream of `AssistantStreamEvent` backed by a spawned Tokio task that is immediately
/// aborted when the stream is dropped (e.g., when an SSE HTTP client disconnects).
pub struct AssistantEventStream {
    rx: mpsc::Receiver<AssistantStreamEvent>,
    task: tokio::task::JoinHandle<()>,
}

impl AssistantEventStream {
    fn new(rx: mpsc::Receiver<AssistantStreamEvent>, task: tokio::task::JoinHandle<()>) -> Self {
        Self { rx, task }
    }

    /// Receive the next event directly (convenient for tests and non-Stream callers).
    pub async fn recv(&mut self) -> Option<AssistantStreamEvent> {
        self.rx.recv().await
    }

    /// True if the underlying background producer task has already finished or been aborted.
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }
}

impl Stream for AssistantEventStream {
    type Item = AssistantStreamEvent;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

impl Drop for AssistantEventStream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Structured output returned by a live LLM provider call (separating reasoning & answer text).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LlmResponse {
    pub text: String,
    pub thinking: Option<String>,
}

/// Multi-query PGroonga search enrichment gathered during `ThinkingMode::Deep`.
#[derive(Debug, Clone, Default)]
pub struct DeepSearchEnrichment {
    pub queries: Vec<String>,
    pub article_hits: Vec<SearchArticleHit>,
    pub case_hits: Vec<CaseSearchHit>,
    pub extra_citations: Vec<AssistantCitation>,
}

fn control_char_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\x00-\x1f\x7f]").unwrap())
}

fn keyword_token_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"[一-龥々ヶヵ]{2,}|[ァ-ヶー]{2,}|[A-Za-z][A-Za-z0-9_-]{1,}|第[一二三四五六七八九十百千0-9０-９]+条(?:の[一二三四五六七八九十百千0-9０-９]+)?",
        )
        .unwrap()
    })
}

fn digit_unit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[0-9０-９]{1,2}[日箇月年割項号条]").unwrap())
}

fn pure_kanji_4plus_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[一-龥々]{4,}$").unwrap())
}

fn norm_sentence_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:解するのが相当|解すべき|というべき|いうべきである|に当たる|に該当する|違反する|違法と|違憲|合憲|判断枠組み|相当因果関係|裁量権|権利の濫用|許されない|認められる|認められない)",
        )
        .unwrap()
    })
}

fn page_num_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*(?:[-－―]\s*\d+\s*[-－―]|\d{1,4})\s*$").unwrap())
}

fn proviso_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"。\s*ただし[、,]").unwrap())
}

fn numbered_item_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:[１-９1-9][　\s]|[⑴-⑼（(][１-９1-9]|[ア-ン][　\s]|第[１-９1-9一二三四五六七八九十])")
            .unwrap()
    })
}

fn multi_space_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[ \t]{2,}").unwrap())
}

fn whitespace_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").unwrap())
}

fn honken_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"本件は[、,][^。]+。").unwrap())
}

fn leading_enum_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[０-９0-9一二三四五六七八九十]+[　\s．.]+").unwrap())
}

fn clean_norm_prefix1_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[）)』」\s]*(?:について|は、|の)?\s*").unwrap())
}

fn clean_norm_prefix2_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^([０-９0-9一二三四五六七八九十]+[　\s]+)([原被上当本国憲民刑労])").unwrap()
    })
}

fn md_heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^#{1,6}\s+").unwrap())
}

fn md_bullet_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[-*+]\s+").unwrap())
}

fn md_table_sep_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\|[\s:\-|]+\|$").unwrap())
}

fn mark_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"</?mark>").unwrap())
}

fn fallback_split_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\s、。？！?!,.;:・/（）()「」『』]+").unwrap())
}

fn court_priority(court_group: &str) -> u8 {
    match court_group {
        "supreme" => 0,
        "ip_high" => 1,
        "high" => 2,
        "district" => 3,
        "summary" => 4,
        "other" => 5,
        _ => 9,
    }
}

pub fn provider_default_model(provider: AssistantProvider) -> &'static str {
    match provider {
        AssistantProvider::Local => DEFAULT_LOCAL_MODEL,
        AssistantProvider::Ollama => "qwen3:14b",
        AssistantProvider::OpenaiCompat => "gpt-6.2-sol",
        AssistantProvider::Gemini => "gemini-4-neon",
        AssistantProvider::Anthropic => "claude-sonnet-4-6",
    }
}

pub fn provider_default_base_url(provider: AssistantProvider) -> &'static str {
    match provider {
        AssistantProvider::Local => "",
        AssistantProvider::Ollama => DEFAULT_OLLAMA_BASE_URL,
        AssistantProvider::OpenaiCompat => "https://api.openai.com/v1",
        AssistantProvider::Gemini => "https://generativelanguage.googleapis.com",
        AssistantProvider::Anthropic => "https://api.anthropic.com",
    }
}

pub fn provider_label(provider: AssistantProvider) -> &'static str {
    match provider {
        AssistantProvider::Local => "ローカル RAG（APIキー不要）",
        AssistantProvider::Ollama => "Ollama（ローカルLLM）",
        AssistantProvider::OpenaiCompat => "OpenAI / LM Studio 互換",
        AssistantProvider::Gemini => "Google Gemini",
        AssistantProvider::Anthropic => "Anthropic Claude",
    }
}

pub fn supported_providers_json() -> Vec<Value> {
    vec![
        json!({
            "id": "local",
            "label": "ローカル RAG（APIキー不要）",
            "requires_api_key": false,
            "default_model": DEFAULT_LOCAL_MODEL,
            "default_base_url": "",
            "recommended_models": [DEFAULT_LOCAL_MODEL],
            "description": "法令本文・定義・準用展開・未施行改正・判例から即時に根拠付き解説を生成します。",
        }),
        json!({
            "id": "ollama",
            "label": "Ollama（ローカルLLM）",
            "requires_api_key": false,
            "default_model": "qwen3:14b",
            "default_base_url": DEFAULT_OLLAMA_BASE_URL,
            "recommended_models": ["qwen3:14b", "qwen2.5:14b", "gemma3:12b", "gpt-oss:20b"],
            "description": "ローカル起動中の Ollama へ法令コンテキストを注入して回答を生成します。",
        }),
        json!({
            "id": "openai_compat",
            "label": "OpenAI / LM Studio 互換",
            "requires_api_key": true,
            "default_model": "gpt-6.2-sol",
            "default_base_url": "https://api.openai.com/v1",
            "recommended_models": ["gpt-6.2-sol", "gpt-6.2-astra", "gpt-6-luna", "gpt-6.1-terra"],
            "description": "OpenAI API、LM Studio、vLLM 等の OpenAI 互換チャットエンドポイントに接続します。",
        }),
        json!({
            "id": "gemini",
            "label": "Google Gemini",
            "requires_api_key": true,
            "default_model": "gemini-4-neon",
            "default_base_url": "https://generativelanguage.googleapis.com",
            "recommended_models": [
                "gemini-4-neon",
                "gemini-4-carbon",
                "gemini-4-hydrogen",
                "gemini-3.8-flash",
                "gemini-3.5-flash-lite",
            ],
            "description": "Google Gemini API（Generative Language API）で条文・判例を詳細分析します。",
        }),
        json!({
            "id": "anthropic",
            "label": "Anthropic Claude",
            "requires_api_key": true,
            "default_model": "claude-sonnet-4-6",
            "default_base_url": "https://api.anthropic.com",
            "recommended_models": [
                "claude-sonnet-4-6",
                "claude-opus-4-6",
                "claude-haiku-4-5-20251001",
                "claude-sonnet-5-5",
                "claude-opus-5-5",
            ],
            "description": "Anthropic Messages API（Claude）で高精度な法令解釈・改正分析を行います。",
        }),
    ]
}

const JP_STOPWORDS: &[&str] = &[
    "これ", "それ", "あれ", "どれ", "この", "その", "どの", "ここ", "そこ", "こと", "もの",
    "ため", "よう", "とき", "場合", "について", "とは", "ですか", "ますか", "ください",
    "教えて", "教えてください", "説明", "解説", "要約", "まとめ", "意味", "内容", "どう",
    "なぜ", "いつ", "どこ", "だれ", "誰", "何", "なに", "ある", "いる", "する", "なる",
    "れる", "られる", "できる", "あり", "なし", "ない", "条文", "規定", "法律", "法令",
    "判例", "判決", "本条", "本件", "the", "and", "for", "with", "that", "this", "what",
    "how", "does", "under", "from", "into", "are", "is",
];

fn is_stopword(token: &str) -> bool {
    let low = token.to_ascii_lowercase();
    JP_STOPWORDS.iter().any(|&sw| sw == token || sw == low)
}

// ---------------------------------------------------------------------------
// Security, Masking & SSE Parsing Helpers
// ---------------------------------------------------------------------------

/// Minimum key length for which [`mask_key_hint`] reveals a 7-char prefix and 4-char suffix.
const MIN_KEY_LEN_FOR_HINT: usize = 24;

/// Whether two provider base URLs denote the same endpoint (case-insensitive, ignoring
/// surrounding whitespace and trailing slashes).
fn same_endpoint(a: &str, b: &str) -> bool {
    a.trim()
        .trim_end_matches('/')
        .eq_ignore_ascii_case(b.trim().trim_end_matches('/'))
}

/// Return a non-sensitive masked preview of an API key (never exposes middle secret).
pub fn mask_key_hint(key: &str) -> String {
    let cleaned = key.trim();
    if cleaned.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = cleaned.chars().collect();
    // Short tokens (self-hosted gateways, LM Studio, ...) would be mostly revealed by an
    // 11-character preview, so only long provider keys get a prefix/suffix hint.
    if chars.len() >= MIN_KEY_LEN_FOR_HINT {
        let prefix: String = chars[..7].iter().collect();
        let suffix: String = chars[chars.len() - 4..].iter().collect();
        format!("{prefix}•••{suffix}")
    } else {
        "••••".to_string()
    }
}

/// Strip surrounding quotes and incidental whitespace/line-breaks from pasted API keys.
pub fn sanitize_api_key_input(raw_key: &str) -> String {
    let mut cleaned: String = raw_key
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '\t' | ' '))
        .collect();
    let bytes = cleaned.as_bytes();
    if bytes.len() >= 2
        && bytes[0] == bytes[bytes.len() - 1]
        && (bytes[0] == b'\'' || bytes[0] == b'"')
    {
        cleaned = cleaned[1..cleaned.len() - 1].to_string();
    }
    cleaned
}

/// Sanitize error message by redacting secrets, removing control characters, and truncating.
pub fn sanitize_error_reason(raw_msg: &str, secrets: &[&str]) -> String {
    let mut msg = raw_msg.to_string();
    for secret in secrets {
        if secret.len() >= 4 {
            msg = msg.replace(secret, "***");
        }
    }
    msg = control_char_re().replace_all(&msg, " ").trim().to_string();
    let chars: Vec<char> = msg.chars().collect();
    if chars.len() > 180 {
        let clipped: String = chars[..177].iter().collect();
        format!("{clipped}...")
    } else {
        msg
    }
}

/// Extract a concise error message from an upstream JSON/text HTTP error body.
pub fn extract_http_error_detail(status_code: u16, reason: &str, raw_body: &str) -> String {
    let trimmed = raw_body.trim();
    if !trimmed.is_empty() {
        if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
            if let Some(obj) = parsed.as_object() {
                if let Some(err_val) = obj.get("error") {
                    if let Some(err_obj) = err_val.as_object() {
                        for k in ["message", "detail", "type"] {
                            if let Some(s) = err_obj.get(k).and_then(|v| v.as_str()) {
                                let s = s.trim();
                                if !s.is_empty() {
                                    return format!("HTTP {status_code}: {s}");
                                }
                            }
                        }
                    } else if let Some(s) = err_val.as_str() {
                        let s = s.trim();
                        if !s.is_empty() {
                            return format!("HTTP {status_code}: {s}");
                        }
                    }
                }
                for k in ["message", "detail", "error_description"] {
                    if let Some(s) = obj.get(k).and_then(|v| v.as_str()) {
                        let s = s.trim();
                        if !s.is_empty() {
                            return format!("HTTP {status_code}: {s}");
                        }
                    }
                }
            }
        }
        // Non-JSON bodies are deliberately not echoed: with a caller-chosen base URL they would
        // turn the provider test into a way to read responses of arbitrary internal services.
    }
    format!("HTTP {status_code}: {reason}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AnthropicSseDelta {
    Thinking(String),
    Text(String),
}

/// Process a single decoded SSE line from Anthropic Messages streaming API,
/// capturing both `thinking_delta` and `text_delta` content blocks.
fn process_anthropic_sse_line_full(
    line: &str,
    text_out: &mut String,
    thinking_out: &mut String,
) -> Result<Option<AnthropicSseDelta>, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let Some(rest) = trimmed.strip_prefix("data:") else {
        return Ok(None);
    };
    let data_str = rest.trim();
    if data_str.is_empty() || data_str == "[DONE]" {
        return Ok(None);
    }
    let Ok(evt) = serde_json::from_str::<Value>(data_str) else {
        return Ok(None);
    };
    let Some(obj) = evt.as_object() else {
        return Ok(None);
    };
    match obj.get("type").and_then(|v| v.as_str()) {
        Some("content_block_delta") => {
            if let Some(delta) = obj.get("delta").and_then(|v| v.as_object()) {
                match delta.get("type").and_then(|v| v.as_str()) {
                    Some("text_delta") => {
                        if let Some(txt) = delta.get("text").and_then(|v| v.as_str()) {
                            text_out.push_str(txt);
                            if !txt.is_empty() {
                                return Ok(Some(AnthropicSseDelta::Text(txt.to_string())));
                            }
                        }
                    }
                    Some("thinking_delta") => {
                        if let Some(thk) = delta.get("thinking").and_then(|v| v.as_str()) {
                            thinking_out.push_str(thk);
                            if !thk.is_empty() {
                                return Ok(Some(AnthropicSseDelta::Thinking(thk.to_string())));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Some("error") => {
            let msg = match obj.get("error") {
                Some(Value::Object(err_obj)) => err_obj
                    .get("message")
                    .or_else(|| err_obj.get("type"))
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| Value::Object(err_obj.clone()).to_string()),
                Some(Value::String(s)) if !s.is_empty() => s.clone(),
                Some(other) => other.to_string(),
                None => "Anthropic stream error".to_string(),
            };
            return Err(format!("Anthropic stream error: {msg}"));
        }
        _ => {}
    }
    Ok(None)
}

/// Parse an Anthropic `text/event-stream` byte slice synchronously, returning `(text, thinking)`.
pub fn parse_anthropic_sse_bytes_with_thinking(raw: &[u8]) -> Result<(String, String), String> {
    let text = String::from_utf8_lossy(raw);
    let mut text_out = String::new();
    let mut thinking_out = String::new();
    for line in text.lines() {
        process_anthropic_sse_line_full(line, &mut text_out, &mut thinking_out)?;
    }
    Ok((text_out, thinking_out))
}

/// Parse an Anthropic `text/event-stream` byte slice synchronously (also used in unit tests).
pub fn parse_anthropic_sse_bytes(raw: &[u8]) -> Result<String, String> {
    let (text_out, _thinking_out) = parse_anthropic_sse_bytes_with_thinking(raw)?;
    Ok(text_out)
}

async fn emit_anthropic_delta(
    delta_opt: Option<AnthropicSseDelta>,
    tx: Option<&mpsc::Sender<AssistantStreamEvent>>,
    step_done: &mut bool,
    thinking_started_at: Instant,
    done_ms: &mut Option<i64>,
) {
    let Some(tx) = tx else {
        return;
    };
    match delta_opt {
        Some(AnthropicSseDelta::Thinking(delta)) => {
            let _ = tx.send(AssistantStreamEvent::ThinkingDelta { delta }).await;
        }
        Some(AnthropicSseDelta::Text(delta)) => {
            if !*step_done {
                *step_done = true;
                let ms = thinking_started_at.elapsed().as_millis() as i64;
                *done_ms = Some(ms);
                let _ = tx
                    .send(AssistantStreamEvent::Step(ThinkingStep {
                        phase: "thinking".to_string(),
                        label: "思考完了".to_string(),
                        detail: None,
                        status: "done".to_string(),
                        duration_ms: Some(ms),
                    }))
                    .await;
                let _ = tx
                    .send(AssistantStreamEvent::Step(ThinkingStep {
                        phase: "generate".to_string(),
                        label: "回答を生成中…".to_string(),
                        detail: None,
                        status: "running".to_string(),
                        duration_ms: None,
                    }))
                    .await;
            }
            let _ = tx.send(AssistantStreamEvent::TextDelta { delta }).await;
        }
        None => {}
    }
}

/// Read an Anthropic `text/event-stream` incrementally from a `reqwest::Response` byte stream,
/// resetting the read timeout per chunk and optionally forwarding live `ThinkingDelta` /
/// `TextDelta` SSE events as tokens arrive.
async fn parse_anthropic_sse_response_stream(
    resp: reqwest::Response,
    event_tx: Option<&mpsc::Sender<AssistantStreamEvent>>,
    thinking_step_done: &mut bool,
    thinking_started_at: Instant,
    thinking_done_ms: &mut Option<i64>,
) -> Result<LlmResponse, String> {
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut text_out = String::new();
    let mut thinking_out = String::new();
    let chunk_timeout = Duration::from_secs(LIVE_LLM_TIMEOUT_SECS);

    loop {
        let next = tokio::time::timeout(chunk_timeout, stream.next())
            .await
            .map_err(|_| "Anthropic stream timed out waiting for next chunk".to_string())?;
        let Some(chunk_res) = next else {
            break;
        };
        let chunk = chunk_res.map_err(|e| format!("Anthropic stream read error: {e}"))?;
        if buf.len().saturating_add(chunk.len()) > MAX_SSE_LINE_BYTES {
            return Err(format!(
                "Anthropic SSE line exceeded size limit ({MAX_SSE_LINE_BYTES} bytes)"
            ));
        }
        buf.extend_from_slice(&chunk);

        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            let delta = process_anthropic_sse_line_full(&line, &mut text_out, &mut thinking_out)?;
            if text_out.len().saturating_add(thinking_out.len()) > MAX_SSE_ACCUMULATED_BYTES {
                return Err(format!(
                    "Anthropic SSE response exceeded total size limit ({MAX_SSE_ACCUMULATED_BYTES} bytes)"
                ));
            }
            emit_anthropic_delta(
                delta,
                event_tx,
                thinking_step_done,
                thinking_started_at,
                thinking_done_ms,
            )
            .await;
        }
    }

    if !buf.is_empty() {
        let line = String::from_utf8_lossy(&buf);
        let delta = process_anthropic_sse_line_full(&line, &mut text_out, &mut thinking_out)?;
        emit_anthropic_delta(
            delta,
            event_tx,
            thinking_step_done,
            thinking_started_at,
            thinking_done_ms,
        )
        .await;
    }

    let thinking = {
        let t = thinking_out.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    };
    Ok(LlmResponse {
        text: text_out,
        thinking,
    })
}

/// Extract optional `<think>...</think>` reasoning blocks from reasoning models (Qwen3/DeepSeek-R1).
fn split_think_tags(raw: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    if let Some(start) = trimmed.find("<think>") {
        if let Some(end_rel) = trimmed[start + 7..].find("</think>") {
            let end = start + 7 + end_rel;
            let think_part = trimmed[start + 7..end].trim();
            let mut rest = String::new();
            rest.push_str(trimmed[..start].trim());
            let after = trimmed[end + 8..].trim();
            if !rest.is_empty() && !after.is_empty() {
                rest.push_str("\n\n");
            }
            rest.push_str(after);
            let thinking = (!think_part.is_empty()).then(|| think_part.to_string());
            return (rest, thinking);
        }
    }
    (trimmed.to_string(), None)
}

/// Check whether `temperature` should be proactively omitted for newer Claude models.
pub fn should_omit_anthropic_temperature(model: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    const OMIT_PREFIXES: &[&str] = &[
        "claude-opus-5",
        "claude-sonnet-5",
        "claude-haiku-5",
        "claude-fable",
        "claude-opus-4-7",
        "claude-opus-4-8",
    ];
    OMIT_PREFIXES.iter().any(|p| lower.contains(p))
}

// ---------------------------------------------------------------------------
// Text & Legal Structure Helpers
// ---------------------------------------------------------------------------

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let s = text.trim();
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let clipped: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", clipped.trim_end())
}

fn strip_md_line(text: &str) -> String {
    let s = text.trim();
    let s = md_heading_re().replace(s, "");
    let s = md_bullet_re().replace(&s, "");
    s.trim().to_string()
}

pub fn detect_modality(text: &str) -> &'static str {
    static RE_JUNYO: OnceLock<Regex> = OnceLock::new();
    static RE_PROHIB: OnceLock<Regex> = OnceLock::new();
    static RE_OBLIG: OnceLock<Regex> = OnceLock::new();
    static RE_DEEM: OnceLock<Regex> = OnceLock::new();
    static RE_PRESUME: OnceLock<Regex> = OnceLock::new();
    static RE_DEF: OnceLock<Regex> = OnceLock::new();
    static RE_EFFECT: OnceLock<Regex> = OnceLock::new();
    static RE_DISCR: OnceLock<Regex> = OnceLock::new();
    static RE_PRINCIPLE: OnceLock<Regex> = OnceLock::new();

    if RE_JUNYO
        .get_or_init(|| Regex::new(r"準用(?:する|される|するものとする)|読み替える(?:ものとする)?").unwrap())
        .is_match(text)
    {
        return "準用・読替え規定";
    }
    if RE_PROHIB
        .get_or_init(|| Regex::new(r"してはならない|することができない|を禁止する").unwrap())
        .is_match(text)
    {
        return "禁止規定";
    }
    if RE_OBLIG
        .get_or_init(|| Regex::new(r"なければならない|を要する|義務を負う").unwrap())
        .is_match(text)
    {
        return "義務規定";
    }
    if RE_DEEM
        .get_or_init(|| Regex::new(r"とみなす|ものとみなす").unwrap())
        .is_match(text)
    {
        return "みなし規定";
    }
    if RE_PRESUME
        .get_or_init(|| Regex::new(r"と推定する|ものと推定する").unwrap())
        .is_match(text)
    {
        return "推定規定";
    }
    if RE_DEF
        .get_or_init(|| Regex::new(r"をいう。?$|とは、.*をいう").unwrap())
        .is_match(text)
    {
        return "定義規定";
    }
    if RE_EFFECT
        .get_or_init(|| Regex::new(r"責任を負う|罰する|処する|過料|無効とする|効力を生じない").unwrap())
        .is_match(text)
    {
        return "効果・責任規定";
    }
    if RE_DISCR
        .get_or_init(|| Regex::new(r"することができる|できる。?$|与えることができる").unwrap())
        .is_match(text)
    {
        return "権限・任意規定";
    }
    if RE_PRINCIPLE
        .get_or_init(|| Regex::new(r"とする。?$|による。?$|例による").unwrap())
        .is_match(text)
    {
        return "原則・基準規定";
    }
    "一般規定"
}

/// Split a statutory paragraph into `(main clause / 本文, proviso / ただし書)`.
pub fn split_main_and_proviso(text: &str) -> (String, Option<String>) {
    let Some(mat) = proviso_re().find(text) else {
        return (text.trim().to_string(), None);
    };
    let split_at = mat.start() + '。'.len_utf8();
    let main_part = text[..split_at].trim().to_string();
    let proviso_part = text[split_at..].trim().to_string();
    if proviso_part.is_empty() {
        (main_part, None)
    } else {
        (main_part, Some(proviso_part))
    }
}

#[derive(Debug, Clone)]
struct ParagraphBlock {
    para_num: i32,
    texts: Vec<String>,
    items: Vec<(ParagraphKind, String)>,
    table_rows: Vec<String>,
}

fn group_article_paragraphs(paragraphs: &[ParsedParagraph]) -> Vec<ParagraphBlock> {
    let mut blocks: Vec<ParagraphBlock> = Vec::new();
    for p in paragraphs {
        let s = p.text.trim();
        if matches!(p.kind, ParagraphKind::Blank | ParagraphKind::Heading) || s.is_empty() {
            continue;
        }
        if s.starts_with('|') {
            if blocks.is_empty() {
                blocks.push(ParagraphBlock {
                    para_num: p.para_num.unwrap_or(1),
                    texts: Vec::new(),
                    items: Vec::new(),
                    table_rows: Vec::new(),
                });
            }
            blocks.last_mut().unwrap().table_rows.push(s.to_string());
            continue;
        }
        if matches!(p.kind, ParagraphKind::Item | ParagraphKind::Subitem) {
            if blocks.is_empty() {
                blocks.push(ParagraphBlock {
                    para_num: p.para_num.unwrap_or(1),
                    texts: Vec::new(),
                    items: Vec::new(),
                    table_rows: Vec::new(),
                });
            }
            blocks
                .last_mut()
                .unwrap()
                .items
                .push((p.kind, strip_md_line(s)));
            continue;
        }
        let p_num = p.para_num.unwrap_or((blocks.len() + 1) as i32);
        blocks.push(ParagraphBlock {
            para_num: p_num,
            texts: vec![s.to_string()],
            items: Vec::new(),
            table_rows: Vec::new(),
        });
    }
    blocks
}

fn split_sentences_after_period(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (idx, ch) in text.char_indices() {
        if ch == '。' {
            let end = idx + ch.len_utf8();
            let seg = text[start..end].trim();
            if !seg.is_empty() {
                out.push(seg);
            }
            start = end;
        }
    }
    if start < text.len() {
        let rem = text[start..].trim();
        if !rem.is_empty() {
            out.push(rem);
        }
    }
    out
}

fn clean_judgment_lines(lines: &[&str]) -> String {
    let mut out: Vec<String> = Vec::new();
    for raw in lines {
        let s = raw.trim();
        if s.is_empty() || page_num_line_re().is_match(s) {
            continue;
        }
        if out.is_empty() {
            out.push(s.to_string());
        } else if numbered_item_prefix_re().is_match(s) {
            out.push(format!("\n{s}"));
        } else {
            out.push(s.to_string());
        }
    }
    let joined = out.concat();
    multi_space_re().replace_all(&joined, " ").trim().to_string()
}

pub fn extract_case_excerpts(detail: &CaseDetailResponse) -> (String, String, String) {
    if detail.lines.is_empty() {
        return (String::new(), String::new(), String::new());
    }

    let slice_lines = |start_line: i32, end_line: Option<i32>, max_lines: usize| -> String {
        let mut picked: Vec<&str> = Vec::new();
        for ln in &detail.lines {
            if ln.line_no < start_line {
                continue;
            }
            if let Some(end) = end_line {
                if ln.line_no >= end {
                    break;
                }
            }
            picked.push(ln.text.as_str());
            if picked.len() >= max_lines {
                break;
            }
        }
        clean_judgment_lines(&picked)
    };

    let mut shuben = String::new();
    let mut facts = String::new();
    let mut holding = String::new();

    for (idx, sec) in detail.sections.iter().enumerate() {
        let norm_title = whitespace_re().replace_all(&sec.title, "");
        let next_line = detail.sections.get(idx + 1).map(|s| s.line_no);

        if shuben.is_empty() && norm_title.contains("主文") {
            shuben = slice_lines(sec.line_no + 1, next_line, 35);
        } else if facts.is_empty()
            && (norm_title.contains("事案の概要") || norm_title.contains("事実の概要"))
        {
            facts = slice_lines(sec.line_no + 1, next_line, 55);
        } else if holding.is_empty()
            && (norm_title.contains("当裁判所の判断")
                || norm_title.contains("裁判所の判断")
                || norm_title.contains("上告理由")
                || norm_title.contains("国家賠償請求について")
                || norm_title.contains("争点に対する判断"))
        {
            holding = slice_lines(sec.line_no + 1, next_line, 65);
        }
    }

    if facts.is_empty() {
        if let Some(reason_sec) = detail
            .sections
            .iter()
            .find(|s| whitespace_re().replace_all(&s.title, "").contains("理由"))
        {
            facts = slice_lines(reason_sec.line_no + 1, None, 45);
        } else {
            facts = slice_lines(1, None, 40);
        }
    }

    if holding.is_empty() {
        if let Some(concl_sec) = detail
            .sections
            .iter()
            .find(|s| whitespace_re().replace_all(&s.title, "").contains("結論"))
        {
            holding = slice_lines(concl_sec.line_no + 1, None, 35);
        }
    }

    if holding.is_empty() {
        let head_lines: Vec<&str> = detail
            .lines
            .iter()
            .take(350)
            .map(|l| l.text.as_str())
            .collect();
        let full_joined = clean_judgment_lines(&head_lines);
        let mut norm_hits: Vec<String> = Vec::new();
        for sent in split_sentences_after_period(&full_joined) {
            if sent.chars().count() >= 25 && norm_sentence_re().is_match(sent) {
                norm_hits.push(sent.to_string());
                if norm_hits.len() >= 4 {
                    break;
                }
            }
        }
        if !norm_hits.is_empty() {
            holding = norm_hits.join("\n");
        }
    }

    (
        truncate_chars(&shuben, 900),
        truncate_chars(&facts, 1400),
        truncate_chars(&holding, 1400),
    )
}

fn extract_first_sentence(text: &str, max_chars: usize) -> String {
    if text.is_empty() {
        return String::new();
    }
    let flat = whitespace_re().replace_all(text, " ").trim().to_string();
    if let Some(m) = honken_re().find(&flat) {
        return truncate_chars(m.as_str(), max_chars);
    }
    let parts = split_sentences_after_period(&flat);
    if let Some(first_raw) = parts.first() {
        let stripped = leading_enum_re().replace(first_raw, "").trim().to_string();
        let chosen = if stripped.is_empty() {
            *first_raw
        } else {
            stripped.as_str()
        };
        return truncate_chars(chosen, max_chars);
    }
    truncate_chars(&flat, max_chars)
}

fn arabic_to_kanji_digits(s: &str) -> String {
    s.chars()
        .map(|ch| match ch {
            '0' | '０' => '〇',
            '1' | '１' => '一',
            '2' | '２' => '二',
            '3' | '３' => '三',
            '4' | '４' => '四',
            '5' | '５' => '五',
            '6' | '６' => '六',
            '7' | '７' => '七',
            '8' | '８' => '八',
            '9' | '９' => '九',
            other => other,
        })
        .collect()
}

pub fn extract_keywords(question: &str) -> Vec<String> {
    let raw = question.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    let mut tokens: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    fn push_token(tok: &str, seen: &mut HashSet<String>, tokens: &mut Vec<String>) {
        let t = tok.trim();
        let low = t.to_lowercase();
        if t.chars().count() < 2 || is_stopword(t) {
            return;
        }
        if seen.insert(low) {
            tokens.push(t.to_string());
        }
    }

    for m in digit_unit_re().find_iter(raw) {
        push_token(m.as_str(), &mut seen, &mut tokens);
        let kanji = arabic_to_kanji_digits(m.as_str());
        push_token(&kanji, &mut seen, &mut tokens);
    }

    for m in keyword_token_re().find_iter(raw) {
        let tok = m.as_str().trim();
        push_token(tok, &mut seen, &mut tokens);
        if pure_kanji_4plus_re().is_match(tok) {
            let chars: Vec<char> = tok.chars().collect();
            let head2: String = chars[..2].iter().collect();
            push_token(&head2, &mut seen, &mut tokens);
            if chars.len() >= 5 {
                let tail4: String = chars[chars.len() - 4..].iter().collect();
                push_token(&tail4, &mut seen, &mut tokens);
            }
            let tail2: String = chars[chars.len() - 2..].iter().collect();
            push_token(&tail2, &mut seen, &mut tokens);
        }
    }

    if tokens.is_empty() {
        for piece in fallback_split_re().split(raw) {
            push_token(piece, &mut seen, &mut tokens);
        }
    }

    tokens.truncate(12);
    tokens
}

fn pick_fts_candidates(keywords: &[String], fallback_query: &str) -> Vec<String> {
    let trigram: Vec<&String> = keywords.iter().filter(|k| k.chars().count() >= 3).collect();
    let mut cands: Vec<String> = Vec::new();
    if trigram.len() >= 2 {
        cands.push(format!("{} {}", trigram[0], trigram[1]));
    }
    for kw in &trigram {
        if !cands.contains(*kw) {
            cands.push((*kw).clone());
        }
        if cands.len() >= 3 {
            break;
        }
    }
    // PGroonga natively supports 2-char CJK queries, so also fall back to 2-char keywords
    if cands.is_empty() {
        for kw in keywords {
            if kw.chars().count() >= 2 && !cands.contains(kw) {
                cands.push(kw.clone());
                if cands.len() >= 3 {
                    break;
                }
            }
        }
    }
    if cands.is_empty() {
        let clean_fb: String = fallback_query.trim().chars().take(32).collect();
        if clean_fb.chars().count() >= 2 {
            cands.push(clean_fb);
        }
    }
    cands.truncate(3);
    cands
}

fn match_distinct_keywords(text_low: &str, keywords: &[String]) -> Vec<String> {
    let mut sorted: Vec<&String> = keywords.iter().collect();
    sorted.sort_by_key(|b| std::cmp::Reverse(b.chars().count()));
    let mut matched: Vec<String> = Vec::new();
    for kw in sorted {
        let kl = kw.to_lowercase();
        if text_low.contains(&kl) {
            if matched.iter().any(|ex| ex.to_lowercase().contains(&kl)) {
                continue;
            }
            matched.push(kw.clone());
        }
    }
    matched
}

fn clean_norm_sentence(sent: &str) -> String {
    let s = whitespace_re().replace_all(sent, " ");
    let s = clean_norm_prefix1_re().replace(s.trim(), "");
    let s = clean_norm_prefix2_re().replace(&s, "$2");
    s.trim().to_string()
}

type CitationKey = (u8, Option<String>, Option<String>, Option<String>);

pub fn dedupe_citations(items: Vec<AssistantCitation>, max_items: usize) -> Vec<AssistantCitation> {
    let mut out = Vec::with_capacity(items.len().min(max_items));
    let mut seen: HashSet<CitationKey> = HashSet::new();
    for c in items {
        let kind_tag = match c.kind {
            TargetKind::Article => 0u8,
            TargetKind::Case => 1u8,
        };
        let key = (kind_tag, c.law_path.clone(), c.file.clone(), c.case_id.clone());
        if seen.insert(key) {
            out.push(c);
            if out.len() >= max_items {
                break;
            }
        }
    }
    out
}

fn file_stem(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name)
        .to_string()
}

// ---------------------------------------------------------------------------
// Grounded Legal Context Bundle & Corpus Search Trait
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextTargetKind {
    Article,
    Case,
    Corpus,
}

#[derive(Debug, Clone, Default)]
pub struct MishikoChangeInfo {
    pub status: String,
    pub in_force_date: Option<String>,
    pub promulgated_date: Option<String>,
    pub date_note: Option<String>,
    pub amending_law: Option<String>,
    pub commit_sha: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LegalContextBundle {
    pub target_kind: ContextTargetKind,
    pub title: String,
    pub subtitle: String,
    pub badges: Vec<String>,
    pub citations: Vec<AssistantCitation>,
    pub prompt_text: String,

    // Article-specific fields
    pub law_summary: Option<LawSummary>,
    pub law_path: Option<String>,
    pub file_name: Option<String>,
    pub article_num: String,
    pub caption: String,
    pub as_of_date: Option<String>,
    pub resolved_in_force_date: Option<String>,
    pub raw_markdown: String,
    pub parsed: Option<ParsedArticleResult>,
    pub definitions: Vec<DefinitionInfo>,
    pub outgoing_refs: Vec<ReferenceSummary>,
    pub same_law_incoming: Vec<IncomingReference>,
    pub cross_law_incoming: Vec<IncomingReference>,
    pub cross_exact_total: i64,
    pub cross_law_level_total: i64,
    pub junyo: Option<ArticleJunyoResponse>,
    /// Optional lookup `(target_law, target_file) -> Option<in_force_date>` for junyo targets that have pending mishiko.
    pub junyo_target_mishiko: HashMap<(String, String), Option<String>>,
    pub mishiko_change: Option<MishikoChangeInfo>,
    pub mishiko_diff: Option<ArticleDiffResponse>,
    pub law_mishiko_count: usize,
    pub law_mishiko_next_date: Option<String>,
    pub history_revisions: Vec<RevisionEntry>,
    pub history_total: usize,
    pub cases_exact_total: i64,
    pub cases_law_total: i64,
    pub top_cases: Vec<CaseSummary>,
    pub cases_are_law_level: bool,
    pub diagnostics: Option<ArticleDiagnosticsResponse>,
    pub bilingual: Option<BilingualArticleResponse>,

    // Case-specific fields
    pub case_detail: Option<CaseDetailResponse>,
    pub shuben: String,
    pub facts_excerpt: String,
    pub holding_excerpt: String,
    pub amended_statutes: Vec<CitedStatute>,
    pub unamended_statutes: Vec<CitedStatute>,
}

impl LegalContextBundle {
    pub fn corpus(question: &str) -> Self {
        Self {
            target_kind: ContextTargetKind::Corpus,
            title: "法令・判例コーパス横断検索".to_string(),
            subtitle: String::new(),
            badges: vec!["横断リサーチ".to_string()],
            citations: Vec::new(),
            prompt_text: format!("ユーザー質問: {}", question.trim()),
            law_summary: None,
            law_path: None,
            file_name: None,
            article_num: String::new(),
            caption: String::new(),
            as_of_date: None,
            resolved_in_force_date: None,
            raw_markdown: String::new(),
            parsed: None,
            definitions: Vec::new(),
            outgoing_refs: Vec::new(),
            same_law_incoming: Vec::new(),
            cross_law_incoming: Vec::new(),
            cross_exact_total: 0,
            cross_law_level_total: 0,
            junyo: None,
            junyo_target_mishiko: HashMap::new(),
            mishiko_change: None,
            mishiko_diff: None,
            law_mishiko_count: 0,
            law_mishiko_next_date: None,
            history_revisions: Vec::new(),
            history_total: 0,
            cases_exact_total: 0,
            cases_law_total: 0,
            top_cases: Vec::new(),
            cases_are_law_level: false,
            diagnostics: None,
            bilingual: None,
            case_detail: None,
            shuben: String::new(),
            facts_excerpt: String::new(),
            holding_excerpt: String::new(),
            amended_statutes: Vec::new(),
            unamended_statutes: Vec::new(),
        }
    }

    /// Assemble a complete `LegalContextBundle` for an article from pre-fetched components,
    /// computing badges, deduplicated clickable citations, combined definitions, and the 12k-char prompt.
    pub fn from_article_parts(mut input: ArticleBundleInput) -> Self {
        let article_num = if !input.parsed.article_num.is_empty() {
            input.parsed.article_num.clone()
        } else {
            file_stem(&input.file_name)
        };
        let caption = input.parsed.caption.clone();

        // Combine definitions declared in article + DefSpan definitions used in article
        let mut combined_defs: Vec<DefinitionInfo> = Vec::new();
        let mut seen_defs: HashSet<(String, String, String)> = HashSet::new();
        for d in &input.parsed.definitions_in_article {
            let k = (d.term.clone(), d.def_law.clone(), d.def_file.clone());
            if seen_defs.insert(k) {
                combined_defs.push(d.clone());
            }
        }
        for p in &input.parsed.paragraphs {
            for sp in &p.spans {
                if let ArticleSpan::Definition(ds) = sp {
                    let k = (ds.term.clone(), ds.def_law.clone(), ds.def_file.clone());
                    if seen_defs.insert(k) {
                        combined_defs.push(DefinitionInfo {
                            term: ds.term.clone(),
                            def_kind: ds.def_kind.clone(),
                            def_law: ds.def_law.clone(),
                            def_file: ds.def_file.clone(),
                            def_article_num: ds.def_article_num.clone(),
                            def_para: ds.def_para,
                            def_text: ds.def_text.clone(),
                            scope: "law".to_string(),
                        });
                    }
                }
            }
        }

        // Prioritize top cases (Supreme > IP High > High > District > Summary, decision_date DESC).
        // Retain up to 10 so Deep Thinking mode has full precedent coverage (Balanced uses top 5).
        input.top_cases.sort_by(|a, b| {
            court_priority(&a.court_group)
                .cmp(&court_priority(&b.court_group))
                .then_with(|| {
                    b.decision_date
                        .as_deref()
                        .unwrap_or("0000-00-00")
                        .cmp(a.decision_date.as_deref().unwrap_or("0000-00-00"))
                })
        });
        input.top_cases.truncate(10);

        let title = format!("{} {article_num}", input.law_summary.title);
        let subtitle = if !caption.is_empty() {
            format!("（{caption}）")
        } else if !input.law_summary.law_num.is_empty() {
            input.law_summary.law_num.clone()
        } else {
            input.law_path.clone()
        };

        let mut badges: Vec<String> = Vec::new();
        if !input.law_summary.kind_label.is_empty() {
            badges.push(input.law_summary.kind_label.clone());
        }
        if let Some(ref d) = input.as_of_date {
            badges.push(format!("時点: {d}"));
        }
        if let Some(ref mc) = input.mishiko_change {
            badges.push(format!(
                "未施行改正 ({})",
                mc.in_force_date.as_deref().unwrap_or("時期未定")
            ));
        }
        if let Some(ref j) = input.junyo {
            if j.count > 0 {
                badges.push(format!("準用 {}件", j.count));
            }
        }
        if input.cases_exact_total > 0 {
            badges.push(format!("判例 {}件", input.cases_exact_total));
        } else if input.cases_law_total > 0 {
            badges.push(format!("法令判例 {}件", input.cases_law_total));
        }
        if input.cross_exact_total > 0 {
            badges.push(format!("他法令被参照 {}件", input.cross_exact_total));
        }
        if let Some(ref diag) = input.diagnostics {
            badges.push(format!(
                "複雑度 {:?} ({})",
                diag.metrics.complexity_grade, diag.metrics.complexity_score
            ));
        }

        // Build clickable citations
        let mut raw_citations: Vec<AssistantCitation> = vec![AssistantCitation {
            kind: TargetKind::Article,
            label: format!("{} {article_num}", input.law_summary.title),
            law_path: Some(input.law_path.clone()),
            file: Some(input.file_name.clone()),
            case_id: None,
            badge: Some("対象条文".to_string()),
        }];

        for d in combined_defs.iter().take(5) {
            let is_self = d.def_law == input.law_path && d.def_file == input.file_name;
            if !d.def_law.is_empty() && !d.def_file.is_empty() && !is_self {
                let def_law_title = input
                    .law_title_lookup
                    .get(&d.def_law)
                    .cloned()
                    .unwrap_or_else(|| input.law_summary.title.clone());
                let src_art = if !d.def_article_num.is_empty() {
                    d.def_article_num.clone()
                } else {
                    file_stem(&d.def_file)
                };
                raw_citations.push(AssistantCitation {
                    kind: TargetKind::Article,
                    label: format!("{def_law_title} {src_art}（定義: {}）", d.term),
                    law_path: Some(d.def_law.clone()),
                    file: Some(d.def_file.clone()),
                    case_id: None,
                    badge: Some("定義".to_string()),
                });
            }
        }

        if let Some(ref j) = input.junyo {
            for exp in j.expansions.iter().take(4) {
                raw_citations.push(AssistantCitation {
                    kind: TargetKind::Article,
                    label: format!("{} {}", exp.target_law_title, exp.target_article_num),
                    law_path: Some(exp.target_law.clone()),
                    file: Some(exp.target_file.clone()),
                    case_id: None,
                    badge: Some("準用元".to_string()),
                });
            }
        }

        for r in &input.parsed.outgoing_refs {
            if !r.resolved {
                continue;
            }
            let (Some(ref t_law), Some(ref t_file)) = (&r.target_law, &r.target_file) else {
                continue;
            };
            if t_law == &input.law_path && t_file == &input.file_name {
                continue;
            }
            let t_title = r
                .target_law_title
                .clone()
                .or_else(|| input.law_title_lookup.get(t_law).cloned())
                .unwrap_or_else(|| t_law.clone());
            let ref_lbl = if t_law == &input.law_path {
                format!("{t_title} {}", r.text)
            } else {
                format!("{t_title} {}", file_stem(t_file))
            };
            raw_citations.push(AssistantCitation {
                kind: TargetKind::Article,
                label: truncate_chars(&ref_lbl, 48),
                law_path: Some(t_law.clone()),
                file: Some(t_file.clone()),
                case_id: None,
                badge: Some("参照先".to_string()),
            });
        }

        for inc in input.cross_law_incoming.iter().take(3) {
            let art_lbl = if !inc.source_article_num.is_empty() {
                inc.source_article_num.clone()
            } else {
                file_stem(&inc.source_file)
            };
            raw_citations.push(AssistantCitation {
                kind: TargetKind::Article,
                label: truncate_chars(&format!("{} {art_lbl}", inc.source_law_title), 48),
                law_path: Some(inc.source_law.clone()),
                file: Some(inc.source_file.clone()),
                case_id: None,
                badge: Some(
                    if inc.is_junyo {
                        "他法令準用"
                    } else {
                        "他法令被参照"
                    }
                    .to_string(),
                ),
            });
        }

        for c in input.top_cases.iter().take(5) {
            let name_or_no = if !c.case_name.is_empty() {
                c.case_name.as_str()
            } else {
                c.case_no.as_str()
            };
            let c_label = format!(
                "{} {} {}",
                c.court_group_label,
                c.decision_date.as_deref().unwrap_or(""),
                name_or_no
            )
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
            raw_citations.push(AssistantCitation {
                kind: TargetKind::Case,
                label: truncate_chars(&c_label, 52),
                law_path: None,
                file: None,
                case_id: Some(c.case_id.clone()),
                badge: Some(
                    if c.court_group_label.is_empty() {
                        "判例".to_string()
                    } else {
                        c.court_group_label.clone()
                    },
                ),
            });
        }

        let citations = dedupe_citations(raw_citations, 16);
        let outgoing_refs = input.parsed.outgoing_refs.clone();

        let mut bundle = Self {
            target_kind: ContextTargetKind::Article,
            title,
            subtitle,
            badges,
            citations,
            prompt_text: String::new(),
            law_summary: Some(input.law_summary),
            law_path: Some(input.law_path),
            file_name: Some(input.file_name),
            article_num,
            caption,
            as_of_date: input.as_of_date,
            resolved_in_force_date: input.resolved_in_force_date,
            raw_markdown: input.raw_markdown,
            parsed: Some(input.parsed),
            definitions: combined_defs,
            outgoing_refs,
            same_law_incoming: input.same_law_incoming,
            cross_law_incoming: input.cross_law_incoming,
            cross_exact_total: input.cross_exact_total,
            cross_law_level_total: input.cross_law_level_total,
            junyo: input.junyo,
            junyo_target_mishiko: input.junyo_target_mishiko,
            mishiko_change: input.mishiko_change,
            mishiko_diff: input.mishiko_diff,
            law_mishiko_count: input.law_mishiko_count,
            law_mishiko_next_date: input.law_mishiko_next_date,
            history_revisions: input.history_revisions,
            history_total: input.history_total,
            cases_exact_total: input.cases_exact_total,
            cases_law_total: input.cases_law_total,
            top_cases: input.top_cases,
            cases_are_law_level: input.cases_are_law_level,
            diagnostics: input.diagnostics,
            bilingual: input.bilingual,
            case_detail: None,
            shuben: String::new(),
            facts_excerpt: String::new(),
            holding_excerpt: String::new(),
            amended_statutes: Vec::new(),
            unamended_statutes: Vec::new(),
        };
        bundle.prompt_text = format_article_prompt(&bundle);
        bundle
    }

    /// Assemble a complete `LegalContextBundle` for a court judgment (`CaseDetailResponse`).
    pub fn from_case_detail(detail: CaseDetailResponse) -> Self {
        let c = detail.case.clone();
        let (shuben, facts_excerpt, holding_excerpt) = extract_case_excerpts(&detail);
        let amended: Vec<CitedStatute> = detail
            .cited_statutes
            .iter()
            .filter(|s| s.amended_since)
            .cloned()
            .collect();
        let unamended: Vec<CitedStatute> = detail
            .cited_statutes
            .iter()
            .filter(|s| !s.amended_since)
            .cloned()
            .collect();

        let title = format!(
            "{} {} {}",
            c.court,
            c.decision_date.as_deref().unwrap_or(""),
            c.case_no
        )
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
        let subtitle = if !c.case_name.is_empty() {
            c.case_name.clone()
        } else if !c.case_type.is_empty() {
            c.case_type.clone()
        } else {
            format!("判例 ID: {}", c.case_id)
        };

        let mut badges: Vec<String> = Vec::new();
        if !c.court_group_label.is_empty() {
            badges.push(c.court_group_label.clone());
        }
        if !c.case_type.is_empty() {
            badges.push(c.case_type.clone());
        }
        if let Some(ref d) = c.decision_date {
            if !d.is_empty() {
                badges.push(d.clone());
            }
        }
        badges.push(format!("引用条文 {}件", detail.cited_statutes.len()));
        if !amended.is_empty() {
            badges.push(format!("判決後改正あり {}条", amended.len()));
        }

        let self_lbl = format!(
            "{} {}",
            c.court_group_label,
            if !c.case_no.is_empty() {
                c.case_no.as_str()
            } else {
                c.case_name.as_str()
            }
        )
        .trim()
        .to_string();
        let mut raw_citations: Vec<AssistantCitation> = vec![AssistantCitation {
            kind: TargetKind::Case,
            label: truncate_chars(&self_lbl, 52),
            law_path: None,
            file: None,
            case_id: Some(c.case_id.clone()),
            badge: Some("対象判例".to_string()),
        }];

        for st_item in amended.iter().chain(unamended.iter()) {
            if st_item.resolved {
                if let (Some(ref t_law), Some(ref t_file)) =
                    (&st_item.target_law, &st_item.target_file)
                {
                    let lbl = format!(
                        "{} {}",
                        st_item.target_law_title.as_deref().unwrap_or(""),
                        st_item
                            .target_article_num
                            .as_deref()
                            .unwrap_or(st_item.text.as_str())
                    )
                    .trim()
                    .to_string();
                    raw_citations.push(AssistantCitation {
                        kind: TargetKind::Article,
                        label: truncate_chars(&lbl, 48),
                        law_path: Some(t_law.clone()),
                        file: Some(t_file.clone()),
                        case_id: None,
                        badge: Some(
                            if st_item.amended_since {
                                "判決後改正あり"
                            } else {
                                "引用条文"
                            }
                            .to_string(),
                        ),
                    });
                }
            }
        }

        for rc in detail.related_cases.iter().take(5) {
            let name_or_no = if !rc.case_name.is_empty() {
                rc.case_name.as_str()
            } else {
                rc.case_no.as_str()
            };
            let rc_lbl = format!(
                "{} {} {}",
                rc.court_group_label,
                rc.decision_date.as_deref().unwrap_or(""),
                name_or_no
            )
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
            raw_citations.push(AssistantCitation {
                kind: TargetKind::Case,
                label: truncate_chars(&rc_lbl, 52),
                law_path: None,
                file: None,
                case_id: Some(rc.case_id.clone()),
                badge: Some(
                    if rc.court_group_label.is_empty() {
                        "関連判例".to_string()
                    } else {
                        rc.court_group_label.clone()
                    },
                ),
            });
        }

        let citations = dedupe_citations(raw_citations, 16);

        let mut bundle = Self {
            target_kind: ContextTargetKind::Case,
            title,
            subtitle,
            badges,
            citations,
            prompt_text: String::new(),
            law_summary: None,
            law_path: None,
            file_name: None,
            article_num: String::new(),
            caption: String::new(),
            as_of_date: None,
            resolved_in_force_date: None,
            raw_markdown: String::new(),
            parsed: None,
            definitions: Vec::new(),
            outgoing_refs: Vec::new(),
            same_law_incoming: Vec::new(),
            cross_law_incoming: Vec::new(),
            cross_exact_total: 0,
            cross_law_level_total: 0,
            junyo: None,
            junyo_target_mishiko: HashMap::new(),
            mishiko_change: None,
            mishiko_diff: None,
            law_mishiko_count: 0,
            law_mishiko_next_date: None,
            history_revisions: Vec::new(),
            history_total: 0,
            cases_exact_total: 0,
            cases_law_total: 0,
            top_cases: Vec::new(),
            cases_are_law_level: false,
            diagnostics: None,
            bilingual: None,
            case_detail: Some(detail),
            shuben,
            facts_excerpt,
            holding_excerpt,
            amended_statutes: amended,
            unamended_statutes: unamended,
        };
        bundle.prompt_text = format_case_prompt(&bundle);
        bundle
    }
}

#[derive(Debug, Clone, Default)]
pub struct ArticleBundleInput {
    pub law_summary: LawSummary,
    pub law_path: String,
    pub file_name: String,
    pub as_of_date: Option<String>,
    pub resolved_in_force_date: Option<String>,
    pub raw_markdown: String,
    pub parsed: ParsedArticleResult,
    pub law_title_lookup: HashMap<String, String>,
    pub same_law_incoming: Vec<IncomingReference>,
    pub cross_law_incoming: Vec<IncomingReference>,
    pub cross_exact_total: i64,
    pub cross_law_level_total: i64,
    pub junyo: Option<ArticleJunyoResponse>,
    pub junyo_target_mishiko: HashMap<(String, String), Option<String>>,
    pub mishiko_change: Option<MishikoChangeInfo>,
    pub mishiko_diff: Option<ArticleDiffResponse>,
    pub law_mishiko_count: usize,
    pub law_mishiko_next_date: Option<String>,
    pub history_revisions: Vec<RevisionEntry>,
    pub history_total: usize,
    pub cases_exact_total: i64,
    pub cases_law_total: i64,
    pub top_cases: Vec<CaseSummary>,
    pub cases_are_law_level: bool,
    pub diagnostics: Option<ArticleDiagnosticsResponse>,
    pub bilingual: Option<BilingualArticleResponse>,
}

/// Optional cross-corpus search provider (PGroonga FTS) used by `custom` Q&A in local RAG mode.
pub trait CorpusSearcher: Send + Sync {
    fn search_statutes(
        &self,
        query: &str,
        scope: &str,
        limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<SearchResponse>> + Send + '_>>;

    fn search_cases(
        &self,
        query: &str,
        limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<CaseSearchHit>> + Send + '_>>;
}

pub struct NoopCorpusSearcher;

impl CorpusSearcher for NoopCorpusSearcher {
    fn search_statutes(
        &self,
        _query: &str,
        _scope: &str,
        _limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<SearchResponse>> + Send + '_>>
    {
        Box::pin(async { None })
    }

    fn search_cases(
        &self,
        _query: &str,
        _limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<CaseSearchHit>> + Send + '_>> {
        Box::pin(async { Vec::new() })
    }
}

// ---------------------------------------------------------------------------
// Copy-Ready Grounded RAG Prompt Formatters (`fast` 6k / `balanced` 12k / `deep` 24k)
// ---------------------------------------------------------------------------

pub fn prompt_char_budget(mode: ThinkingMode) -> usize {
    match mode {
        ThinkingMode::Fast => FAST_PROMPT_CHARS,
        ThinkingMode::Balanced => MAX_PROMPT_CHARS,
        ThinkingMode::Deep => DEEP_PROMPT_CHARS,
    }
}

fn cap_prompt_chars_limit(text: String, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text;
    }
    let notice = format!(
        "\n\n...（LLM コンテキスト上限 {} 文字に収めるため末尾を省略しました）",
        limit
    );
    let keep = limit.saturating_sub(notice.chars().count());
    let clipped: String = text.chars().take(keep).collect();
    format!("{}{notice}", clipped.trim_end())
}

fn append_deep_enrichment_to_prompt(lines: &mut Vec<String>, enrichment: &DeepSearchEnrichment) {
    if enrichment.article_hits.is_empty() && enrichment.case_hits.is_empty() {
        return;
    }
    lines.push(String::new());
    lines.push(format!(
        "### 深層横断検索（PGroonga 複数クエリ: `{}`）",
        enrichment.queries.join("` / `")
    ));
    if !enrichment.article_hits.is_empty() {
        lines.push("#### 関連条文（他法令・隣接規定）".to_string());
        for hit in enrichment.article_hits.iter().take(10) {
            let snip = mark_tag_re().replace_all(&hit.snippet, "");
            let cap = if hit.caption.is_empty() {
                String::new()
            } else {
                format!("（{}）", hit.caption)
            };
            lines.push(format!(
                "- **{} {}**{cap}: {}",
                hit.law_title,
                hit.article_num,
                truncate_chars(&snip, 180)
            ));
        }
    }
    if !enrichment.case_hits.is_empty() {
        lines.push("#### 関連裁判例（横断検索ヒット）".to_string());
        for ch in enrichment.case_hits.iter().take(10) {
            let snip = mark_tag_re().replace_all(&ch.snippet, "");
            let name = if !ch.case_name.is_empty() {
                ch.case_name.as_str()
            } else {
                ch.case_no.as_str()
            };
            lines.push(format!(
                "- [{}] {} {} {name}: {}",
                ch.court_group_label,
                ch.decision_date.as_deref().unwrap_or(""),
                ch.case_no,
                truncate_chars(&snip, 160)
            ));
        }
    }
}

pub fn format_article_prompt(b: &LegalContextBundle) -> String {
    format_article_prompt_with_mode(b, ThinkingMode::Balanced, None)
}

pub fn format_article_prompt_with_mode(
    b: &LegalContextBundle,
    mode: ThinkingMode,
    enrichment: Option<&DeepSearchEnrichment>,
) -> String {
    let (
        raw_cap,
        def_limit,
        def_chars,
        junyo_limit,
        junyo_subs_limit,
        junyo_text_chars,
        mishiko_row_chars,
        hist_limit,
        cross_limit,
        case_limit,
        diag_limit,
    ) = match mode {
        ThinkingMode::Fast => (2_400, 5, 100, 2, 3, 140, 120, 2, 3, 3, 2),
        ThinkingMode::Balanced => (4_200, 10, 160, 4, 5, 240, 180, 3, 6, 5, 4),
        ThinkingMode::Deep => (9_000, 20, 320, 12, 16, 900, 400, 8, 10, 10, 8),
    };

    let law = b.law_summary.as_ref();
    let cap_suffix = if b.caption.is_empty() {
        String::new()
    } else {
        format!("（{}）", b.caption)
    };
    let law_num_str = law
        .map(|l| l.law_num.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("不明");
    let kind_label = law.map(|l| l.kind_label.as_str()).unwrap_or("");
    let lp = b.law_path.as_deref().unwrap_or("");
    let fn_str = b.file_name.as_deref().unwrap_or("");

    let mut lines: Vec<String> = vec![
        "# 日本法令リサーチ・グラウンデッド文脈パック".to_string(),
        String::new(),
        "> 以下の一次法令資料・定義・準用読替え展開・未施行改正・関連判例・診断情報のみを根拠として、正確かつ構造的に回答してください。".to_string(),
        String::new(),
        format!("## 対象条文: {}{cap_suffix}", b.title),
        format!("- 法令番号: {law_num_str} / 種別: {kind_label} / パス: `{lp}/{fn_str}`"),
    ];

    if let Some(ref d) = b.as_of_date {
        lines.push(format!(
            "- 時点参照: **{d}**（適用施行日: {}）",
            b.resolved_in_force_date.as_deref().unwrap_or("不明")
        ));
    } else if let Some(latest) = law.and_then(|l| l.latest_in_force.as_deref()) {
        if !latest.is_empty() {
            lines.push(format!("- 最新施行日: {latest}"));
        }
    }

    lines.push(String::new());
    lines.push("### 条文本文".to_string());
    lines.push("```markdown".to_string());
    lines.push(truncate_chars(b.raw_markdown.trim(), raw_cap));
    lines.push("```".to_string());

    if !b.definitions.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "### 条文内で使用される主な定義語 ({}件)",
            b.definitions.len()
        ));
        for d in b.definitions.iter().take(def_limit) {
            let src = if !d.def_article_num.is_empty() {
                d.def_article_num.as_str()
            } else {
                d.def_file.as_str()
            };
            lines.push(format!(
                "- **{}**（{src}）: {}",
                d.term,
                truncate_chars(&d.def_text, def_chars)
            ));
        }
    }

    if let Some(ref j) = b.junyo {
        if !j.expansions.is_empty() {
            lines.push(String::new());
            lines.push(format!("### 準用・読替えマクロ展開 ({}件)", j.count));
            for exp in j.expansions.iter().take(junyo_limit) {
                lines.push(format!(
                    "- 準用元: **{} {}**（読替ルール {}件）",
                    exp.target_law_title,
                    exp.target_article_num,
                    exp.substitutions.len()
                ));
                for sub in exp.substitutions.iter().take(junyo_subs_limit) {
                    lines.push(format!("  - 「{}」→「{}」", sub.old_text, sub.new_text));
                }
                if !exp.expanded_text.is_empty() {
                    let flat = exp.expanded_text.replace('\n', " ");
                    lines.push(format!(
                        "  - 展開後抜粋: {}",
                        truncate_chars(&flat, junyo_text_chars)
                    ));
                }
                if mode == ThinkingMode::Deep {
                    if let Some(ref note) = exp.nested_junyo_note {
                        if !note.is_empty() {
                            lines.push(format!("  - 多重準用注記: {note}"));
                        }
                    }
                }
            }
        }
    }

    if let Some(ref mc) = b.mishiko_change {
        lines.push(String::new());
        lines.push("### 未施行改正 (mishiko)".to_string());
        lines.push(format!(
            "- 施行予定日: **{}** / 根拠改正法令: {}",
            mc.in_force_date.as_deref().unwrap_or("未定"),
            mc.amending_law.as_deref().unwrap_or("不明")
        ));
        if let Some(ref note) = mc.date_note {
            if !note.is_empty() {
                lines.push(format!("- 施行日備考: {note}"));
            }
        }
        if let Some(ref diff) = b.mishiko_diff {
            lines.push(format!(
                "- 変更規模: +{}行 / -{}行",
                diff.stats.added, diff.stats.deleted
            ));
            for row in &diff.rows {
                if row.row_type == DiffRowType::Equal {
                    continue;
                }
                let old_s: String = row
                    .old_segments
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<String>()
                    .trim()
                    .to_string();
                let new_s: String = row
                    .new_segments
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<String>()
                    .trim()
                    .to_string();
                if old_s.is_empty() && new_s.is_empty() {
                    continue;
                }
                if !old_s.is_empty() {
                    lines.push(format!(
                        "  - [現行] {}",
                        truncate_chars(&old_s, mishiko_row_chars)
                    ));
                }
                if !new_s.is_empty() {
                    lines.push(format!(
                        "  - [改正] {}",
                        truncate_chars(&new_s, mishiko_row_chars)
                    ));
                }
            }
        }
    } else if b.law_mishiko_count > 0 {
        lines.push(String::new());
        lines.push(format!(
            "### 未施行改正 (mishiko)\n- 本条自体に未施行改正はありません（同法全体では他 {} 箇条に未施行改正あり / 最短施行予定: {}）。",
            b.law_mishiko_count,
            b.law_mishiko_next_date.as_deref().unwrap_or("未定")
        ));
    }

    if !b.history_revisions.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "### 直近の改正履歴（全{}件中 上位{}件）",
            b.history_total,
            b.history_revisions.len().min(hist_limit)
        ));
        for rev in b.history_revisions.iter().take(hist_limit) {
            let am = if !rev.amending_laws.is_empty() {
                rev.amending_laws
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("・")
            } else if !rev.subject.is_empty() {
                rev.subject.clone()
            } else {
                "履歴記録".to_string()
            };
            lines.push(format!(
                "- {}: {am} (+{}/-{})",
                rev.in_force.as_deref().unwrap_or("日付不明"),
                rev.lines_added,
                rev.lines_deleted
            ));
        }
    }

    if !b.same_law_incoming.is_empty() || b.cross_exact_total > 0 || b.cross_law_level_total > 0 {
        lines.push(String::new());
        lines.push(format!(
            "### 被参照・波及関係（同法内: {}件 / 他法令直接: {}件 / 法令全体: {}件）",
            b.same_law_incoming.len(),
            b.cross_exact_total,
            b.cross_law_level_total
        ));
        if mode == ThinkingMode::Deep && !b.same_law_incoming.is_empty() {
            for inc in b.same_law_incoming.iter().take(10) {
                let tag = if inc.is_junyo { " [同法準用]" } else { " [同法内]" };
                let art = if !inc.source_article_num.is_empty() {
                    inc.source_article_num.as_str()
                } else {
                    inc.source_file.as_str()
                };
                lines.push(format!(
                    "- {art}{tag}: {}",
                    truncate_chars(&inc.snippet, 120)
                ));
            }
        }
        for inc in b.cross_law_incoming.iter().take(cross_limit) {
            let tag = if inc.is_junyo { " [準用]" } else { "" };
            let art = if !inc.source_article_num.is_empty() {
                inc.source_article_num.as_str()
            } else {
                inc.source_file.as_str()
            };
            lines.push(format!("- {} {art}{tag}", inc.source_law_title));
        }
    }

    if !b.top_cases.is_empty() {
        let scope_lbl = if b.cases_are_law_level {
            "法令レベル関連判例"
        } else {
            "本条直接引用判例"
        };
        lines.push(String::new());
        lines.push(format!(
            "### 関連判例（{scope_lbl}: 直接 {}件 / 法令全体 {}件）",
            b.cases_exact_total, b.cases_law_total
        ));
        for c in b.top_cases.iter().take(case_limit) {
            let sum_part = if mode == ThinkingMode::Deep && !c.summary.is_empty() {
                format!(" — {}", truncate_chars(&c.summary, 140))
            } else {
                String::new()
            };
            lines.push(format!(
                "- [{}] {} {} {} (ID: {}){sum_part}",
                c.court_group_label,
                c.decision_date.as_deref().unwrap_or(""),
                c.case_no,
                c.case_name,
                c.case_id
            ));
        }
    }

    if let Some(ref diag) = b.diagnostics {
        let m = &diag.metrics;
        lines.push(String::new());
        lines.push(format!(
            "### 可読性・診断 (Grade {:?} / Score {})",
            m.complexity_grade, m.complexity_score
        ));
        lines.push(format!(
            "- 文字数: {} / 段落数: {} / 最大括弧深度: {} / 参照数: {}（未解決: {}）",
            m.char_count, m.paragraph_count, m.max_paren_depth, m.ref_count, m.unresolved_ref_count
        ));
        for item in diag.items.iter().take(diag_limit) {
            lines.push(format!(
                "- [{}] {}: {}",
                item.severity.as_str().to_uppercase(),
                item.category_label,
                item.message
            ));
        }
    }

    if mode == ThinkingMode::Deep {
        if let Some(enr) = enrichment {
            append_deep_enrichment_to_prompt(&mut lines, enr);
        }
    }

    cap_prompt_chars_limit(lines.join("\n").trim().to_string(), prompt_char_budget(mode))
}

pub fn format_case_prompt(b: &LegalContextBundle) -> String {
    format_case_prompt_with_mode(b, ThinkingMode::Balanced, None)
}

pub fn format_case_prompt_with_mode(
    b: &LegalContextBundle,
    mode: ThinkingMode,
    enrichment: Option<&DeepSearchEnrichment>,
) -> String {
    let Some(ref detail) = b.case_detail else {
        return b.prompt_text.clone();
    };
    let (statute_limit, related_limit, sec_limit) = match mode {
        ThinkingMode::Fast => (8, 3, 6),
        ThinkingMode::Balanced => (16, 5, 10),
        ThinkingMode::Deep => (32, 10, 16),
    };
    let c = &detail.case;
    let mut lines: Vec<String> = vec![
        "# 日本裁判例リサーチ・グラウンデッド文脈パック".to_string(),
        String::new(),
        "> 以下の裁判例本文抜粋・引用条文の現在効力チェック結果・関連判例のみを根拠として、正確かつ実務的に回答してください。".to_string(),
        String::new(),
        format!(
            "## 対象裁判例: {} {}（{}）",
            c.court,
            c.decision_date.as_deref().unwrap_or(""),
            c.case_no
        ),
        format!(
            "- 事件名: {} / 種別: {} / 裁判種別: {} / 判例ID: `{}`",
            if c.case_name.is_empty() { "不明" } else { c.case_name.as_str() },
            if c.case_type.is_empty() { "不明" } else { c.case_type.as_str() },
            if c.decision_type.is_empty() { "判決" } else { c.decision_type.as_str() },
            c.case_id
        ),
    ];

    if !detail.sections.is_empty() {
        let sec_list = detail
            .sections
            .iter()
            .take(sec_limit)
            .map(|s| s.title.as_str())
            .collect::<Vec<_>>()
            .join(" / ");
        lines.push(format!("- 構成見出し: {sec_list}"));
    }

    if !b.shuben.is_empty() {
        lines.push(String::new());
        lines.push("### 主文".to_string());
        lines.push(b.shuben.clone());
    }
    if !b.facts_excerpt.is_empty() {
        lines.push(String::new());
        lines.push("### 事案の概要・理由冒頭".to_string());
        lines.push(b.facts_excerpt.clone());
    }
    if !b.holding_excerpt.is_empty() {
        lines.push(String::new());
        lines.push("### 当裁判所の判断・規範要旨".to_string());
        lines.push(b.holding_excerpt.clone());
    }

    if !detail.cited_statutes.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "### 引用条文と判決後の改正チェック（全{}件 / 判決後改正あり: {}件）",
            detail.cited_statutes.len(),
            b.amended_statutes.len()
        ));
        for st_item in b
            .amended_statutes
            .iter()
            .chain(b.unamended_statutes.iter())
            .take(statute_limit)
        {
            let warn = if st_item.amended_since {
                format!(
                    " ⚠ 判決後改正あり（改正{}回 / 最新施行: {}）",
                    st_item.amendment_count_since,
                    st_item.latest_in_force_date.as_deref().unwrap_or("不明")
                )
            } else {
                " ✓ 改正検出なし".to_string()
            };
            let target_lbl = match st_item.target_law_title.as_deref() {
                Some(t) if !t.is_empty() => format!(
                    " -> {} {}",
                    t,
                    st_item.target_article_num.as_deref().unwrap_or("")
                )
                .trim_end()
                .to_string(),
                _ => String::new(),
            };
            lines.push(format!("- {}{target_lbl}{warn}", st_item.text));
        }
    }

    if !detail.related_cases.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "### 関連判例（上位{}件）",
            detail.related_cases.len().min(related_limit)
        ));
        for rc in detail.related_cases.iter().take(related_limit) {
            lines.push(format!(
                "- [{}] {} {} {} (ID: {})",
                rc.court_group_label,
                rc.decision_date.as_deref().unwrap_or(""),
                rc.case_no,
                rc.case_name,
                rc.case_id
            ));
        }
    }

    if mode == ThinkingMode::Deep {
        if let Some(enr) = enrichment {
            append_deep_enrichment_to_prompt(&mut lines, enr);
        }
    }

    cap_prompt_chars_limit(lines.join("\n").trim().to_string(), prompt_char_budget(mode))
}

/// Multi-query PGroonga search across BOTH `articles` and `cases` used in Deep Thinking mode.
pub async fn run_deep_corpus_search(
    bundle: &LegalContextBundle,
    question: &str,
    searcher: &dyn CorpusSearcher,
) -> DeepSearchEnrichment {
    let mut queries: Vec<String> = Vec::new();
    fn push_query(queries: &mut Vec<String>, raw: &str) {
        let cleaned = raw.trim();
        if cleaned.chars().count() < 2 {
            return;
        }
        let clipped: String = cleaned.chars().take(32).collect();
        if !queries.iter().any(|q| q == &clipped) && queries.len() < 3 {
            queries.push(clipped);
        }
    }

    // 1) User question keywords
    let q_kws = extract_keywords(question);
    for cand in pick_fts_candidates(&q_kws, question) {
        push_query(&mut queries, &cand);
    }

    // 2) Target-specific doctrinal terms (caption, top statutory definitions, cited statutes)
    match bundle.target_kind {
        ContextTargetKind::Article => {
            if !bundle.caption.is_empty() {
                for kw in extract_keywords(&bundle.caption).into_iter().take(2) {
                    push_query(&mut queries, &kw);
                }
            }
            for def in bundle.definitions.iter().take(2) {
                push_query(&mut queries, &def.term);
            }
            if queries.is_empty() {
                if let Some(ref law) = bundle.law_summary {
                    push_query(&mut queries, &law.title);
                }
            }
        }
        ContextTargetKind::Case => {
            if let Some(ref det) = bundle.case_detail {
                if !det.case.case_name.is_empty() {
                    for kw in extract_keywords(&det.case.case_name).into_iter().take(2) {
                        push_query(&mut queries, &kw);
                    }
                }
                for st in bundle.amended_statutes.iter().chain(bundle.unamended_statutes.iter()).take(2) {
                    if let Some(ref t) = st.target_law_title {
                        push_query(&mut queries, t);
                    }
                }
            }
        }
        ContextTargetKind::Corpus => {}
    }

    let mut article_hits: Vec<SearchArticleHit> = Vec::new();
    let mut seen_articles: HashSet<(String, String)> = HashSet::new();
    if let (Some(ref lp), Some(ref fl)) = (&bundle.law_path, &bundle.file_name) {
        seen_articles.insert((lp.clone(), fl.clone()));
    }

    let mut case_hits: Vec<CaseSearchHit> = Vec::new();
    let mut seen_cases: HashSet<String> = HashSet::new();
    if let Some(ref det) = bundle.case_detail {
        seen_cases.insert(det.case.case_id.clone());
    }

    let mut extra_citations: Vec<AssistantCitation> = Vec::new();

    for q_str in &queries {
        if let Some(sr) = searcher.search_statutes(q_str, "articles", 6).await {
            for hit in sr.articles {
                let key = (hit.law_path.clone(), hit.file.clone());
                if seen_articles.insert(key) {
                    let art_lbl = if !hit.article_num.is_empty() {
                        hit.article_num.as_str()
                    } else {
                        hit.file.as_str()
                    };
                    extra_citations.push(AssistantCitation {
                        kind: TargetKind::Article,
                        label: truncate_chars(&format!("{} {art_lbl}", hit.law_title), 48),
                        law_path: Some(hit.law_path.clone()),
                        file: Some(hit.file.clone()),
                        case_id: None,
                        badge: Some("深層検索条文".to_string()),
                    });
                    article_hits.push(hit);
                    if article_hits.len() >= 10 {
                        break;
                    }
                }
            }
        }

        let hits = searcher.search_cases(q_str, 5).await;
        for ch in hits {
            if seen_cases.insert(ch.case_id.clone()) {
                let title_str = if !ch.case_name.is_empty() {
                    ch.case_name.as_str()
                } else {
                    ch.case_no.as_str()
                };
                let c_lbl = format!(
                    "{} {} {title_str}",
                    ch.court_group_label,
                    ch.decision_date.as_deref().unwrap_or("")
                )
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
                extra_citations.push(AssistantCitation {
                    kind: TargetKind::Case,
                    label: truncate_chars(&c_lbl, 52),
                    law_path: None,
                    file: None,
                    case_id: Some(ch.case_id.clone()),
                    badge: Some("深層検索判例".to_string()),
                });
                case_hits.push(ch);
                if case_hits.len() >= 10 {
                    break;
                }
            }
        }
    }

    DeepSearchEnrichment {
        queries,
        article_hits,
        case_hits,
        extra_citations,
    }
}

/// Build an explicit grounded legal reasoning trace for Local RAG mode.
/// - `Fast`: `None` (lowest latency)
/// - `Balanced`: concise 2-stage grounding summary
/// - `Deep`: full 4-stage legal analysis trace (`① 構造・要件 → ② 定義・準用 → ③ 改正・履歴 → ④ 判例・射程`)
pub fn build_local_reasoning_trace(
    b: &LegalContextBundle,
    action: AssistantAction,
    question: &str,
    mode: ThinkingMode,
    enrichment: Option<&DeepSearchEnrichment>,
) -> Option<String> {
    if mode == ThinkingMode::Fast {
        return None;
    }

    let act_lbl = persistence::action_label_ja(action);
    if mode == ThinkingMode::Balanced {
        let mut lines = Vec::new();
        match b.target_kind {
            ContextTargetKind::Article => {
                let junyo_cnt = b.junyo.as_ref().map(|j| j.count).unwrap_or(0);
                lines.push(format!(
                    "① 対象条文「{}」の段落構造・定義語({}語)・準用({}件)・参照({}件)を抽出しました。",
                    b.title,
                    b.definitions.len(),
                    junyo_cnt,
                    b.outgoing_refs.len()
                ));
                lines.push(format!(
                    "② 関連判例(直接{}件/法令{}件)と未施行改正({})を照合し、「{act_lbl}」の観点で回答を構造化します。",
                    b.cases_exact_total,
                    b.cases_law_total,
                    if b.mishiko_change.is_some() { "あり" } else { "なし" }
                ));
            }
            ContextTargetKind::Case => {
                let cited_cnt = b
                    .case_detail
                    .as_ref()
                    .map(|d| d.cited_statutes.len())
                    .unwrap_or(0);
                lines.push(format!(
                    "① 対象判例「{}」の主文・事案概要・規範要旨と引用条文({}件)を解析しました。",
                    b.title, cited_cnt
                ));
                lines.push(format!(
                    "② 判決後改正({}件)と関連判例を検証し、「{act_lbl}」として実務射程を整理します。",
                    b.amended_statutes.len()
                ));
            }
            ContextTargetKind::Corpus => {
                let kws = extract_keywords(question);
                lines.push(format!(
                    "① 質問からキーワード（{}）を抽出し、PGroonga 横断検索を実行します。",
                    if kws.is_empty() {
                        "全文一致".to_string()
                    } else {
                        kws.iter().take(5).cloned().collect::<Vec<_>>().join("・")
                    }
                ));
                lines.push("② 条文ヒットと裁判例ヒットを根拠優先度順に統合して回答します。".to_string());
            }
        }
        return Some(lines.join("\n"));
    }

    // ThinkingMode::Deep — full 4-stage structured legal reasoning trace
    let mut trace: Vec<String> = Vec::new();
    let enr_art_cnt = enrichment.map(|e| e.article_hits.len()).unwrap_or(0);
    let enr_case_cnt = enrichment.map(|e| e.case_hits.len()).unwrap_or(0);
    let enr_queries = enrichment
        .map(|e| e.queries.join(" / "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "対象条文ベース".to_string());

    match b.target_kind {
        ContextTargetKind::Article => {
            let blocks = b
                .parsed
                .as_ref()
                .map(|p| group_article_paragraphs(&p.paragraphs))
                .unwrap_or_default();
            let mut prov_cnt = 0usize;
            let mut item_cnt = 0usize;
            let mut modalities: Vec<&'static str> = Vec::new();
            for blk in &blocks {
                let txt = blk.texts.join(" ");
                let m = detect_modality(&txt);
                if !modalities.contains(&m) {
                    modalities.push(m);
                }
                if split_main_and_proviso(&txt).1.is_some() {
                    prov_cnt += 1;
                }
                item_cnt += blk.items.len();
            }
            let mod_summary = if modalities.is_empty() {
                "一般規定".to_string()
            } else {
                modalities.join("・")
            };
            let diag_summary = b
                .diagnostics
                .as_ref()
                .map(|d| {
                    format!(
                        "複雑度 Grade {:?} (Score {}/100, 最大括弧深度 {})",
                        d.metrics.complexity_grade,
                        d.metrics.complexity_score,
                        d.metrics.max_paren_depth
                    )
                })
                .unwrap_or_else(|| "診断メトリクスなし".to_string());

            trace.push(format!(
                "① 規定の法的構造と要件分解\n   対象: {}（{}）｜全{}項・列挙各号{}項目・ただし書{}箇所｜規定類型: {}｜{}",
                b.title,
                if b.caption.is_empty() { "見出しなし" } else { b.caption.as_str() },
                blocks.len(),
                item_cnt,
                prov_cnt,
                mod_summary,
                diag_summary
            ));

            let def_preview = if b.definitions.is_empty() {
                "法内定義語なし".to_string()
            } else {
                b.definitions
                    .iter()
                    .take(6)
                    .map(|d| d.term.as_str())
                    .collect::<Vec<_>>()
                    .join("・")
            };
            let junyo_detail = match b.junyo.as_ref().filter(|j| !j.expansions.is_empty()) {
                Some(j) => {
                    let targets = j
                        .expansions
                        .iter()
                        .take(4)
                        .map(|e| {
                            format!(
                                "{}{}(読替{}件)",
                                e.target_law_title,
                                e.target_article_num,
                                e.substitutions.len()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("、");
                    format!("準用{}件（{}）", j.count, targets)
                }
                None => "準用展開なし".to_string(),
            };
            trace.push(format!(
                "② 定義語・準用読替えの適用確認\n   定義語{}件（{}）｜{}｜外部参照{}件",
                b.definitions.len(),
                def_preview,
                junyo_detail,
                b.outgoing_refs.len()
            ));

            let mishiko_line = match b.mishiko_change.as_ref() {
                Some(mc) => {
                    let diff_note = b
                        .mishiko_diff
                        .as_ref()
                        .map(|d| format!("差分 +{}/-{}行", d.stats.added, d.stats.deleted))
                        .unwrap_or_else(|| "差分情報あり".to_string());
                    format!(
                        "本条に未施行改正あり（施行予定: {} / {} / {diff_note}）",
                        mc.in_force_date.as_deref().unwrap_or("未定"),
                        mc.amending_law.as_deref().unwrap_or("根拠改正法")
                    )
                }
                None => format!(
                    "本条の未施行改正なし（同法全体で他{}箇条に予定あり）",
                    b.law_mishiko_count
                ),
            };
            let junyo_m_cnt = b.junyo_target_mishiko.len();
            trace.push(format!(
                "③ 施行予定・改正履歴の確認\n   {}｜準用元未施行改正: {}件｜Git改正履歴: 全{}リビジョン",
                mishiko_line, junyo_m_cnt, b.history_total
            ));

            let supreme_cnt = b
                .top_cases
                .iter()
                .filter(|c| c.court_group == "supreme")
                .count();
            trace.push(format!(
                "④ 関連最高裁判例と実務射程の統合\n   収録判例: 直接{}件・法令全体{}件（上位{}件中 最高裁{}件）｜他法令被参照: 直接{}件・法令{}件｜PGroonga深層検索（{}）: 条文{}件・判例{}件を統合し「{act_lbl}」を構築します。",
                b.cases_exact_total,
                b.cases_law_total,
                b.top_cases.len(),
                supreme_cnt,
                b.cross_exact_total,
                b.cross_law_level_total,
                enr_queries,
                enr_art_cnt,
                enr_case_cnt
            ));
        }
        ContextTargetKind::Case => {
            let cited_cnt = b
                .case_detail
                .as_ref()
                .map(|d| d.cited_statutes.len())
                .unwrap_or(0);
            let related_cnt = b
                .case_detail
                .as_ref()
                .map(|d| d.related_cases.len())
                .unwrap_or(0);
            trace.push(format!(
                "① 事案構造・主文・争点の抽出\n   対象裁判例: {}（{}）｜主文{}文字・事案概要{}文字・判断要旨{}文字を構造抽出",
                b.title,
                b.subtitle,
                b.shuben.chars().count(),
                b.facts_excerpt.chars().count(),
                b.holding_excerpt.chars().count()
            ));
            trace.push(format!(
                "② 適用・引用条文の現在効力検証\n   引用条文全{}件のうち判決後改正あり {}件・改正未検出 {}件を特定",
                cited_cnt,
                b.amended_statutes.len(),
                b.unamended_statutes.len()
            ));
            trace.push(format!(
                "③ 規範の射程と後続裁判例との接続\n   関連判例{}件の裁判所階層・言渡日を照合し、改正後の射程変容リスクを評価",
                related_cnt
            ));
            trace.push(format!(
                "④ 横断検索による関連法理・実務留意点の統合\n   PGroonga深層検索（{}）で関連条文{}件・類似判例{}件を補足し、「{act_lbl}」を詳細出力します。",
                enr_queries, enr_art_cnt, enr_case_cnt
            ));
        }
        ContextTargetKind::Corpus => {
            let kws = extract_keywords(question);
            trace.push(format!(
                "① 質問の法的論点・キーワード分解\n   抽出語: {}",
                if kws.is_empty() {
                    "質問全文".to_string()
                } else {
                    kws.join("・")
                }
            ));
            trace.push(format!(
                "② 条文コーパス（PGroonga）横断検索\n   クエリ「{enr_queries}」で関連条文 {enr_art_cnt}件を抽出"
            ));
            trace.push(format!(
                "③ 裁判例コーパス（PGroonga）横断検索\n   関連判例 {enr_case_cnt}件を裁判所階層・関連度順に取得"
            ));
            trace.push("④ 根拠資料の優先順位付けと回答統合\n   一次条文と裁判例スニペットを対照し、実務上の論点と参照先を体系化します。".to_string());
        }
    }

    Some(trace.join("\n\n"))
}

/// Append deeper multi-section legal analysis to Local RAG Markdown in `ThinkingMode::Deep`.
pub fn append_deep_local_synthesis(
    base_md: String,
    b: &LegalContextBundle,
    enrichment: Option<&DeepSearchEnrichment>,
) -> String {
    let mut extra: Vec<String> = Vec::new();

    match b.target_kind {
        ContextTargetKind::Article => {
            extra.push("---".to_string());
            extra.push("### 深層分析（じっくり思考モード）".to_string());

            // 1. Clause-by-clause modality & proviso matrix
            let blocks = b
                .parsed
                .as_ref()
                .map(|p| group_article_paragraphs(&p.paragraphs))
                .unwrap_or_default();
            if !blocks.is_empty() {
                extra.push(String::new());
                extra.push("#### 要件・ただし書・各号の体系マトリクス".to_string());
                extra.push("| 項 | 規定類型 | ただし書（例外） | 各号数 |".to_string());
                extra.push("| ---: | --- | --- | ---: |".to_string());
                for blk in blocks.iter().take(12) {
                    let full = blk.texts.join(" ");
                    let modality = detect_modality(&full);
                    let has_prov = if split_main_and_proviso(&full).1.is_some() {
                        "あり（例外要件あり）"
                    } else {
                        "なし"
                    };
                    extra.push(format!(
                        "| 第{}項 | {modality} | {has_prov} | {} |",
                        blk.para_num,
                        blk.items.len()
                    ));
                }
            }

            // 2. Expanded cross-law ripple & junyo dependencies (top 10)
            if !b.cross_law_incoming.is_empty() || !b.junyo_target_mishiko.is_empty() {
                extra.push(String::new());
                extra.push(format!(
                    "#### 他法令波及・準用依存の詳細（直接被参照 {}件 / 法令全体 {}件）",
                    b.cross_exact_total, b.cross_law_level_total
                ));
                for inc in b.cross_law_incoming.iter().take(10) {
                    let tag = if inc.is_junyo { " **[準用]**" } else { "" };
                    let art = if !inc.source_article_num.is_empty() {
                        inc.source_article_num.as_str()
                    } else {
                        inc.source_file.as_str()
                    };
                    extra.push(format!(
                        "- **{} {}**{tag} — {}",
                        inc.source_law_title,
                        art,
                        truncate_chars(&inc.snippet, 120)
                    ));
                }
                for ((t_law, t_file), opt_date) in &b.junyo_target_mishiko {
                    extra.push(format!(
                        "- ⚠ 準用元 `{t_law}/{t_file}` に未施行改正（施行予定: `{}`）があり、間接的影響に留意が必要です。",
                        opt_date.as_deref().unwrap_or("時期未定")
                    ));
                }
            }

            // 3. Additional precedents beyond top 5 (6..10)
            if b.top_cases.len() > 5 {
                extra.push(String::new());
                extra.push(format!(
                    "#### 追加の関連判例（上位6〜{}件）",
                    b.top_cases.len()
                ));
                for c in b.top_cases.iter().skip(5).take(5) {
                    extra.push(format!(
                        "- **[{}]** `{}` {} — {}",
                        c.court_group_label,
                        c.decision_date.as_deref().unwrap_or("不明"),
                        c.case_no,
                        if c.case_name.is_empty() {
                            "裁判例"
                        } else {
                            c.case_name.as_str()
                        }
                    ));
                }
            }
        }
        ContextTargetKind::Case => {
            if let Some(ref det) = b.case_detail {
                extra.push("---".to_string());
                extra.push("### 深層分析（じっくり思考モード）".to_string());
                if !b.amended_statutes.is_empty() {
                    extra.push(String::new());
                    extra.push(format!(
                        "#### 判決後改正と現行法射程のクロスチェック（対象 {}条）",
                        b.amended_statutes.len()
                    ));
                    for s in &b.amended_statutes {
                        extra.push(format!(
                            "- **{}**（{}）: 判決後 **{}回** 改正（最新施行 `{}`）— 改正により要件・効果が拡張/制限されていないか時点参照Diffで確認してください。",
                            s.text,
                            s.target_law_title.as_deref().unwrap_or("対象法令"),
                            s.amendment_count_since,
                            s.latest_in_force_date.as_deref().unwrap_or("不明")
                        ));
                    }
                }
                if det.related_cases.len() > 5 {
                    extra.push(String::new());
                    extra.push("#### 追加の関連裁判例".to_string());
                    for rc in det.related_cases.iter().skip(5).take(5) {
                        extra.push(format!(
                            "- **[{}]** `{}` {} — {}",
                            rc.court_group_label,
                            rc.decision_date.as_deref().unwrap_or("不明"),
                            rc.case_no,
                            rc.case_name
                        ));
                    }
                }
            }
        }
        ContextTargetKind::Corpus => {}
    }

    if let Some(enr) = enrichment {
        if !enr.article_hits.is_empty() || !enr.case_hits.is_empty() {
            if extra.is_empty() {
                extra.push("---".to_string());
                extra.push("### 深層横断検索による補足資料（PGroonga）".to_string());
            } else {
                extra.push(String::new());
                extra.push(format!(
                    "#### PGroonga 複数クエリ横断検索による関連規定・裁判例（クエリ: `{}`）",
                    enr.queries.join("` / `")
                ));
            }
            for hit in enr.article_hits.iter().take(6) {
                let snip = mark_tag_re().replace_all(&hit.snippet, "**");
                let cap = if hit.caption.is_empty() {
                    String::new()
                } else {
                    format!("（{}）", hit.caption)
                };
                extra.push(format!(
                    "- **[関連条文]** {} {}{cap}: {}",
                    hit.law_title,
                    hit.article_num,
                    truncate_chars(&snip, 120)
                ));
            }
            for ch in enr.case_hits.iter().take(6) {
                let title_str = if !ch.case_name.is_empty() {
                    ch.case_name.as_str()
                } else {
                    ch.case_no.as_str()
                };
                extra.push(format!(
                    "- **[関連判例]** {} `{}` {title_str}",
                    ch.court_group_label,
                    ch.decision_date.as_deref().unwrap_or("")
                ));
            }
        }
    }

    if extra.is_empty() {
        base_md
    } else {
        format!("{}\n\n{}", base_md.trim_end(), extra.join("\n"))
    }
}

// ---------------------------------------------------------------------------
// Built-in Local Grounded Synthesis Engine (Zero API Keys!)
// ---------------------------------------------------------------------------

pub fn synthesize_article_explain(b: &LegalContextBundle) -> String {
    let cap_str = if b.caption.is_empty() {
        String::new()
    } else {
        format!("（{}）", b.caption)
    };
    let mut lines: Vec<String> = vec![format!("## {}{cap_str} の構造解説", b.title)];
    if let Some(ref d) = b.as_of_date {
        lines.push(format!(
            "> **時点参照モード**: `{d}` 時点（適用施行日: `{}`）の条文テキストを解析しています。",
            b.resolved_in_force_date.as_deref().unwrap_or("不明")
        ));
    }
    if let Some(ref mc) = b.mishiko_change {
        lines.push(format!(
            "> **未施行改正あり**: 施行予定日 `{}`（{}）の改正が予定されています。詳細は「法改正・実務影響」で確認できます。",
            mc.in_force_date.as_deref().unwrap_or("時期未定"),
            mc.amending_law.as_deref().unwrap_or("改正法令")
        ));
    }

    // 1. Structural breakdown
    lines.push(String::new());
    lines.push("### 1. 条文の骨子（原則・ただし書・各号の要件構造）".to_string());
    let blocks = b
        .parsed
        .as_ref()
        .map(|p| group_article_paragraphs(&p.paragraphs))
        .unwrap_or_default();
    if blocks.is_empty() {
        lines.push("本条の本文段落を抽出できませんでした。原文をご確認ください。".to_string());
    } else {
        for blk in blocks.iter().take(10) {
            let full_text = blk.texts.join(" ");
            let full_text = full_text.trim();
            let modality = detect_modality(full_text);
            let (main_clause, proviso) = split_main_and_proviso(full_text);
            lines.push(format!(
                "- **第{}項 〔{modality}〕**: {}",
                blk.para_num,
                truncate_chars(&main_clause, 220)
            ));
            if let Some(prov) = proviso {
                lines.push(format!(
                    "  - **ただし書（例外・制限）**: {}",
                    truncate_chars(&prov, 200)
                ));
            }
            if !blk.items.is_empty() {
                let item_cnt = blk.items.len();
                lines.push(format!("  - **列挙要件・各号（全{item_cnt}項目）**:"));
                for (_, itext) in blk.items.iter().take(5) {
                    lines.push(format!("    - {}", truncate_chars(itext, 140)));
                }
                if item_cnt > 5 {
                    lines.push(format!("    - *ほか {} 項目*", item_cnt - 5));
                }
            }
            if !blk.table_rows.is_empty() {
                let data_rows: Vec<&String> = blk
                    .table_rows
                    .iter()
                    .filter(|r| !md_table_sep_re().is_match(r))
                    .collect();
                let header_preview = data_rows.first().map(|s| s.as_str()).unwrap_or("");
                lines.push(format!(
                    "  - **付随表（{}行）**: `{}`",
                    data_rows.len(),
                    truncate_chars(header_preview, 100)
                ));
            }
        }
        if blocks.len() > 10 {
            lines.push(format!(
                "- *※ 全{}項のうち主要10項を要約表示しています。*",
                blocks.len()
            ));
        }
    }

    // 2. Key statutory definitions
    lines.push(String::new());
    lines.push("### 2. 重要な定義語・法定用語".to_string());
    if !b.definitions.is_empty() {
        for d in b.definitions.iter().take(8) {
            let src = if !d.def_article_num.is_empty() {
                d.def_article_num.clone()
            } else {
                file_stem(&d.def_file)
            };
            let flat = d.def_text.replace('\n', " ");
            lines.push(format!(
                "- **`{}`**（定義元: {src}）: {}",
                d.term,
                truncate_chars(&flat, 130)
            ));
        }
    } else {
        lines.push("- 本条内で直接ハイライトされる法内定義語は検出されませんでした。".to_string());
    }

    // 3. Junyo macro expansions
    let has_junyo = b
        .junyo
        .as_ref()
        .map(|j| !j.expansions.is_empty())
        .unwrap_or(false);
    if let Some(ref j) = b.junyo {
        if !j.expansions.is_empty() {
            lines.push(String::new());
            lines.push(format!("### 3. 準用・読替え展開（{}件）", j.count));
            for exp in j.expansions.iter().take(4) {
                lines.push(format!(
                    "- **{} {}** を準用（読替えルール: {}件）",
                    exp.target_law_title,
                    exp.target_article_num,
                    exp.substitutions.len()
                ));
                if !exp.substitutions.is_empty() {
                    let preview = exp
                        .substitutions
                        .iter()
                        .take(4)
                        .map(|s| format!("「{}」→「{}」", s.old_text, s.new_text))
                        .collect::<Vec<_>>()
                        .join(" / ");
                    lines.push(format!("  - 主な読替え: {preview}"));
                }
                if !exp.expanded_text.is_empty() {
                    let flat = exp.expanded_text.replace('\n', " ");
                    lines.push(format!("  - 読替後の要旨: {}", truncate_chars(&flat, 180)));
                }
                if let Some(ref note) = exp.nested_junyo_note {
                    if !note.is_empty() {
                        lines.push(format!("  - ⚠ 多重準用注記: {note}"));
                    }
                }
            }
        }
    }

    // 4. Related precedents
    let mut sec_idx = if has_junyo { 4 } else { 3 };
    lines.push(String::new());
    lines.push(format!("### {sec_idx}. 関連する主要判例（最高裁優先）"));
    if !b.top_cases.is_empty() {
        let law_title = b
            .law_summary
            .as_ref()
            .map(|l| l.title.as_str())
            .unwrap_or("同法");
        let scope_note = if b.cases_are_law_level {
            format!(
                "本条を直接引用する判例は未検出のため、**{law_title}全体**の主要判例（全{}件）から上位を表示しています。",
                b.cases_law_total
            )
        } else {
            format!(
                "本条を直接引用する判例が **{}件**（同法全体で **{}件**）収録されています。",
                b.cases_exact_total, b.cases_law_total
            )
        };
        lines.push(scope_note);
        for c in b.top_cases.iter().take(5) {
            let name = if c.case_name.is_empty() {
                "裁判例"
            } else {
                c.case_name.as_str()
            };
            lines.push(format!(
                "- **{}** `{}` {} — **{name}**",
                c.court_group_label,
                c.decision_date.as_deref().unwrap_or("日付不明"),
                c.case_no
            ));
        }
    } else {
        lines.push("- 本条または同法に紐づく収録判例は確認されませんでした。".to_string());
    }

    // 5. Readability & Linter diagnostics
    sec_idx += 1;
    lines.push(String::new());
    lines.push(format!("### {sec_idx}. 可読性・構造診断（法令 Linter）"));
    if let Some(ref diag) = b.diagnostics {
        let m = &diag.metrics;
        lines.push(format!(
            "- **複雑度ランク**: `{:?}`（スコア **{}**/100）｜文字数 `{}`｜段落数 `{}`｜最大括弧ネスト深度 `{}`｜参照数 `{}`（未解決 `{}`）",
            m.complexity_grade,
            m.complexity_score,
            m.char_count,
            m.paragraph_count,
            m.max_paren_depth,
            m.ref_count,
            m.unresolved_ref_count
        ));
        if !diag.items.is_empty() {
            for item in diag.items.iter().take(4) {
                lines.push(format!("- **[{}]** {}", item.category_label, item.message));
            }
        } else {
            lines.push("- 構造上の警告・脆弱性フラグは検出されていません。".to_string());
        }
    } else {
        lines.push("- 診断メトリクスは現在利用できません。".to_string());
    }

    lines.join("\n").trim().to_string()
}

pub fn synthesize_article_amendment_impact(b: &LegalContextBundle) -> String {
    let cap_str = if b.caption.is_empty() {
        String::new()
    } else {
        format!("（{}）", b.caption)
    };
    let mut lines: Vec<String> = vec![format!("## {}{cap_str} の法改正・実務影響分析", b.title)];

    // 1. Mishiko status & diff summary
    lines.push(String::new());
    lines.push("### 1. 未施行改正（`mishiko`）の状況".to_string());
    if let Some(ref mc) = b.mishiko_change {
        let st_label = match mc.status.as_str() {
            "A" => "新設（追加）",
            "M" => "一部改正（変更）",
            "D" => "削除",
            "" => "改正",
            other => other,
        };
        lines.push(format!("> **⚠ 未施行改正が予定されています（{st_label}）**"));
        lines.push(String::new());
        lines.push(format!(
            "- **施行予定日**: `{}`",
            mc.in_force_date
                .as_deref()
                .unwrap_or("政令指定日（未確定）")
        ));
        if let Some(ref note) = mc.date_note {
            if !note.is_empty() {
                lines.push(format!("- **施行日注記**: {note}"));
            }
        }
        if let Some(ref prom) = mc.promulgated_date {
            if !prom.is_empty() {
                lines.push(format!("- **公布日**: `{prom}`"));
            }
        }
        lines.push(format!(
            "- **根拠改正法令**: {}",
            mc.amending_law.as_deref().unwrap_or("情報なし")
        ));

        if let Some(ref diff) = b.mishiko_diff {
            lines.push(format!(
                "- **差分規模**: 追加 `+{}` 行 / 削除 `-{}` 行",
                diff.stats.added, diff.stats.deleted
            ));
            let mut diff_bullets: Vec<String> = Vec::new();
            for row in &diff.rows {
                if row.row_type == DiffRowType::Equal {
                    continue;
                }
                let old_s: String = row
                    .old_segments
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<String>()
                    .trim()
                    .to_string();
                let new_s: String = row
                    .new_segments
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<String>()
                    .trim()
                    .to_string();
                if old_s.is_empty() && new_s.is_empty() {
                    continue;
                }
                let line_tag = row
                    .old_line_no
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "?".to_string());
                match row.row_type {
                    DiffRowType::Replace => {
                        let del_chunks: Vec<&str> = row
                            .old_segments
                            .iter()
                            .filter(|s| s.op == DiffOp::Delete && !s.text.trim().is_empty())
                            .map(|s| s.text.trim())
                            .collect();
                        let ins_chunks: Vec<&str> = row
                            .new_segments
                            .iter()
                            .filter(|s| s.op == DiffOp::Insert && !s.text.trim().is_empty())
                            .map(|s| s.text.trim())
                            .collect();
                        if !del_chunks.is_empty() || !ins_chunks.is_empty() {
                            let old_frag = if del_chunks.is_empty() {
                                "（追記）".to_string()
                            } else {
                                truncate_chars(&del_chunks.iter().take(2).copied().collect::<Vec<_>>().join(" / "), 80)
                            };
                            let new_frag = if ins_chunks.is_empty() {
                                "（削除）".to_string()
                            } else {
                                truncate_chars(&ins_chunks.iter().take(2).copied().collect::<Vec<_>>().join(" / "), 110)
                            };
                            diff_bullets.push(format!(
                                "  - **改定（L{line_tag}）**: 「{old_frag}」 → 「{new_frag}」"
                            ));
                        } else {
                            diff_bullets.push(format!(
                                "  - **改定（L{line_tag}）**: {}",
                                truncate_chars(&new_s, 140)
                            ));
                        }
                    }
                    DiffRowType::Insert if !new_s.is_empty() => {
                        diff_bullets
                            .push(format!("  - **新設追加**: {}", truncate_chars(&new_s, 160)));
                    }
                    DiffRowType::Delete if !old_s.is_empty() => {
                        diff_bullets.push(format!("  - **削除**: {}", truncate_chars(&old_s, 160)));
                    }
                    _ => {}
                }
                if diff_bullets.len() >= 6 {
                    break;
                }
            }
            if !diff_bullets.is_empty() {
                lines.push("- **主な変更点サマリー**:".to_string());
                lines.extend(diff_bullets);
            }
        }
    } else {
        lines.push("- 本条に対する未施行改正（`mishiko`）は現在検出されていません。".to_string());
        if b.law_mishiko_count > 0 {
            let law_title = b
                .law_summary
                .as_ref()
                .map(|l| l.title.as_str())
                .unwrap_or("同法");
            lines.push(format!(
                "- ※ ただし、**{law_title}全体**では他の **{}箇条** に未施行改正（最短施行予定: `{}`）が存在します。",
                b.law_mishiko_count,
                b.law_mishiko_next_date.as_deref().unwrap_or("未定")
            ));
        }
    }

    // 2. Recent git history
    lines.push(String::new());
    lines.push(format!("### 2. 直近の改正履歴（全{}リビジョン）", b.history_total));
    if !b.history_revisions.is_empty() {
        for rev in b.history_revisions.iter().take(3) {
            let am = if !rev.amending_laws.is_empty() {
                rev.amending_laws
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("、")
            } else if !rev.subject.is_empty() {
                rev.subject.clone()
            } else {
                "履歴登録".to_string()
            };
            lines.push(format!(
                "- **`{}`** — {am}（`+{} / -{}`）",
                rev.in_force.as_deref().unwrap_or("日付不明"),
                rev.lines_added,
                rev.lines_deleted
            ));
        }
    } else {
        lines.push("- Git リポジトリ上の改正履歴メタデータは確認されませんでした。".to_string());
    }

    // 3. Ripple impact
    lines.push(String::new());
    lines.push("### 3. 他法令・政省令への波及範囲（クロスレファレンス影響度）".to_string());
    let same_preview = if b.same_law_incoming.is_empty() {
        "なし".to_string()
    } else {
        b.same_law_incoming
            .iter()
            .take(4)
            .map(|x| {
                let art = if !x.source_article_num.is_empty() {
                    x.source_article_num.clone()
                } else {
                    file_stem(&x.source_file)
                };
                format!("{art}{}", if x.is_junyo { "（準用）" } else { "" })
            })
            .collect::<Vec<_>>()
            .join("、")
    };
    let cross_preview = if b.cross_law_incoming.is_empty() {
        "なし".to_string()
    } else {
        b.cross_law_incoming
            .iter()
            .take(3)
            .map(|x| {
                let art = if !x.source_article_num.is_empty() {
                    x.source_article_num.clone()
                } else {
                    file_stem(&x.source_file)
                };
                format!(
                    "{} {art}{}",
                    x.source_law_title,
                    if x.is_junyo { "（準用）" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join("、")
    };
    lines.push(format!(
        "| 波及区分 | 参照件数 | 主な影響先 |\n\
         | --- | ---: | --- |\n\
         | 同法内の被参照 | {}件 | {same_preview} |\n\
         | 他法令からの直接被参照（本条指定） | {}件 | {cross_preview} |\n\
         | 他法令からの法令全体被参照 | {}件 | 施行令・施行規則・関連特別法等 |",
        b.same_law_incoming.len(),
        b.cross_exact_total,
        b.cross_law_level_total
    ));

    if let Some(ref j) = b.junyo {
        if !j.expansions.is_empty() {
            lines.push(String::new());
            lines.push(format!(
                "- **本条が準用している条文（{}件）への依存**:",
                j.count
            ));
            for exp in j.expansions.iter().take(5) {
                let m_flag = match b
                    .junyo_target_mishiko
                    .get(&(exp.target_law.clone(), exp.target_file.clone()))
                {
                    Some(opt_date) => format!(
                        " ⚠ **準用元にも未施行改正あり（{}）**",
                        opt_date.as_deref().unwrap_or("時期未定")
                    ),
                    None => String::new(),
                };
                lines.push(format!(
                    "  - {} {}（読替え {}件）{m_flag}",
                    exp.target_law_title,
                    exp.target_article_num,
                    exp.substitutions.len()
                ));
            }
        }
    }

    // 4. Actionable practical checklist
    lines.push(String::new());
    lines.push("### 4. 実務チェックリスト".to_string());
    if let Some(ref mc) = b.mishiko_change {
        lines.push(format!(
            "- [ ] 施行予定日（`{}`）までに、社内規程・利用規約・業務フローの改定スケジュールを確定する。",
            mc.in_force_date.as_deref().unwrap_or("政令指定日")
        ));
        if mc.date_note.as_deref().map(|s| !s.is_empty()).unwrap_or(false) {
            lines.push("- [ ] 施行日が政令委任・未確定のため、官報・関係省庁の施行期日政令およびパブリックコメントを継続監視する。".to_string());
        }
    } else {
        lines.push("- [ ] 本条の現行テキストは安定していますが、施行規則・ガイドライン・Q&Aレベルの改訂有無を併せて確認する。".to_string());
    }
    if let Some(ref j) = b.junyo {
        if j.count > 0 {
            lines.push(format!(
                "- [ ] 本条は {} 件の準用規定を含むため、準用元条文の改正が間接的に本条の義務範囲を変動させないか確認する。",
                j.count
            ));
        }
    }
    if b.cross_exact_total > 0 {
        lines.push(format!(
            "- [ ] 他法令から本条への直接参照が {} 件あるため、関連特別法・政省令における読替え・適用除外を確認する。",
            b.cross_exact_total
        ));
    }
    if b.cases_exact_total > 0 {
        lines.push(format!(
            "- [ ] 本条を直接引用する判例が {} 件存在するため、改正後も従来判例の規範（射程）が維持されるかを検証する。",
            b.cases_exact_total
        ));
    }

    lines.join("\n").trim().to_string()
}

pub fn synthesize_article_case_summary(b: &LegalContextBundle) -> String {
    let mut lines: Vec<String> = vec![format!("## {} の関連判例サマリー", b.title)];
    if b.top_cases.is_empty() {
        lines.push(format!(
            "\n{} に直接または法令レベルで紐づく収録判例は確認されませんでした。",
            b.title
        ));
        return lines.join("\n");
    }

    if b.cases_are_law_level {
        let law_title = b
            .law_summary
            .as_ref()
            .map(|l| l.title.as_str())
            .unwrap_or("同法");
        lines.push(format!(
            "\n本条を直接引用する判例は未検出のため、**{law_title}全体**（全{}件）の主要判例上位{}件を整理しています。",
            b.cases_law_total,
            b.top_cases.len()
        ));
    } else {
        lines.push(format!(
            "\n本条を直接引用する判例は **{}件**（同法全体 **{}件**）です。最高裁・高裁を優先して主要判例を要約します。",
            b.cases_exact_total, b.cases_law_total
        ));
    }

    lines.push(String::new());
    for (idx, c) in b.top_cases.iter().take(5).enumerate() {
        let title_str = if !c.case_name.is_empty() {
            c.case_name.as_str()
        } else {
            c.case_no.as_str()
        };
        lines.push(format!("### {}. [{}] {title_str}", idx + 1, c.court_group_label));
        lines.push(format!(
            "- **裁判所・言渡日**: {} / `{}`（{}）",
            c.court,
            c.decision_date.as_deref().unwrap_or("不明"),
            c.case_no
        ));
        if !c.summary.is_empty() {
            lines.push(format!("- **概要**: {}", truncate_chars(&c.summary, 180)));
        }
        if !c.cited_law_titles.is_empty() {
            let cited = c
                .cited_law_titles
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join("、");
            lines.push(format!("- **主な引用法令**: {cited}"));
        }
    }
    lines.push(String::new());
    lines.push("> 下部の判例引用チップをクリックして判例ビューを開くと、「判例3行要約」で主文・規範・判決後改正チェックを実行できます。".to_string());
    lines.join("\n").trim().to_string()
}

pub fn synthesize_article_translate_en(b: &LegalContextBundle) -> String {
    let bilingual = b.bilingual.as_ref();
    let law_title_en = bilingual.and_then(|bi| bi.law_title_en.as_deref());
    let art_num_en = bilingual.and_then(|bi| bi.article_num_en.as_deref());
    let caption_en = bilingual.and_then(|bi| bi.caption_en.as_deref());

    let heading_parts: Vec<&str> = [law_title_en, art_num_en].into_iter().flatten().collect();
    let heading_en = heading_parts.join(" — ");
    let mut lines: Vec<String> = vec![format!(
        "## {} — 英訳・英語解説{}",
        b.title,
        if heading_en.is_empty() {
            String::new()
        } else {
            format!(" ({heading_en})")
        }
    )];

    if let Some(bi) = bilingual.filter(|bi| bi.has_official_translation) {
        lines.push(format!(
            "> **公式・収録対訳あり** (`{}`)",
            bi.translation_source
                .as_deref()
                .unwrap_or("Japanese Law Translation / Curated")
        ));
        if let Some(cap_en) = caption_en {
            lines.push(format!("\n**Caption / 見出し**: `{cap_en}` ({})", b.caption));
        }
        lines.push(String::new());
        lines.push("### 1. English Translation (Paragraph-by-Paragraph)".to_string());
        let mut shown = 0usize;
        for pair in &bi.pairs {
            if let Some(ref en_text) = pair.en_text {
                let en_trimmed = en_text.trim();
                if en_trimmed.is_empty() {
                    continue;
                }
                let p_lbl = match pair.para_num {
                    Some(pn) => format!("Paragraph {pn}"),
                    None => format!("Line {}", pair.line_no),
                };
                lines.push(format!("- **{p_lbl}**: {en_trimmed}"));
                shown += 1;
                if shown >= 12 {
                    break;
                }
            }
        }
    } else {
        lines.push("> **構造化英語ブリーフ + 法務省標準法令用語対訳**: 本条はオフライン公式全文対訳セット未収録のため、条文構造の英語要約と法務省標準対訳グロッサリーを提示しています。".to_string());
        lines.push(String::new());
        lines.push("### 1. Structured English Legal Overview".to_string());
        let blocks = b
            .parsed
            .as_ref()
            .map(|p| group_article_paragraphs(&p.paragraphs))
            .unwrap_or_default();
        let en_modality = |m: &str| -> &'static str {
            match m {
                "義務規定" => "Mandatory Obligation (`shall`)",
                "禁止規定" => "Prohibition (`must not`)",
                "権限・任意規定" => "Discretionary Authority (`may`)",
                "準用・読替え規定" => "Mutatis Mutandis Application (`apply mutatis mutandis`)",
                "みなし規定" => "Deeming Provision (`deemed to be`)",
                "推定規定" => "Presumption (`presumed to be`)",
                "定義規定" => "Statutory Definition (`means`)",
                "効果・責任規定" => "Legal Effect / Liability",
                "原則・基準規定" => "General Rule / Standard",
                "一般規定" => "Substantive Provision",
                _ => "Provision",
            }
        };
        let statute_name = law_title_en
            .or_else(|| b.law_summary.as_ref().map(|l| l.title.as_str()))
            .or(b.law_path.as_deref())
            .unwrap_or("");
        lines.push(format!(
            "- **Statute**: {statute_name} ({})",
            b.law_path.as_deref().unwrap_or("")
        ));
        let prov_cap = caption_en.or_else(|| (!b.caption.is_empty()).then_some(b.caption.as_str()));
        lines.push(format!(
            "- **Provision**: {}{}",
            art_num_en.unwrap_or(b.article_num.as_str()),
            prov_cap.map(|c| format!(" — *{c}*")).unwrap_or_default()
        ));
        let mishiko_status = match b.mishiko_change.as_ref() {
            Some(mc) => format!(
                "pending amendment scheduled (`{}`)",
                mc.in_force_date.as_deref().unwrap_or("TBD")
            ),
            None => "currently in force with no pending amendment".to_string(),
        };
        lines.push(format!(
            "- **Structure**: {} paragraph(s), {} statutory term(s), {} *mutatis mutandis* (`準用`) expansion(s), {mishiko_status}.",
            blocks.len(),
            b.definitions.len(),
            b.junyo.as_ref().map(|j| j.count).unwrap_or(0)
        ));
        for blk in blocks.iter().take(6) {
            let full_t = blk.texts.join(" ");
            let mod_ja = detect_modality(&full_t);
            let (_, prov) = split_main_and_proviso(&full_t);
            let prov_note = if prov.is_some() {
                " *(includes proviso / `provided, however`)*"
            } else {
                ""
            };
            let items_note = if !blk.items.is_empty() {
                format!(" *(enumerates {} item(s))*", blk.items.len())
            } else {
                String::new()
            };
            lines.push(format!(
                "  - **Para. {}**: {}{prov_note}{items_note}",
                blk.para_num,
                en_modality(mod_ja)
            ));
        }
    }

    // 2. MOJ Standard Legal Glossary terms
    lines.push(String::new());
    lines.push("### 2. 法務省 標準法令用語対訳 (MOJ Legal Glossary)".to_string());
    if let Some(bi) = bilingual.filter(|bi| !bi.glossary_terms.is_empty()) {
        lines.push("| 日本語法令用語 | 英語対訳 (EN) | カテゴリ | 出現数 |".to_string());
        lines.push("| --- | --- | --- | ---: |".to_string());
        for gt in bi.glossary_terms.iter().take(15) {
            let cat = if gt.category.is_empty() {
                "-"
            } else {
                gt.category.as_str()
            };
            lines.push(format!("| **{}** | `{}` | {cat} | {} |", gt.ja, gt.en, gt.occurrences));
        }
    } else {
        const CORE_TERMS: &[(&str, &str)] = &[
            ("使用者", "employer"),
            ("労働者", "worker"),
            ("年次有給休暇", "annual paid leave"),
            ("有給休暇", "paid leave"),
            ("故意", "intent / intentional"),
            ("過失", "negligence"),
            ("損害賠償", "compensation for loss or damage"),
            ("不法行為", "tort"),
            ("仮名加工情報", "pseudonymously processed information"),
            ("個人情報", "personal information"),
            ("第三者", "third party"),
            ("準用する", "apply mutatis mutandis"),
            ("読み替える", "replace terms"),
            ("ただし", "provided, however, that"),
            ("しなければならない", "must / shall"),
            ("してはならない", "must not"),
            ("みなす", "deem"),
            ("厚生労働省令", "Order of the Ministry of Health, Labour and Welfare"),
        ];
        let matched: Vec<(&str, &str)> = CORE_TERMS
            .iter()
            .copied()
            .filter(|(ja, _)| b.raw_markdown.contains(ja))
            .collect();
        if !matched.is_empty() {
            lines.push("| 日本語法令用語 | 英語対訳 (EN) |".to_string());
            lines.push("| --- | --- |".to_string());
            for (ja, en) in matched.into_iter().take(12) {
                lines.push(format!("| **{ja}** | `{en}` |"));
            }
        } else {
            lines.push("- 条文内の標準対訳用語は検出されませんでした。".to_string());
        }
    }

    if let Some(bi) = bilingual {
        if !bi.jlt_search_url.is_empty() {
            lines.push(String::new());
            lines.push(format!(
                "- **外部公式参照**: [日本法令外国語訳データベースシステム (JLT)]({})",
                bi.jlt_search_url
            ));
        }
    }
    lines.push("- *ヒント: 右上 `⚙ 設定` で Ollama / Gemini / OpenAI / Claude を接続すると、任意条文の自然な全文英訳・逐語解説も生成できます。*".to_string());
    lines.join("\n").trim().to_string()
}

pub async fn synthesize_article_custom(
    b: &LegalContextBundle,
    question: &str,
    searcher: &dyn CorpusSearcher,
) -> (String, Vec<AssistantCitation>) {
    let q = question.trim();
    if q.is_empty() {
        return (synthesize_article_explain(b), b.citations.clone());
    }

    let keywords = extract_keywords(q);
    let mut extra_citations = b.citations.clone();
    let mut lines: Vec<String> = vec![
        format!("## 質問へのグラウンデッド回答：{}", b.title),
        format!("> **質問**: {q}"),
    ];

    let q_low = q.to_lowercase();
    let wants_amendment = ["改正", "未施行", "施行日", "施行予定", "mishiko", "履歴", "法改正"]
        .iter()
        .any(|k| q.contains(k));
    let wants_junyo = ["準用", "読替", "読み替え"].iter().any(|k| q.contains(k));
    let wants_cases = ["判例", "裁判例", "最高裁", "判決", "高裁", "地裁"]
        .iter()
        .any(|k| q.contains(k));
    let wants_en = ["英訳", "英語", "translate", "english"]
        .iter()
        .any(|k| q_low.contains(k));

    lines.push(String::new());
    lines.push("### 1. 現在の条文コンテキストからの該当箇所".to_string());
    let mut local_hits: Vec<String> = Vec::new();

    let blocks = b
        .parsed
        .as_ref()
        .map(|p| group_article_paragraphs(&p.paragraphs))
        .unwrap_or_default();
    let mut scored_blocks: Vec<(usize, i32, &ParagraphBlock, Vec<String>)> = Vec::new();
    for blk in &blocks {
        let mut parts: Vec<&str> = blk.texts.iter().map(|s| s.as_str()).collect();
        parts.extend(blk.items.iter().map(|(_, t)| t.as_str()));
        let para_text = parts.join(" ");
        let para_low = para_text.to_lowercase();
        let matched_kw = match_distinct_keywords(&para_low, &keywords);
        if !matched_kw.is_empty() {
            let max_len = matched_kw
                .iter()
                .map(|k| k.chars().count())
                .max()
                .unwrap_or(0);
            let score = matched_kw.len() * 10 + max_len;
            scored_blocks.push((score, -blk.para_num, blk, matched_kw));
        }
    }
    scored_blocks.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, _, blk, matched_kw) in scored_blocks.into_iter().take(4) {
        let mut parts: Vec<&str> = blk.texts.iter().map(|s| s.as_str()).collect();
        parts.extend(blk.items.iter().map(|(_, t)| t.as_str()));
        let para_text = parts.join(" ");
        let kw_disp = matched_kw
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join("`, `");
        local_hits.push(format!(
            "- **第{}項**（一致: `{kw_disp}`）: {}",
            blk.para_num,
            truncate_chars(&para_text, 220)
        ));
    }

    for d in &b.definitions {
        let hay = format!("{} {}", d.term, d.def_text).to_lowercase();
        if keywords.iter().any(|kw| hay.contains(&kw.to_lowercase())) {
            let src = if !d.def_article_num.is_empty() {
                d.def_article_num.as_str()
            } else {
                d.def_file.as_str()
            };
            local_hits.push(format!(
                "- **定義 `{}`**（{src}）: {}",
                d.term,
                truncate_chars(&d.def_text, 160)
            ));
        }
    }

    if let Some(ref j) = b.junyo {
        if !j.expansions.is_empty()
            && (wants_junyo
                || j.expansions.iter().any(|exp| {
                    let low = exp.expanded_text.to_lowercase();
                    keywords.iter().any(|kw| low.contains(&kw.to_lowercase()))
                }))
        {
            for exp in j.expansions.iter().take(3) {
                let txt = if !exp.expanded_text.is_empty() {
                    &exp.expanded_text
                } else {
                    &exp.original_text
                };
                let flat = txt.replace('\n', " ");
                local_hits.push(format!(
                    "- **準用展開（{} {}）**: {}",
                    exp.target_law_title,
                    exp.target_article_num,
                    truncate_chars(&flat, 170)
                ));
            }
        }
    }

    if wants_amendment {
        if let Some(ref mc) = b.mishiko_change {
            local_hits.push(format!(
                "- **未施行改正あり**: 施行予定 `{}` / 根拠: {}",
                mc.in_force_date.as_deref().unwrap_or("未定"),
                mc.amending_law.as_deref().unwrap_or("不明")
            ));
        } else if let Some(latest) = b.history_revisions.first() {
            let am = if !latest.amending_laws.is_empty() {
                latest
                    .amending_laws
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("・")
            } else {
                latest.subject.clone()
            };
            local_hits.push(format!(
                "- **改正履歴**: 本条に未施行改正なし。直近改正は `{}`（{am}）。",
                latest.in_force.as_deref().unwrap_or("不明")
            ));
        }
    }

    if wants_en {
        if let Some(ref bi) = b.bilingual {
            if !bi.glossary_terms.is_empty() {
                let term_str = bi
                    .glossary_terms
                    .iter()
                    .take(5)
                    .map(|gt| format!("{}={}", gt.ja, gt.en))
                    .collect::<Vec<_>>()
                    .join(" / ");
                local_hits.push(format!("- **関連英語対訳用語**: {term_str}"));
            }
        }
    }

    if !local_hits.is_empty() {
        lines.extend(local_hits.into_iter().take(7));
    } else if let Some(first_blk) = blocks.first() {
        let first_txt = first_blk.texts.join(" ");
        lines.push(format!(
            "- 質問語と完全一致する文言は本条内で直接ヒットしませんでしたが、本条第1項の骨子は「{}」です。",
            truncate_chars(&first_txt, 170)
        ));
    } else {
        lines.push("- 本条内の直接一致箇所は見つかりませんでした。".to_string());
    }

    // 2. Related precedents
    let show_cases = !b.top_cases.is_empty()
        && (wants_cases
            || b.top_cases.iter().any(|c| {
                let hay = format!("{} {}", c.case_name, c.summary).to_lowercase();
                keywords.iter().any(|kw| hay.contains(&kw.to_lowercase()))
            }));
    if show_cases {
        lines.push(String::new());
        lines.push("### 2. 本条に関連する主要判例".to_string());
        for c in b.top_cases.iter().take(4) {
            lines.push(format!(
                "- **{}** `{}` {} — {}",
                c.court_group_label,
                c.decision_date.as_deref().unwrap_or(""),
                c.case_no,
                c.case_name
            ));
        }
    }

    // 3. Cross-corpus PGroonga search
    let fts_candidates = pick_fts_candidates(&keywords, q);
    let mut search_q = fts_candidates
        .first()
        .cloned()
        .unwrap_or_else(|| q.chars().take(32).collect());
    let mut fts_articles = Vec::new();
    let mut fts_cases = Vec::new();

    for cand_q in &fts_candidates {
        if let Some(sr) = searcher.search_statutes(cand_q, "articles", 5).await {
            let filtered: Vec<_> = sr
                .articles
                .into_iter()
                .filter(|hit| {
                    !(Some(hit.law_path.as_str()) == b.law_path.as_deref()
                        && Some(hit.file.as_str()) == b.file_name.as_deref())
                })
                .take(4)
                .collect();
            if !filtered.is_empty() {
                fts_articles = filtered;
                search_q = cand_q.clone();
                break;
            }
        }
    }
    for cand_q in &fts_candidates {
        let hits = searcher.search_cases(cand_q, 4).await;
        if !hits.is_empty() {
            fts_cases = hits;
            break;
        }
    }

    if !fts_articles.is_empty() || !fts_cases.is_empty() {
        let sec_num = if show_cases { 3 } else { 2 };
        lines.push(String::new());
        lines.push(format!(
            "### {sec_num}. 法令・判例データベース横断検索（クエリ: `{search_q}`）"
        ));
        for hit in fts_articles {
            let snip = mark_tag_re().replace_all(&hit.snippet, "**");
            let cap_part = if hit.caption.is_empty() {
                String::new()
            } else {
                format!("（{}）", hit.caption)
            };
            let snip_part = if snip.is_empty() {
                String::new()
            } else {
                format!(": {}", truncate_chars(&snip, 120))
            };
            lines.push(format!(
                "- **[条文]** {} {}{cap_part}{snip_part}",
                hit.law_title, hit.article_num
            ));
            let art_lbl = if !hit.article_num.is_empty() {
                hit.article_num.as_str()
            } else {
                hit.file.as_str()
            };
            extra_citations.push(AssistantCitation {
                kind: TargetKind::Article,
                label: truncate_chars(&format!("{} {art_lbl}", hit.law_title), 48),
                law_path: Some(hit.law_path),
                file: Some(hit.file),
                case_id: None,
                badge: Some("検索ヒット".to_string()),
            });
        }
        for ch in fts_cases {
            let snip = mark_tag_re().replace_all(&ch.snippet, "**");
            let title_str = if !ch.case_name.is_empty() {
                ch.case_name.as_str()
            } else {
                ch.case_no.as_str()
            };
            let snip_part = if snip.is_empty() {
                String::new()
            } else {
                format!(": {}", truncate_chars(&snip, 110))
            };
            lines.push(format!(
                "- **[判例]** {} `{}` {title_str}{snip_part}",
                ch.court_group_label,
                ch.decision_date.as_deref().unwrap_or("")
            ));
            let c_lbl = format!(
                "{} {} {title_str}",
                ch.court_group_label,
                ch.decision_date.as_deref().unwrap_or("")
            )
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
            extra_citations.push(AssistantCitation {
                kind: TargetKind::Case,
                label: truncate_chars(&c_lbl, 52),
                law_path: None,
                file: None,
                case_id: Some(ch.case_id),
                badge: Some("判例検索".to_string()),
            });
        }
    }

    (
        lines.join("\n").trim().to_string(),
        dedupe_citations(extra_citations, 18),
    )
}

// ---------------------------------------------------------------------------
// Built-in Local Grounded Synthesis Engine — Case (Judgment) Target
// ---------------------------------------------------------------------------

pub fn synthesize_case_summary(b: &LegalContextBundle) -> String {
    let Some(ref detail) = b.case_detail else {
        return "判例データが読み込まれていません。".to_string();
    };
    let c = &detail.case;
    let mut lines: Vec<String> = vec![
        format!(
            "## {} {}（{}）判例要約",
            c.court,
            c.decision_date.as_deref().unwrap_or(""),
            c.case_no
        ),
        format!(
            "**事件名**: {}｜**種別**: {} / {}",
            if c.case_name.is_empty() { "不明" } else { c.case_name.as_str() },
            if c.case_type.is_empty() { "不明" } else { c.case_type.as_str() },
            if c.decision_type.is_empty() { "判決" } else { c.decision_type.as_str() }
        ),
    ];

    let facts_src = if !b.facts_excerpt.is_empty() {
        b.facts_excerpt.as_str()
    } else {
        c.summary.as_str()
    };
    let fact_1 = {
        let s = extract_first_sentence(facts_src, 160);
        if s.is_empty() {
            "事案の詳細は本文「事案の概要」をご参照ください。".to_string()
        } else {
            s
        }
    };
    let shuben_1 = {
        let s = extract_first_sentence(&b.shuben, 150);
        if s.is_empty() {
            "主文の詳細は判決冒頭をご参照ください。".to_string()
        } else {
            s
        }
    };
    let status_1 = if !b.amended_statutes.is_empty() {
        let am_names = b
            .amended_statutes
            .iter()
            .take(3)
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("・");
        let suffix = if b.amended_statutes.len() > 3 { "等" } else { "" };
        format!(
            "引用条文 {} 件のうち **{} 件（{am_names}{suffix}）が判決後に改正済み** のため、現行法への適用射程に要注意。",
            detail.cited_statutes.len(),
            b.amended_statutes.len()
        )
    } else {
        format!(
            "引用条文 {} 件について、判決言渡日以降の条文改正は検出されていません。",
            detail.cited_statutes.len()
        )
    };

    lines.extend([
        String::new(),
        "### 3行エグゼクティブ・サマリー".to_string(),
        format!("1. **事案**: {fact_1}"),
        format!("2. **結論**: {shuben_1}"),
        format!("3. **現在効力**: {status_1}"),
        String::new(),
        "### 1. 主文（結論）".to_string(),
    ]);

    if !b.shuben.is_empty() {
        for sline in b.shuben.lines().take(8) {
            lines.push(format!("> {sline}"));
        }
    } else {
        lines.push("- 主文セクションは自動分離されませんでした。".to_string());
    }

    lines.push(String::new());
    lines.push("### 2. 事案と争点（構成見出し・冒頭要旨）".to_string());
    if !detail.sections.is_empty() {
        let sec_str = detail
            .sections
            .iter()
            .take(8)
            .map(|s| format!("`{}`", truncate_chars(&s.title, 26)))
            .collect::<Vec<_>>()
            .join(" → ");
        lines.push(format!("- **判決の構成**: {sec_str}"));
    }
    if !b.facts_excerpt.is_empty() {
        let flat = b.facts_excerpt.replace('\n', " ");
        lines.push(format!("- **事案の要旨**: {}", truncate_chars(&flat, 320)));
    }
    if !b.holding_excerpt.is_empty() {
        let flat = b.holding_excerpt.replace('\n', " ");
        lines.push(format!("- **判断・規範の抜粋**: {}", truncate_chars(&flat, 320)));
    }

    lines.push(String::new());
    lines.push("### 3. 引用条文の現在効力チェック".to_string());
    if !b.amended_statutes.is_empty() {
        lines.push(format!(
            "> **⚠ 判決後改正アラート**: 言渡日（`{}`）以降に **{}件** の引用条文が改正されています。",
            c.decision_date.as_deref().unwrap_or("不明"),
            b.amended_statutes.len()
        ));
        lines.push(String::new());
        lines.push("| 引用表記 | 対象法令 | 改正回数 | 最新施行日 |".to_string());
        lines.push("| --- | --- | ---: | --- |".to_string());
        for st_item in b.amended_statutes.iter().take(8) {
            lines.push(format!(
                "| **{}** | {} | {}回 | `{}` |",
                st_item.text,
                st_item.target_law_title.as_deref().unwrap_or("-"),
                st_item.amendment_count_since,
                st_item.latest_in_force_date.as_deref().unwrap_or("不明")
            ));
        }
    } else {
        lines.push("- 判決言渡日以降に改正された引用条文は検出されませんでした。".to_string());
    }

    if !b.unamended_statutes.is_empty() {
        let other_labels = b
            .unamended_statutes
            .iter()
            .take(8)
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("、");
        let more = if b.unamended_statutes.len() > 8 {
            format!(" ほか {} 件", b.unamended_statutes.len() - 8)
        } else {
            String::new()
        };
        lines.push(format!("- **その他の主な引用条文**: {other_labels}{more}"));
    }

    lines.push(String::new());
    lines.push("### 4. 関連する重要判例".to_string());
    if !detail.related_cases.is_empty() {
        for rc in detail.related_cases.iter().take(5) {
            lines.push(format!(
                "- **{}** `{}` {} — {}",
                rc.court_group_label,
                rc.decision_date.as_deref().unwrap_or("不明"),
                rc.case_no,
                rc.case_name
            ));
        }
    } else {
        lines.push("- 関連判例は登録されていません。".to_string());
    }

    lines.join("\n").trim().to_string()
}

pub fn synthesize_case_explain(b: &LegalContextBundle) -> String {
    let Some(ref detail) = b.case_detail else {
        return "判例データが読み込まれていません。".to_string();
    };
    let c = &detail.case;
    let mut lines: Vec<String> = vec![
        format!(
            "## {} {}（{}）の争点と規範の整理",
            c.court,
            c.decision_date.as_deref().unwrap_or(""),
            c.case_no
        ),
        format!(
            "**事件名**: {}（{} / {}）",
            if c.case_name.is_empty() { "不明" } else { c.case_name.as_str() },
            if c.case_type.is_empty() { "一般" } else { c.case_type.as_str() },
            if c.decision_type.is_empty() { "判決" } else { c.decision_type.as_str() }
        ),
        String::new(),
        "### 1. 判決の論理構造（セクション一覧）".to_string(),
    ];

    if !detail.sections.is_empty() {
        for sec in detail.sections.iter().take(12) {
            lines.push(format!("- **L{}**: {}", sec.line_no, sec.title));
        }
    } else {
        lines.push("- 明示的な見出し構造は検出されませんでした。".to_string());
    }

    lines.push(String::new());
    lines.push("### 2. 主文と事案の骨子".to_string());
    if !b.shuben.is_empty() {
        let flat = b.shuben.replace('\n', " ");
        lines.push(format!("- **主文要旨**: {}", truncate_chars(&flat, 240)));
    }
    if !b.facts_excerpt.is_empty() {
        let flat = b.facts_excerpt.replace('\n', " ");
        lines.push(format!("- **事案の骨子**: {}", truncate_chars(&flat, 300)));
    }

    lines.push(String::new());
    lines.push("### 3. 抽出された法的規範・判断基準".to_string());
    let head_lines: Vec<&str> = detail
        .lines
        .iter()
        .take(500)
        .map(|l| l.text.as_str())
        .collect();
    let full_sample = clean_judgment_lines(&head_lines);
    let mut norm_sentences: Vec<String> = Vec::new();
    for sent in split_sentences_after_period(&full_sample) {
        let s = clean_norm_sentence(sent);
        let len = s.chars().count();
        if (28..=280).contains(&len) && norm_sentence_re().is_match(&s) && !norm_sentences.contains(&s) {
            norm_sentences.push(s);
            if norm_sentences.len() >= 5 {
                break;
            }
        }
    }
    if !norm_sentences.is_empty() {
        for ns in norm_sentences {
            lines.push(format!("- {ns}"));
        }
    } else if !b.holding_excerpt.is_empty() {
        let flat = b.holding_excerpt.replace('\n', " ");
        lines.push(format!("- {}", truncate_chars(&flat, 320)));
    } else {
        lines.push("- 定型的な規範表現は自動抽出されませんでした。原文の「理由」欄をご参照ください。".to_string());
    }

    lines.push(String::new());
    lines.push("### 4. 適用・引用条文と改正留意点".to_string());
    if !detail.cited_statutes.is_empty() {
        for st_item in b
            .amended_statutes
            .iter()
            .chain(b.unamended_statutes.iter())
            .take(10)
        {
            let badge = if st_item.amended_since {
                format!(
                    " ⚠ **判決後改正あり（最新施行: `{}`）**",
                    st_item.latest_in_force_date.as_deref().unwrap_or("不明")
                )
            } else {
                String::new()
            };
            lines.push(format!(
                "- **{}**（{} / 出現{}回）{badge}",
                st_item.text,
                st_item.target_law_title.as_deref().unwrap_or("未解決"),
                st_item.occurrences
            ));
        }
    } else {
        lines.push("- 引用条文は検出されませんでした。".to_string());
    }

    lines.join("\n").trim().to_string()
}

pub fn synthesize_case_amendment_impact(b: &LegalContextBundle) -> String {
    let Some(ref detail) = b.case_detail else {
        return "判例データが読み込まれていません。".to_string();
    };
    let c = &detail.case;
    let mut lines: Vec<String> = vec![
        format!(
            "## {} {}（{}）引用条文の改正影響チェック",
            c.court,
            c.decision_date.as_deref().unwrap_or(""),
            c.case_no
        ),
        format!(
            "- **判決言渡日**: `{}` / **引用条文総数**: `{}件` / **判決後改正あり**: `{}件`",
            c.decision_date.as_deref().unwrap_or("不明"),
            detail.cited_statutes.len(),
            b.amended_statutes.len()
        ),
        String::new(),
    ];

    if !b.amended_statutes.is_empty() {
        lines.push(format!(
            "> **⚠ 要注意**: 以下の **{}条** は本判決（`{}`）の言渡後に改正されています。現行法での先例価値・射程を確認してください。",
            b.amended_statutes.len(),
            c.decision_date.as_deref().unwrap_or("不明")
        ));
        lines.push(String::new());
        lines.push("### 1. 判決後に改正された引用条文".to_string());
        lines.push("| 引用条文 | 対象法令 | 改正回数 | 最新施行日 | 留意事項 |".to_string());
        lines.push("| --- | --- | ---: | --- | --- |".to_string());
        for s in &b.amended_statutes {
            let note = if s.predates_history {
                "最古収録版以前"
            } else {
                "時点参照Diffで要件変更を確認"
            };
            lines.push(format!(
                "| **{}** | {} | {}回 | `{}` | {note} |",
                s.text,
                s.target_law_title.as_deref().unwrap_or("-"),
                s.amendment_count_since,
                s.latest_in_force_date.as_deref().unwrap_or("不明")
            ));
        }
    } else {
        lines.push("> **✓ 改正検出なし**: 本判決が引用している解決済み条文について、判決言渡日以降の条文改正は検出されていません。".to_string());
    }

    lines.push(String::new());
    lines.push("### 2. 改正が確認されない引用条文".to_string());
    if !b.unamended_statutes.is_empty() {
        for s in b.unamended_statutes.iter().take(10) {
            lines.push(format!(
                "- {}（{} / 最新施行日: `{}`）",
                s.text,
                s.target_law_title.as_deref().unwrap_or("法令未解決"),
                s.latest_in_force_date.as_deref().unwrap_or("現行")
            ));
        }
        if b.unamended_statutes.len() > 10 {
            lines.push(format!("- *ほか {} 件*", b.unamended_statutes.len() - 10));
        }
    } else {
        lines.push("- 該当条文はありません。".to_string());
    }

    lines.extend([
        String::new(),
        "### 3. 実務上の検証チェックリスト".to_string(),
        "- [ ] 下部の「判決後改正あり」チップから対象条文を開き、`改正Diff` モードで判決当時と現行条文の文言差を比較する。".to_string(),
        "- [ ] 法改正が本判決の法理を明文化（立法化）したものか、逆に射程を修正・制限したものかを確認する。".to_string(),
        "- [ ] 関連判例（特に改正後の後続裁判例）で本判決の規範が維持されているかを検証する。".to_string(),
    ]);

    lines.join("\n").trim().to_string()
}

pub fn synthesize_case_translate_en(b: &LegalContextBundle) -> String {
    let Some(ref detail) = b.case_detail else {
        return "Case detail is not available.".to_string();
    };
    let c = &detail.case;
    let court_en = match c.court_group.as_str() {
        "supreme" => "Supreme Court of Japan",
        "ip_high" => "Intellectual Property High Court",
        "high" => "High Court",
        "district" => "District Court",
        "summary" => "Summary Court",
        _ => c.court.as_str(),
    };

    let mut lines: Vec<String> = vec![
        format!(
            "## English Case Brief — {court_en} ({})",
            c.decision_date.as_deref().unwrap_or("N/A")
        ),
        String::new(),
        "### 1. Case Metadata".to_string(),
        format!("- **Court**: {court_en} ({})", c.court),
        format!("- **Decision Date**: `{}`", c.decision_date.as_deref().unwrap_or("N/A")),
        format!("- **Case Number**: `{}`", if c.case_no.is_empty() { "N/A" } else { c.case_no.as_str() }),
        format!("- **Case Title (JP)**: {}", if c.case_name.is_empty() { "N/A" } else { c.case_name.as_str() }),
        format!(
            "- **Category / Type**: {} / {}",
            if c.case_type.is_empty() { "General" } else { c.case_type.as_str() },
            if c.decision_type.is_empty() { "Judgment" } else { c.decision_type.as_str() }
        ),
        String::new(),
        "### 2. Cited Statutory Provisions & Current Validity".to_string(),
    ];

    if !detail.cited_statutes.is_empty() {
        for s in b
            .amended_statutes
            .iter()
            .chain(b.unamended_statutes.iter())
            .take(10)
        {
            let status_en = if s.amended_since {
                format!(
                    "⚠ Amended since judgment ({} revision(s), latest in force: `{}`)",
                    s.amendment_count_since,
                    s.latest_in_force_date.as_deref().unwrap_or("unknown")
                )
            } else {
                "✓ No post-judgment amendment detected".to_string()
            };
            lines.push(format!(
                "- **{}** ({}) — {status_en}",
                s.text,
                s.target_law_title.as_deref().unwrap_or("Unresolved")
            ));
        }
    } else {
        lines.push("- No resolved statutory citations extracted.".to_string());
    }

    let shuben_preview = if b.shuben.is_empty() {
        "N/A".to_string()
    } else {
        truncate_chars(&b.shuben.replace('\n', " "), 260)
    };
    lines.extend([
        String::new(),
        "### 3. Disposition (主文) Excerpt (JP Primary Source)".to_string(),
        format!("> {shuben_preview}"),
        String::new(),
        "- *Tip: Configure Ollama, Gemini, OpenAI, or Claude in `⚙ 設定` to translate the full holding and reasoning into idiomatic legal English.*".to_string(),
    ]);

    lines.join("\n").trim().to_string()
}

pub async fn synthesize_case_custom(
    b: &LegalContextBundle,
    question: &str,
    searcher: &dyn CorpusSearcher,
) -> (String, Vec<AssistantCitation>) {
    let Some(ref detail) = b.case_detail else {
        return ("判例データが読み込まれていません。".to_string(), b.citations.clone());
    };
    let q = question.trim();
    if q.is_empty() {
        return (synthesize_case_summary(b), b.citations.clone());
    }

    let keywords = extract_keywords(q);
    let mut extra_citations = b.citations.clone();
    let mut lines: Vec<String> = vec![
        format!("## 質問へのグラウンデッド回答：{}", b.title),
        format!("> **質問**: {q}"),
        String::new(),
        "### 1. 本判決テキスト内の該当箇所".to_string(),
    ];

    let mut matched_lines: Vec<String> = Vec::new();
    for ln in &detail.lines {
        let txt = ln.text.trim();
        if txt.is_empty() || page_num_line_re().is_match(txt) {
            continue;
        }
        let txt_low = txt.to_lowercase();
        let hits: Vec<&String> = keywords
            .iter()
            .filter(|kw| txt_low.contains(&kw.to_lowercase()))
            .collect();
        if !hits.is_empty() {
            let hit_disp = hits
                .iter()
                .take(3)
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("`, `");
            matched_lines.push(format!(
                "- **L{}**（一致: `{hit_disp}`）: {}",
                ln.line_no,
                truncate_chars(txt, 180)
            ));
            if matched_lines.len() >= 6 {
                break;
            }
        }
    }

    if ["改正", "現行", "効力", "変更"].iter().any(|k| q.contains(k)) {
        if !b.amended_statutes.is_empty() {
            let am_list = b
                .amended_statutes
                .iter()
                .take(5)
                .map(|s| {
                    format!(
                        "{}（最新施行: {}）",
                        s.text,
                        s.latest_in_force_date.as_deref().unwrap_or("不明")
                    )
                })
                .collect::<Vec<_>>()
                .join("、");
            matched_lines.insert(0, format!("- **⚠ 判決後改正あり**: {am_list}"));
        } else {
            matched_lines.insert(
                0,
                "- **現在効力**: 引用条文に判決後の改正は検出されていません。".to_string(),
            );
        }
    }

    if !matched_lines.is_empty() {
        lines.extend(matched_lines.into_iter().take(6));
    } else {
        lines.push(format!(
            "- 質問語と直接一致する行は判決本文内で見つかりませんでした。主文要旨: 「{}」",
            extract_first_sentence(&b.shuben, 150)
        ));
    }

    let fts_candidates = pick_fts_candidates(&keywords, q);
    let mut search_q = fts_candidates
        .first()
        .cloned()
        .unwrap_or_else(|| q.chars().take(32).collect());
    let mut fts_articles = Vec::new();
    let mut fts_cases = Vec::new();

    for cand_q in &fts_candidates {
        if let Some(sr) = searcher.search_statutes(cand_q, "articles", 4).await {
            if !sr.articles.is_empty() {
                fts_articles = sr.articles;
                search_q = cand_q.clone();
                break;
            }
        }
    }
    for cand_q in &fts_candidates {
        let hits: Vec<_> = searcher
            .search_cases(cand_q, 5)
            .await
            .into_iter()
            .filter(|ch| ch.case_id != detail.case.case_id)
            .take(4)
            .collect();
        if !hits.is_empty() {
            fts_cases = hits;
            break;
        }
    }

    if !fts_articles.is_empty() || !fts_cases.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "### 2. 関連条文・類似判例の横断検索（クエリ: `{search_q}`）"
        ));
        for hit in fts_articles {
            lines.push(format!(
                "- **[条文]** {} {}（{}）",
                hit.law_title, hit.article_num, hit.caption
            ));
            let art_lbl = if !hit.article_num.is_empty() {
                hit.article_num.as_str()
            } else {
                hit.file.as_str()
            };
            extra_citations.push(AssistantCitation {
                kind: TargetKind::Article,
                label: truncate_chars(&format!("{} {art_lbl}", hit.law_title), 48),
                law_path: Some(hit.law_path),
                file: Some(hit.file),
                case_id: None,
                badge: Some("関連条文".to_string()),
            });
        }
        for ch in fts_cases {
            let title_str = if !ch.case_name.is_empty() {
                ch.case_name.as_str()
            } else {
                ch.case_no.as_str()
            };
            lines.push(format!(
                "- **[判例]** {} `{}` {title_str}",
                ch.court_group_label,
                ch.decision_date.as_deref().unwrap_or("")
            ));
            let c_lbl = format!(
                "{} {} {title_str}",
                ch.court_group_label,
                ch.decision_date.as_deref().unwrap_or("")
            )
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
            extra_citations.push(AssistantCitation {
                kind: TargetKind::Case,
                label: truncate_chars(&c_lbl, 52),
                law_path: None,
                file: None,
                case_id: Some(ch.case_id),
                badge: Some("関連判例".to_string()),
            });
        }
    }

    (
        lines.join("\n").trim().to_string(),
        dedupe_citations(extra_citations, 18),
    )
}

pub async fn synthesize_corpus_custom(
    question: &str,
    searcher: &dyn CorpusSearcher,
) -> (String, Vec<AssistantCitation>) {
    let q = question.trim();
    let keywords = extract_keywords(q);
    let fts_candidates = pick_fts_candidates(&keywords, q);
    let mut search_q = fts_candidates
        .first()
        .cloned()
        .unwrap_or_else(|| q.chars().take(40).collect());

    let mut citations: Vec<AssistantCitation> = Vec::new();
    let mut lines: Vec<String> = vec![
        "## 法令・判例コーパス横断リサーチ".to_string(),
        format!("> **質問**: {q}"),
        String::new(),
    ];

    let mut art_hits = Vec::new();
    let mut law_hits = Vec::new();
    let mut case_hits = Vec::new();

    let query_list = if fts_candidates.is_empty() {
        vec![search_q.clone()]
    } else {
        fts_candidates.clone()
    };

    for cand_q in &query_list {
        if let Some(sr) = searcher.search_statutes(cand_q, "all", 6).await {
            if !sr.articles.is_empty() || !sr.laws.is_empty() {
                law_hits = sr.laws.into_iter().take(4).collect();
                art_hits = sr.articles.into_iter().take(6).collect();
                search_q = cand_q.clone();
                break;
            }
        }
    }
    for cand_q in &query_list {
        let hits = searcher.search_cases(cand_q, 5).await;
        if !hits.is_empty() {
            case_hits = hits;
            break;
        }
    }

    if !art_hits.is_empty() {
        lines.push(format!("### 1. 関連条文（クエリ: `{search_q}`）"));
        for h in &art_hits {
            let snip = mark_tag_re().replace_all(&h.snippet, "**");
            let cap_part = if h.caption.is_empty() {
                String::new()
            } else {
                format!("（{}）", h.caption)
            };
            let snip_part = if snip.is_empty() {
                String::new()
            } else {
                format!(": {}", truncate_chars(&snip, 140))
            };
            lines.push(format!(
                "- **{} {}**{cap_part}{snip_part}",
                h.law_title, h.article_num
            ));
            let art_lbl = if !h.article_num.is_empty() {
                h.article_num.as_str()
            } else {
                h.file.as_str()
            };
            citations.push(AssistantCitation {
                kind: TargetKind::Article,
                label: truncate_chars(&format!("{} {art_lbl}", h.law_title), 48),
                law_path: Some(h.law_path.clone()),
                file: Some(h.file.clone()),
                case_id: None,
                badge: Some("条文ヒット".to_string()),
            });
        }
    }
    if !case_hits.is_empty() {
        lines.push(String::new());
        lines.push("### 2. 関連判例".to_string());
        for ch in &case_hits {
            let snip = mark_tag_re().replace_all(&ch.snippet, "**");
            let title_str = if !ch.case_name.is_empty() {
                ch.case_name.as_str()
            } else {
                ch.case_no.as_str()
            };
            let snip_part = if snip.is_empty() {
                String::new()
            } else {
                format!(": {}", truncate_chars(&snip, 120))
            };
            lines.push(format!(
                "- **{}** `{}` {title_str}{snip_part}",
                ch.court_group_label,
                ch.decision_date.as_deref().unwrap_or("")
            ));
            let c_lbl = format!(
                "{} {} {title_str}",
                ch.court_group_label,
                ch.decision_date.as_deref().unwrap_or("")
            )
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
            citations.push(AssistantCitation {
                kind: TargetKind::Case,
                label: truncate_chars(&c_lbl, 52),
                law_path: None,
                file: None,
                case_id: Some(ch.case_id.clone()),
                badge: Some(
                    if ch.court_group_label.is_empty() {
                        "判例".to_string()
                    } else {
                        ch.court_group_label.clone()
                    },
                ),
            });
        }
    }
    if art_hits.is_empty() && case_hits.is_empty() && !law_hits.is_empty() {
        lines.push("### 関連法令".to_string());
        for lw in &law_hits {
            lines.push(format!("- **{}**（{} / `{}`）", lw.title, lw.law_num, lw.law_path));
        }
    }
    if art_hits.is_empty() && case_hits.is_empty() && law_hits.is_empty() {
        lines.push(format!(
            "クエリ `{search_q}` に一致する条文・判例が見つかりませんでした。具体的な法令名・条文番号やキーワードでお試しください。"
        ));
    }

    (
        lines.join("\n").trim().to_string(),
        dedupe_citations(citations, 16),
    )
}

// ---------------------------------------------------------------------------
// Live LLM Prompt Builder (strict alternating-role coalescing)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmMessage {
    pub role: String,
    pub content: String,
}

pub fn build_llm_prompts(
    bundle: &LegalContextBundle,
    action: AssistantAction,
    question: &str,
    history: &[AssistantHistoryMessage],
) -> (String, Vec<LlmMessage>) {
    build_llm_prompts_with_mode(bundle, action, question, history, ThinkingMode::Balanced, None)
}

pub fn build_llm_prompts_with_mode(
    bundle: &LegalContextBundle,
    action: AssistantAction,
    question: &str,
    history: &[AssistantHistoryMessage],
    mode: ThinkingMode,
    enrichment: Option<&DeepSearchEnrichment>,
) -> (String, Vec<LlmMessage>) {
    let mut system_prompt = concat!(
        "あなたは日本法（法令・未施行改正・準用読替え・裁判例）専門のリーガルリサーチAIアシスタントです。\n",
        "必ず提供された一次法令・判例コンテキストに厳密に基づき、根拠のない条文番号や判例を創作せずに回答してください。\n",
        "回答は見出し・箇条書き・表を用いた読みやすい Markdown 形式で簡潔かつ実務的に記述してください。\n",
        "未施行改正（mishiko）や判決後改正（amended_since）が存在する場合は、実務上の注意点として必ず明示してください。"
    )
    .to_string();

    if mode == ThinkingMode::Deep {
        system_prompt.push_str(
            "\n【じっくり思考モード】規定の法的構造・要件分解・ただし書例外・定義語・準用読替え・未施行改正・関連最高裁判例および他法令波及を多角的に深く検証し、実務家レベルの徹底した分析を行ってください。",
        );
    }

    let is_article = bundle.target_kind == ContextTargetKind::Article;
    let is_case = bundle.target_kind == ContextTargetKind::Case;
    let base_instruction = match action {
        AssistantAction::Explain => {
            if is_article {
                "提供された一次資料に基づき、対象条文の原則・ただし書・各号の要件構造、重要な定義語、準用読替え展開、関連判例、構造上の留意点を体系的に解説してください。"
            } else {
                "提供された裁判例資料に基づき、事案の概要、主文、核心的な争点と裁判所が示した法的規範、適用条文の整理を行ってください。"
            }
        }
        AssistantAction::AmendmentImpact => {
            if is_article {
                "提供された未施行改正（mishiko）・改正履歴・他法令被参照（クロスレファレンス）・準用関係に基づき、法改正の要点と実務影響・対応チェックリストを分析してください。"
            } else {
                "提供された裁判例の引用条文と判決後改正（amended_since）データに基づき、改正された条文と現行法における本判決の射程・実務上の検証ポイントを解説してください。"
            }
        }
        AssistantAction::CaseSummary => {
            if is_case {
                "提供された裁判例資料に基づき、①3行エグゼクティブ要約（事案・結論・現在効力）、②主文、③争点と規範、④引用条文の判決後改正アラートを簡潔にまとめてください。"
            } else {
                "提供された対象条文と関連判例に基づき、実務上重要な裁判例の傾向と解釈上のポイントを要約してください。"
            }
        }
        AssistantAction::TranslateEn => {
            "Provide an accurate, natural legal English translation and concise legal commentary for the provided Japanese legal provision, honoring MOJ Standard Legal Dictionary terminology."
        }
        AssistantAction::Custom => {
            "提供された一次資料を根拠に、以下の質問に対して的確かつ具体的に回答してください。"
        }
    };

    let mut user_task = base_instruction.to_string();
    if !question.trim().is_empty() {
        user_task.push_str("\n\n【ユーザーからの質問】\n");
        user_task.push_str(question.trim());
    }

    let context_prompt = match bundle.target_kind {
        ContextTargetKind::Article => format_article_prompt_with_mode(bundle, mode, enrichment),
        ContextTargetKind::Case => format_case_prompt_with_mode(bundle, mode, enrichment),
        ContextTargetKind::Corpus => {
            let mut base = vec![bundle.prompt_text.clone()];
            if mode == ThinkingMode::Deep {
                if let Some(enr) = enrichment {
                    append_deep_enrichment_to_prompt(&mut base, enr);
                }
            }
            cap_prompt_chars_limit(base.join("\n"), prompt_char_budget(mode))
        }
    };

    let mut messages: Vec<LlmMessage> = vec![
        LlmMessage {
            role: "user".to_string(),
            content: format!("以下の一次資料コンテキストを参照してください：\n\n{context_prompt}"),
        },
        LlmMessage {
            role: "assistant".to_string(),
            content: "一次法令・判例コンテキストを受領しました。この根拠資料に基づいて回答します。".to_string(),
        },
    ];

    let max_hist = if mode == ThinkingMode::Deep { 10 } else { 6 };
    let start_idx = history.len().saturating_sub(max_hist);
    for msg in &history[start_idx..] {
        let content = truncate_chars(&msg.content, 1500);
        if content.is_empty() {
            continue;
        }
        let role = match msg.role {
            AssistantRole::User => "user",
            AssistantRole::Assistant => "assistant",
        };
        if let Some(last) = messages.last_mut() {
            if last.role == role {
                last.content.push_str("\n\n");
                last.content.push_str(&content);
                continue;
            }
        }
        messages.push(LlmMessage {
            role: role.to_string(),
            content,
        });
    }

    if let Some(last) = messages.last_mut() {
        if last.role == "user" {
            last.content.push_str("\n\n");
            last.content.push_str(&user_task);
        } else {
            messages.push(LlmMessage {
                role: "user".to_string(),
                content: user_task,
            });
        }
    }

    (system_prompt, messages)
}

// ---------------------------------------------------------------------------
// AssistantService
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct AssistantConfigState {
    provider: AssistantProvider,
    model: String,
    base_url: String,
    temperature: f64,
    thinking_mode: ThinkingMode,
    api_keys: HashMap<AssistantProvider, String>,
    persisted: bool,
}

impl Default for AssistantConfigState {
    fn default() -> Self {
        Self {
            provider: AssistantProvider::Local,
            model: DEFAULT_LOCAL_MODEL.to_string(),
            base_url: String::new(),
            temperature: 0.2,
            thinking_mode: ThinkingMode::Balanced,
            api_keys: HashMap::new(),
            persisted: false,
        }
    }
}

pub struct AssistantService {
    state: RwLock<AssistantConfigState>,
    pool: RwLock<Option<PgPool>>,
    http_client: reqwest::Client,
    http_client_no_proxy: reqwest::Client,
    ollama_probe_client: reqwest::Client,
}

impl Default for AssistantService {
    fn default() -> Self {
        Self::new()
    }
}

impl AssistantService {
    pub fn new() -> Self {
        let live_timeout = Duration::from_secs(LIVE_LLM_TIMEOUT_SECS);
        // Provider clients never follow redirects (see `build_http_client`).
        let http_client = build_http_client(live_timeout, USER_AGENT, false, false);
        let http_client_no_proxy = build_http_client(live_timeout, USER_AGENT, true, false);
        let ollama_probe_client = build_http_client(
            Duration::from_millis(OLLAMA_PROBE_TIMEOUT_MS),
            USER_AGENT,
            true,
            false,
        );

        Self {
            state: RwLock::new(AssistantConfigState::default()),
            pool: RwLock::new(None),
            http_client,
            http_client_no_proxy,
            ollama_probe_client,
        }
    }

    pub fn is_ready(&self) -> bool {
        true
    }

    pub fn reset_config(&self) {
        *self.state.write() = AssistantConfigState::default();
    }

    /// Load persisted AI provider configuration and AES-256-GCM encrypted API keys
    /// from PostgreSQL `ai_provider_configs` on server startup.
    pub async fn load_from_db(&self, pool: &PgPool) -> AppResult<bool> {
        self.load_from_db_for_user(pool, None).await
    }

    /// Load persisted AI provider configuration (optionally preferring a specific `user_id`),
    /// attaching `pool` so subsequent config updates persist automatically.
    pub async fn load_from_db_for_user(
        &self,
        pool: &PgPool,
        user_id: Option<&str>,
    ) -> AppResult<bool> {
        *self.pool.write() = Some(pool.clone());
        let Some(cfg) = persistence::load_provider_config(pool, user_id).await? else {
            return Ok(false);
        };
        {
            let mut guard = self.state.write();
            guard.provider = cfg.provider;
            guard.model = if cfg.model.trim().is_empty() {
                provider_default_model(cfg.provider).to_string()
            } else {
                cfg.model
            };
            // The row may have been written by an older build or edited out-of-band: apply the
            // same validation as the API and fall back to the official endpoint on failure.
            guard.base_url = match validate_provider_base_url(&cfg.base_url) {
                Ok(url) if !url.is_empty() => url,
                Ok(_) => provider_default_base_url(cfg.provider).to_string(),
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "Ignoring invalid persisted AI base_url; using the provider default"
                    );
                    provider_default_base_url(cfg.provider).to_string()
                }
            };
            guard.temperature = cfg.temperature.clamp(0.0, 2.0);
            guard.thinking_mode = cfg.thinking_mode;
            guard.api_keys = cfg.api_keys;
            guard.persisted = true;
        }
        Ok(true)
    }

    pub fn active_thinking_mode(&self) -> ThinkingMode {
        self.state.read().thinking_mode
    }

    fn client_for_url(&self, url: &str, force_no_proxy: bool) -> &reqwest::Client {
        if force_no_proxy || is_loopback_url(url) {
            &self.http_client_no_proxy
        } else {
            &self.http_client
        }
    }

    fn detect_env_providers(&self) -> Vec<String> {
        let mut detected = Vec::new();
        let env_nonempty = |k: &str| {
            std::env::var(k)
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
        };
        if env_nonempty("OPENAI_API_KEY") {
            detected.push("openai_compat".to_string());
        }
        if env_nonempty("GEMINI_API_KEY") || env_nonempty("GOOGLE_API_KEY") {
            detected.push("gemini".to_string());
        }
        if env_nonempty("ANTHROPIC_API_KEY") {
            detected.push("anthropic".to_string());
        }
        if env_nonempty("OLLAMA_HOST") || env_nonempty("OLLAMA_BASE_URL") {
            detected.push("ollama".to_string());
        }
        detected
    }

    /// API key that may be attached to a request for `provider` sent to `base_url`.
    ///
    /// Keys are credentials for one specific service, so they are only released to
    /// - the provider's official endpoint, or
    /// - the exact base URL that is currently saved for that provider (i.e. the endpoint the
    ///   administrator stored the key for).
    ///
    /// Keys taken from the server environment are only ever sent to the official endpoint.
    /// Any other base URL gets no key; the caller has to supply one explicitly. Without this
    /// binding, a single `POST /api/assistant/test` with a foreign `base_url` would deliver
    /// the stored (or environment) key to that host.
    pub fn api_key_for_endpoint(&self, provider: AssistantProvider, base_url: &str) -> String {
        let default_url = provider_default_base_url(provider);
        let is_official = base_url.trim().is_empty() || same_endpoint(base_url, default_url);

        let (stored, is_saved_endpoint) = {
            let guard = self.state.read();
            let stored = guard
                .api_keys
                .get(&provider)
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty());
            let saved = guard.provider == provider && same_endpoint(&guard.base_url, base_url);
            (stored, saved)
        };

        if let Some(key) = stored {
            return if is_official || is_saved_endpoint {
                key
            } else {
                String::new()
            };
        }
        if is_official {
            self.get_effective_api_key(provider)
        } else {
            String::new()
        }
    }

    /// Stored key for `provider`, falling back to the provider's environment variable.
    ///
    /// This answers "is a key configured?" only. Use [`Self::api_key_for_endpoint`] to decide
    /// which key may actually be sent to a given base URL.
    pub fn get_effective_api_key(&self, provider: AssistantProvider) -> String {
        if let Some(stored) = self.state.read().api_keys.get(&provider) {
            let trimmed = stored.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        let read_env = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        match provider {
            AssistantProvider::OpenaiCompat => read_env("OPENAI_API_KEY").unwrap_or_default(),
            AssistantProvider::Gemini => read_env("GEMINI_API_KEY")
                .or_else(|| read_env("GOOGLE_API_KEY"))
                .unwrap_or_default(),
            AssistantProvider::Anthropic => read_env("ANTHROPIC_API_KEY").unwrap_or_default(),
            AssistantProvider::Local | AssistantProvider::Ollama => String::new(),
        }
    }

    fn get_ollama_base_url(&self) -> String {
        {
            let guard = self.state.read();
            if guard.provider == AssistantProvider::Ollama && !guard.base_url.is_empty() {
                return guard.base_url.clone();
            }
        }
        let env_url = std::env::var("OLLAMA_BASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                std::env::var("OLLAMA_HOST")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
            });
        if let Some(mut u) = env_url {
            u = u.trim().to_string();
            if !u.starts_with("http://") && !u.starts_with("https://") {
                u = format!("http://{u}");
            }
            return u.trim_end_matches('/').to_string();
        }
        DEFAULT_OLLAMA_BASE_URL.to_string()
    }

    async fn probe_ollama(&self) -> (bool, Vec<String>) {
        let base = self.get_ollama_base_url();
        let url = format!("{base}/api/tags");
        let resp = match self
            .ollama_probe_client
            .get(&url)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            _ => return (false, Vec::new()),
        };
        let Ok(raw_body) = read_response_text_limited(resp, MAX_LLM_JSON_BODY_BYTES).await else {
            return (false, Vec::new());
        };
        let Ok(data) = serde_json::from_str::<Value>(&raw_body) else {
            return (false, Vec::new());
        };
        let models: Vec<String> = data
            .get("models")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| item.get("name").and_then(|n| n.as_str()).map(String::from))
                    .take(30)
                    .collect()
            })
            .unwrap_or_default();
        (true, models)
    }

    pub async fn get_status(&self) -> AssistantStatusResponse {
        let (active_provider, active_model, base_url, thinking_mode, persisted) = {
            let g = self.state.read();
            (
                g.provider,
                g.model.clone(),
                g.base_url.clone(),
                g.thinking_mode.as_str().to_string(),
                g.persisted,
            )
        };

        let has_api_key = if active_provider == AssistantProvider::Local {
            false
        } else {
            !self
                .api_key_for_endpoint(active_provider, &base_url)
                .is_empty()
        };

        let mut configured_providers = Vec::new();
        let mut api_key_hints = BTreeMap::new();
        for pid in [
            AssistantProvider::Gemini,
            AssistantProvider::Anthropic,
            AssistantProvider::OpenaiCompat,
        ] {
            let eff = self.get_effective_api_key(pid);
            if !eff.is_empty() {
                configured_providers.push(pid.as_str().to_string());
                api_key_hints.insert(pid.as_str().to_string(), mask_key_hint(&eff));
            }
        }

        let (ollama_available, ollama_models) = self.probe_ollama().await;
        let mut env_detected = self.detect_env_providers();
        if ollama_available && !env_detected.iter().any(|p| p == "ollama") {
            env_detected.push("ollama".to_string());
        }

        AssistantStatusResponse {
            active_provider,
            active_model,
            base_url,
            has_api_key,
            configured_providers,
            api_key_hints,
            ollama_available,
            ollama_models,
            env_providers_detected: env_detected,
            supported_providers: supported_providers_json(),
            thinking_mode,
            persisted,
        }
    }

    fn apply_config_in_memory(&self, req: &AssistantConfigRequest) -> AppResult<AssistantConfigState> {
        let provider = req.provider;
        let mut cleaned_url = validate_provider_base_url(&req.base_url)?;
        let mut cleaned_model = req.model.trim().to_string();
        if control_char_re().is_match(&cleaned_model) || cleaned_model.chars().count() > 200 {
            return Err(AppError::BadRequest("Invalid model name".to_string()));
        }
        if cleaned_model.is_empty() {
            cleaned_model = provider_default_model(provider).to_string();
        }
        if cleaned_url.is_empty() {
            cleaned_url = provider_default_base_url(provider).to_string();
        }
        if req.temperature.is_nan() || !(0.0..=2.0).contains(&req.temperature) {
            return Err(AppError::BadRequest(
                "temperature must be between 0.0 and 2.0".to_string(),
            ));
        }

        let parsed_thinking_mode = match req.thinking_mode.as_deref() {
            Some(raw) if !raw.trim().is_empty() => {
                let parsed = ThinkingMode::from_str_opt(raw).ok_or_else(|| {
                    AppError::BadRequest(
                        "thinking_mode must be one of 'fast', 'balanced', or 'deep'".to_string(),
                    )
                })?;
                Some(parsed)
            }
            _ => None,
        };

        let sanitized_key_opt = match req.api_key.as_deref() {
            Some(raw) => {
                let key_val = sanitize_api_key_input(raw);
                if control_char_re().is_match(&key_val) {
                    return Err(AppError::BadRequest(
                        "Invalid characters in api_key".to_string(),
                    ));
                }
                Some(key_val)
            }
            None => None,
        };

        let snapshot = {
            let mut guard = self.state.write();

            // Re-pointing a provider at a different (non-official) endpoint while keeping the
            // stored key would hand that key to the new host. Require it to be re-entered.
            let supplies_key = sanitized_key_opt.is_some();
            let has_stored_key = guard
                .api_keys
                .get(&provider)
                .is_some_and(|k| !k.trim().is_empty());
            let keeps_endpoint = same_endpoint(&cleaned_url, provider_default_base_url(provider))
                || (guard.provider == provider && same_endpoint(&guard.base_url, &cleaned_url));
            if has_stored_key && !supplies_key && !keeps_endpoint {
                return Err(AppError::BadRequest(
                    "接続先 (base_url) を変更する場合は、送信先を確認のうえ API キーを再入力してください。保存済みの API キーは別の接続先へは送信されません。"
                        .to_string(),
                ));
            }

            guard.provider = provider;
            guard.model = cleaned_model;
            guard.base_url = cleaned_url;
            guard.temperature = req.temperature;
            if let Some(tm) = parsed_thinking_mode {
                guard.thinking_mode = tm;
            }
            if let Some(key_val) = sanitized_key_opt {
                if !key_val.is_empty() {
                    guard.api_keys.insert(provider, key_val);
                } else {
                    guard.api_keys.remove(&provider);
                }
            }
            guard.clone()
        };

        Ok(snapshot)
    }

    /// Update configuration (also automatically persists encrypted API keys to PostgreSQL
    /// when a `PgPool` was attached via `load_from_db`).
    pub async fn update_config(
        &self,
        req: &AssistantConfigRequest,
    ) -> AppResult<AssistantStatusResponse> {
        let snapshot = self.apply_config_in_memory(req)?;
        let attached_pool = self.pool.read().clone();
        if let Some(pool) = attached_pool {
            persistence::save_provider_config(
                &pool,
                GLOBAL_CONFIG_ID,
                None,
                snapshot.provider,
                &snapshot.model,
                &snapshot.base_url,
                snapshot.temperature,
                snapshot.thinking_mode,
                &snapshot.api_keys,
            )
            .await?;
            self.state.write().persisted = true;
        }
        Ok(self.get_status().await)
    }

    /// Update configuration and immediately persist encrypted API keys + settings
    /// to PostgreSQL `ai_provider_configs`, returning `AssistantStatusResponse` with `persisted: true`.
    pub async fn update_config_persisted(
        &self,
        pool: &PgPool,
        user_id: Option<&str>,
        req: &AssistantConfigRequest,
    ) -> AppResult<AssistantStatusResponse> {
        let snapshot = self.apply_config_in_memory(req)?;
        *self.pool.write() = Some(pool.clone());
        persistence::save_provider_config(
            pool,
            GLOBAL_CONFIG_ID,
            user_id,
            snapshot.provider,
            &snapshot.model,
            &snapshot.base_url,
            snapshot.temperature,
            snapshot.thinking_mode,
            &snapshot.api_keys,
        )
        .await?;
        self.state.write().persisted = true;
        Ok(self.get_status().await)
    }

    // ------------------------------------------------------------------
    // Persistent Chat Sessions CRUD (`ai_chat_sessions` / `ai_chat_messages`)
    // ------------------------------------------------------------------

    pub async fn list_sessions(
        &self,
        pool: &PgPool,
        user_id: Option<&str>,
        project_id: Option<&str>,
        include_archived: bool,
    ) -> AppResult<ChatSessionListResponse> {
        persistence::list_sessions(pool, user_id, project_id, include_archived).await
    }

    pub async fn create_session(
        &self,
        pool: &PgPool,
        user_id: Option<&str>,
        req: &ChatSessionCreateRequest,
    ) -> AppResult<ChatSessionSummary> {
        persistence::create_session_from_request(pool, user_id, req).await
    }

    pub async fn get_session_detail(
        &self,
        pool: &PgPool,
        session_id: &str,
    ) -> AppResult<ChatSessionDetailResponse> {
        persistence::get_session_detail(pool, session_id).await
    }

    pub async fn get_session_detail_for_user(
        &self,
        pool: &PgPool,
        session_id: &str,
        user_id: Option<&str>,
    ) -> AppResult<ChatSessionDetailResponse> {
        persistence::get_session_detail_for_user(pool, session_id, user_id).await
    }

    pub async fn update_session(
        &self,
        pool: &PgPool,
        session_id: &str,
        req: &ChatSessionUpdateRequest,
    ) -> AppResult<ChatSessionSummary> {
        persistence::update_session(pool, session_id, req).await
    }

    pub async fn update_session_for_user(
        &self,
        pool: &PgPool,
        session_id: &str,
        user_id: Option<&str>,
        req: &ChatSessionUpdateRequest,
    ) -> AppResult<ChatSessionSummary> {
        persistence::update_session_for_user(pool, session_id, user_id, req).await
    }

    pub async fn delete_session(&self, pool: &PgPool, session_id: &str) -> AppResult<()> {
        persistence::delete_session(pool, session_id).await
    }

    pub async fn delete_session_for_user(
        &self,
        pool: &PgPool,
        session_id: &str,
        user_id: Option<&str>,
    ) -> AppResult<()> {
        persistence::delete_session_for_user(pool, session_id, user_id).await
    }

    pub async fn test_provider(
        &self,
        req: &AssistantConfigRequest,
    ) -> AppResult<AssistantTestResponse> {
        let t0 = Instant::now();
        let provider = req.provider;
        let validated_url = validate_provider_base_url(&req.base_url)?;
        let cleaned_url = if validated_url.is_empty() {
            provider_default_base_url(provider).to_string()
        } else {
            validated_url
        };

        if provider == AssistantProvider::Local {
            return Ok(AssistantTestResponse {
                ok: true,
                provider: AssistantProvider::Local,
                message: "ローカル RAG エンジンは常時利用可能です（APIキー不要）。".to_string(),
                available_models: vec![DEFAULT_LOCAL_MODEL.to_string()],
                latency_ms: 0,
            });
        }

        if provider == AssistantProvider::Ollama {
            let root = if cleaned_url.is_empty() {
                DEFAULT_OLLAMA_BASE_URL
            } else {
                cleaned_url.trim_end_matches('/')
            };
            let url = format!("{root}/api/tags");
            let res = self
                .http_client_no_proxy
                .get(&url)
                .timeout(Duration::from_secs(3))
                .header(reqwest::header::ACCEPT, "application/json")
                .send()
                .await;
            let ms = t0.elapsed().as_millis() as i64;
            return match res {
                Ok(resp) if resp.status().is_success() => {
                    let data = read_response_text_limited(resp, MAX_LLM_JSON_BODY_BYTES)
                        .await
                        .ok()
                        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                        .unwrap_or(Value::Null);
                    let models: Vec<String> = data
                        .get("models")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|item| {
                                    item.get("name").and_then(|n| n.as_str()).map(String::from)
                                })
                                .take(30)
                                .collect()
                        })
                        .unwrap_or_default();
                    Ok(AssistantTestResponse {
                        ok: true,
                        provider: AssistantProvider::Ollama,
                        message: format!(
                            "Ollama に接続しました（利用可能モデル {} 件）。",
                            models.len()
                        ),
                        available_models: models,
                        latency_ms: ms,
                    })
                }
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    let reason_txt = resp.status().canonical_reason().unwrap_or("Error");
                    let body = read_error_body_snippet(resp).await;
                    let detail = extract_http_error_detail(code, reason_txt, &body);
                    Ok(AssistantTestResponse {
                        ok: false,
                        provider: AssistantProvider::Ollama,
                        message: format!(
                            "Ollama へ接続できません: {}",
                            sanitize_error_reason(&detail, &[])
                        ),
                        available_models: Vec::new(),
                        latency_ms: ms,
                    })
                }
                Err(err) => Ok(AssistantTestResponse {
                    ok: false,
                    provider: AssistantProvider::Ollama,
                    message: format!(
                        "Ollama へ接続できません: {}",
                        sanitize_error_reason(&err.to_string(), &[])
                    ),
                    available_models: Vec::new(),
                    latency_ms: ms,
                }),
            };
        }

        // Resolve effective API key (prefer non-empty request key, else stored/env key)
        let raw_input_key = match req.api_key.as_deref() {
            Some(raw) if !raw.is_empty() => {
                let k = sanitize_api_key_input(raw);
                if control_char_re().is_match(&k) {
                    return Err(AppError::BadRequest(
                        "Invalid characters in api_key".to_string(),
                    ));
                }
                k
            }
            _ => String::new(),
        };
        let api_key = if !raw_input_key.is_empty() {
            raw_input_key
        } else {
            self.api_key_for_endpoint(provider, &cleaned_url)
        };

        match provider {
            AssistantProvider::Anthropic => {
                if api_key.is_empty() {
                    return Ok(AssistantTestResponse {
                        ok: false,
                        provider: AssistantProvider::Anthropic,
                        message: "Anthropic API キーが未入力です（console.anthropic.com で発行した sk-ant-api03-... キーを入力してください）。".to_string(),
                        available_models: Vec::new(),
                        latency_ms: 0,
                    });
                }
                let root = if cleaned_url.is_empty() {
                    "https://api.anthropic.com"
                } else {
                    cleaned_url.trim_end_matches('/')
                };
                let url = format!("{root}/v1/models");
                let client = self.client_for_url(&url, false);
                let res = client
                    .get(&url)
                    .timeout(Duration::from_secs(12))
                    .header("x-api-key", &api_key)
                    .header("anthropic-version", "2023-06-01")
                    .header(reqwest::header::ACCEPT, "application/json")
                    .send()
                    .await;
                let ms = t0.elapsed().as_millis() as i64;
                match self.parse_json_response(res).await {
                    Ok(data) => {
                        let models: Vec<String> = data
                            .get("data")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|item| {
                                        item.get("id").and_then(|id| id.as_str()).map(String::from)
                                    })
                                    .take(25)
                                    .collect()
                            })
                            .unwrap_or_default();
                        let req_model = req.model.trim();
                        let extra = if !req_model.is_empty()
                            && !models.is_empty()
                            && !models.iter().any(|m| m == req_model)
                        {
                            format!(
                                "（※ `{req_model}` はこのキーの一覧に見つからないため、下のモデル候補から選択してください）"
                            )
                        } else {
                            String::new()
                        };
                        Ok(AssistantTestResponse {
                            ok: true,
                            provider: AssistantProvider::Anthropic,
                            message: format!(
                                "Anthropic API 接続成功（利用可能モデル {} 件）。{extra}",
                                models.len()
                            ),
                            available_models: models,
                            latency_ms: ms,
                        })
                    }
                    Err(err_msg) => {
                        let reason = sanitize_error_reason(&err_msg, &[api_key.as_str()]);
                        let hint = if api_key.starts_with("sk-ant-oat") {
                            " — `sk-ant-oat...` は OAuth トークンのため公開 API の `x-api-key` では利用できません。console.anthropic.com で発行した `sk-ant-api03-...` 形式の API キーをご利用ください。"
                        } else if !api_key.starts_with("sk-ant-") {
                            " — Anthropic API キーは通常 `sk-ant-api03-...` で始まります。"
                        } else {
                            ""
                        };
                        Ok(AssistantTestResponse {
                            ok: false,
                            provider: AssistantProvider::Anthropic,
                            message: format!("Anthropic 接続エラー: {reason}{hint}"),
                            available_models: Vec::new(),
                            latency_ms: ms,
                        })
                    }
                }
            }
            AssistantProvider::Gemini => {
                if api_key.is_empty() {
                    return Ok(AssistantTestResponse {
                        ok: false,
                        provider: AssistantProvider::Gemini,
                        message: "Google Gemini API キーが未入力です。".to_string(),
                        available_models: Vec::new(),
                        latency_ms: 0,
                    });
                }
                let root = if cleaned_url.is_empty() {
                    "https://generativelanguage.googleapis.com"
                } else {
                    cleaned_url.trim_end_matches('/')
                };
                let url = format!("{root}/v1beta/models");
                let client = self.client_for_url(&url, false);
                let res = client
                    .get(&url)
                    .timeout(Duration::from_secs(12))
                    .header("x-goog-api-key", &api_key)
                    .header(reqwest::header::ACCEPT, "application/json")
                    .send()
                    .await;
                let ms = t0.elapsed().as_millis() as i64;
                match self.parse_json_response(res).await {
                    Ok(data) => {
                        let mut models = Vec::new();
                        if let Some(arr) = data.get("models").and_then(|v| v.as_array()) {
                            for item in arr {
                                let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                                let supports_gen = item
                                    .get("supportedGenerationMethods")
                                    .and_then(|v| v.as_array())
                                    .map(|m| {
                                        m.iter().any(|x| x.as_str() == Some("generateContent"))
                                    })
                                    .unwrap_or(false);
                                if supports_gen && name.starts_with("models/gemini") {
                                    models.push(
                                        name.strip_prefix("models/").unwrap_or(name).to_string(),
                                    );
                                    if models.len() >= 25 {
                                        break;
                                    }
                                }
                            }
                        }
                        Ok(AssistantTestResponse {
                            ok: true,
                            provider: AssistantProvider::Gemini,
                            message: format!(
                                "Google Gemini API 接続成功（利用可能モデル {} 件）。",
                                models.len()
                            ),
                            available_models: models,
                            latency_ms: ms,
                        })
                    }
                    Err(err_msg) => Ok(AssistantTestResponse {
                        ok: false,
                        provider: AssistantProvider::Gemini,
                        message: format!(
                            "Google Gemini 接続エラー: {}",
                            sanitize_error_reason(&err_msg, &[api_key.as_str()])
                        ),
                        available_models: Vec::new(),
                        latency_ms: ms,
                    }),
                }
            }
            AssistantProvider::OpenaiCompat => {
                let root = if cleaned_url.is_empty() {
                    "https://api.openai.com/v1"
                } else {
                    cleaned_url.trim_end_matches('/')
                };
                let url = if let Some(prefix) = root.strip_suffix("/chat/completions") {
                    format!("{prefix}/models")
                } else {
                    format!("{root}/models")
                };
                if api_key.is_empty() && !is_loopback_url(&url) {
                    return Ok(AssistantTestResponse {
                        ok: false,
                        provider: AssistantProvider::OpenaiCompat,
                        message: "API キーが未入力です（ローカル互換サーバーの場合は localhost の Base URL を指定してください）。".to_string(),
                        available_models: Vec::new(),
                        latency_ms: 0,
                    });
                }
                let client = self.client_for_url(&url, false);
                let mut req_builder = client
                    .get(&url)
                    .timeout(Duration::from_secs(12))
                    .header(reqwest::header::ACCEPT, "application/json");
                if !api_key.is_empty() {
                    req_builder =
                        req_builder.header(reqwest::header::AUTHORIZATION, format!("Bearer {api_key}"));
                }
                let res = req_builder.send().await;
                let ms = t0.elapsed().as_millis() as i64;
                match self.parse_json_response(res).await {
                    Ok(data) => {
                        let models: Vec<String> = data
                            .get("data")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|item| {
                                        item.get("id").and_then(|id| id.as_str()).map(String::from)
                                    })
                                    .take(25)
                                    .collect()
                            })
                            .unwrap_or_default();
                        Ok(AssistantTestResponse {
                            ok: true,
                            provider: AssistantProvider::OpenaiCompat,
                            message: format!(
                                "OpenAI 互換 API 接続成功（利用可能モデル {} 件）。",
                                models.len()
                            ),
                            available_models: models,
                            latency_ms: ms,
                        })
                    }
                    Err(err_msg) => Ok(AssistantTestResponse {
                        ok: false,
                        provider: AssistantProvider::OpenaiCompat,
                        message: format!(
                            "OpenAI 互換接続エラー: {}",
                            sanitize_error_reason(&err_msg, &[api_key.as_str()])
                        ),
                        available_models: Vec::new(),
                        latency_ms: ms,
                    }),
                }
            }
            _ => unreachable!(),
        }
    }

    async fn parse_json_response(
        &self,
        res: Result<reqwest::Response, reqwest::Error>,
    ) -> Result<Value, String> {
        let resp = res.map_err(|e| e.to_string())?;
        let status = resp.status();
        if !status.is_success() {
            let body = read_error_body_snippet(resp).await;
            return Err(extract_http_error_detail(
                status.as_u16(),
                status.canonical_reason().unwrap_or("Error"),
                &body,
            ));
        }
        let body = read_response_text_limited(resp, MAX_LLM_JSON_BODY_BYTES).await?;
        if body.trim().is_empty() {
            return Ok(json!({}));
        }
        serde_json::from_str::<Value>(&body).map_err(|e| format!("Invalid JSON response: {e}"))
    }

    // ------------------------------------------------------------------
    // Live LLM Provider Call Implementations (with Deep Thinking & SSE Streaming)
    // ------------------------------------------------------------------

    async fn call_ollama(
        &self,
        model: &str,
        base_url: &str,
        temperature: f64,
        mode: ThinkingMode,
        system_prompt: &str,
        messages: &[LlmMessage],
    ) -> Result<LlmResponse, String> {
        let root = if base_url.is_empty() {
            DEFAULT_OLLAMA_BASE_URL
        } else {
            base_url.trim_end_matches('/')
        };
        let url = format!("{root}/api/chat");
        let mut all_msgs = Vec::with_capacity(messages.len() + 1);
        all_msgs.push(json!({"role": "system", "content": system_prompt}));
        for m in messages {
            all_msgs.push(json!({"role": m.role, "content": m.content}));
        }
        let num_predict: i64 = match mode {
            ThinkingMode::Fast => 2048,
            ThinkingMode::Balanced => 3072,
            ThinkingMode::Deep => 8192,
        };
        let payload = json!({
            "model": model,
            "messages": all_msgs,
            "stream": false,
            "options": {
                "temperature": temperature,
                "num_predict": num_predict,
            },
        });
        let res = self
            .http_client_no_proxy
            .post(&url)
            .header(reqwest::header::ACCEPT, "application/json")
            .json(&payload)
            .send()
            .await;
        let data = self.parse_json_response(res).await?;
        let explicit_thinking = data
            .get("message")
            .and_then(|m| m.get("thinking"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);

        if let Some(txt) = data
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(|v| v.as_str())
        {
            let (clean_txt, tag_thinking) = split_think_tags(txt);
            if !clean_txt.is_empty() {
                return Ok(LlmResponse {
                    text: clean_txt,
                    thinking: explicit_thinking.or(tag_thinking),
                });
            }
        }
        if let Some(txt) = data.get("response").and_then(|v| v.as_str()) {
            let (clean_txt, tag_thinking) = split_think_tags(txt);
            if !clean_txt.is_empty() {
                return Ok(LlmResponse {
                    text: clean_txt,
                    thinking: explicit_thinking.or(tag_thinking),
                });
            }
        }
        Err("Ollama returned an empty response".to_string())
    }

    #[allow(clippy::too_many_arguments)]
    async fn call_openai_compat(
        &self,
        model: &str,
        base_url: &str,
        api_key: &str,
        temperature: f64,
        mode: ThinkingMode,
        system_prompt: &str,
        messages: &[LlmMessage],
    ) -> Result<LlmResponse, String> {
        let root = if base_url.is_empty() {
            "https://api.openai.com/v1"
        } else {
            base_url.trim_end_matches('/')
        };
        let url = if root.ends_with("/chat/completions") {
            root.to_string()
        } else {
            format!("{root}/chat/completions")
        };
        if api_key.is_empty() && !is_loopback_url(&url) {
            return Err("APIキーが未設定です（OpenAI互換）".to_string());
        }

        let mut all_msgs = Vec::with_capacity(messages.len() + 1);
        all_msgs.push(json!({"role": "system", "content": system_prompt}));
        for m in messages {
            all_msgs.push(json!({"role": m.role, "content": m.content}));
        }

        let payload = match mode {
            ThinkingMode::Fast => json!({
                "model": model,
                "messages": all_msgs,
                "temperature": temperature,
                "max_tokens": 2048,
            }),
            ThinkingMode::Balanced => json!({
                "model": model,
                "messages": all_msgs,
                "temperature": temperature,
                "max_tokens": 3072,
            }),
            ThinkingMode::Deep => json!({
                "model": model,
                "messages": all_msgs,
                "temperature": temperature,
                "max_completion_tokens": 8192,
                "reasoning_effort": "high",
            }),
        };

        let url_ref = &url;
        let send_once = |body: Value| async move {
            let client = self.client_for_url(url_ref, false);
            let mut rb = client
                .post(url_ref)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&body);
            if !api_key.is_empty() {
                rb = rb.header(reqwest::header::AUTHORIZATION, format!("Bearer {api_key}"));
            }
            self.parse_json_response(rb.send().await).await
        };

        let mut current = payload;
        let data = loop {
            match send_once(current.clone()).await {
                Ok(d) => break d,
                Err(err) => {
                    let err_low = err.to_ascii_lowercase();
                    if !err_low.contains("400") {
                        return Err(err);
                    }
                    let mut changed = false;
                    if let Some(obj) = current.as_object_mut() {
                        if err_low.contains("temperature") && obj.remove("temperature").is_some() {
                            changed = true;
                        }
                        if (err_low.contains("reasoning_effort")
                            || err_low.contains("max_completion_tokens")
                            || !changed)
                            && (obj.contains_key("reasoning_effort")
                                || obj.contains_key("max_completion_tokens"))
                        {
                            obj.remove("reasoning_effort");
                            if obj.remove("max_completion_tokens").is_some() {
                                obj.insert("max_tokens".to_string(), json!(4096));
                            }
                            changed = true;
                        }
                    }
                    if !changed {
                        return Err(err);
                    }
                }
            }
        };

        if let Some(msg_obj) = data
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("message"))
        {
            let explicit_reasoning = msg_obj
                .get("reasoning_content")
                .or_else(|| msg_obj.get("reasoning"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);

            if let Some(content) = msg_obj.get("content").and_then(|v| v.as_str()) {
                let (clean_txt, tag_thinking) = split_think_tags(content);
                if !clean_txt.is_empty() {
                    return Ok(LlmResponse {
                        text: clean_txt,
                        thinking: explicit_reasoning.or(tag_thinking),
                    });
                }
            }
        }
        Err("OpenAI-compatible endpoint returned an empty response".to_string())
    }

    #[allow(clippy::too_many_arguments)]
    async fn call_gemini(
        &self,
        model: &str,
        base_url: &str,
        api_key: &str,
        temperature: f64,
        mode: ThinkingMode,
        system_prompt: &str,
        messages: &[LlmMessage],
    ) -> Result<LlmResponse, String> {
        if api_key.is_empty() {
            return Err("APIキーが未設定です（Google Gemini）".to_string());
        }
        let root = if base_url.is_empty() {
            "https://generativelanguage.googleapis.com"
        } else {
            base_url.trim_end_matches('/')
        };
        let encoded_model = urlencoding::encode(model);
        let url = format!("{root}/v1beta/models/{encoded_model}:generateContent");

        let contents: Vec<Value> = messages
            .iter()
            .map(|m| {
                json!({
                    "role": if m.role == "assistant" { "model" } else { "user" },
                    "parts": [{"text": m.content}],
                })
            })
            .collect();

        let gen_cfg = match mode {
            ThinkingMode::Fast => json!({
                "temperature": temperature,
                "maxOutputTokens": 2048,
            }),
            ThinkingMode::Balanced => json!({
                "temperature": temperature,
                "maxOutputTokens": 3072,
            }),
            ThinkingMode::Deep => json!({
                "temperature": temperature,
                "maxOutputTokens": 8192,
                "thinkingConfig": {
                    "thinkingBudget": 4096,
                    "includeThoughts": true,
                },
            }),
        };

        let mut payload = json!({
            "system_instruction": {"parts": [{"text": system_prompt}]},
            "contents": contents,
            "generationConfig": gen_cfg,
        });

        let url_ref = &url;
        let send_once = |body: Value| async move {
            let client = self.client_for_url(url_ref, false);
            let res = client
                .post(url_ref)
                .header("x-goog-api-key", api_key)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&body)
                .send()
                .await;
            self.parse_json_response(res).await
        };

        let data = loop {
            match send_once(payload.clone()).await {
                Ok(d) => break d,
                Err(err) => {
                    let err_low = err.to_ascii_lowercase();
                    if !err_low.contains("400") {
                        return Err(err);
                    }
                    let mut changed = false;
                    if let Some(gc) = payload
                        .get_mut("generationConfig")
                        .and_then(|v| v.as_object_mut())
                    {
                        if let Some(tc) = gc.get_mut("thinkingConfig").and_then(|v| v.as_object_mut())
                        {
                            if tc.remove("includeThoughts").is_some() {
                                changed = true;
                            }
                        }
                        if !changed && gc.remove("thinkingConfig").is_some() {
                            changed = true;
                        }
                    }
                    if !changed {
                        return Err(err);
                    }
                }
            }
        };

        if let Some(parts) = data
            .get("candidates")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(|p| p.as_array())
        {
            let mut text_parts = String::new();
            let mut thought_parts = String::new();
            for p in parts {
                let is_thought = p.get("thought").and_then(|v| v.as_bool()).unwrap_or(false);
                if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                    if is_thought {
                        thought_parts.push_str(t);
                    } else {
                        text_parts.push_str(t);
                    }
                }
            }
            let trimmed = text_parts.trim();
            if !trimmed.is_empty() {
                let thinking = {
                    let th = thought_parts.trim();
                    (!th.is_empty()).then(|| th.to_string())
                };
                return Ok(LlmResponse {
                    text: trimmed.to_string(),
                    thinking,
                });
            }
        }
        Err("Gemini API returned an empty response".to_string())
    }

    pub async fn call_anthropic(
        &self,
        model: &str,
        base_url: &str,
        api_key: &str,
        temperature: f64,
        system_prompt: &str,
        messages: &[LlmMessage],
    ) -> Result<String, String> {
        let mut step_done = false;
        let mut done_ms = None;
        let resp = self
            .call_anthropic_with_mode(
                model,
                base_url,
                api_key,
                temperature,
                ThinkingMode::Balanced,
                system_prompt,
                messages,
                None,
                &mut step_done,
                Instant::now(),
                &mut done_ms,
            )
            .await?;
        Ok(resp.text)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn call_anthropic_with_mode(
        &self,
        model: &str,
        base_url: &str,
        api_key: &str,
        temperature: f64,
        mode: ThinkingMode,
        system_prompt: &str,
        messages: &[LlmMessage],
        event_tx: Option<&mpsc::Sender<AssistantStreamEvent>>,
        thinking_step_done: &mut bool,
        thinking_started_at: Instant,
        thinking_done_ms: &mut Option<i64>,
    ) -> Result<LlmResponse, String> {
        if api_key.is_empty() {
            return Err("APIキーが未設定です（Anthropic Claude）".to_string());
        }
        let root = if base_url.is_empty() {
            "https://api.anthropic.com"
        } else {
            base_url.trim_end_matches('/')
        };
        let url = if root.ends_with("/v1/messages") {
            root.to_string()
        } else {
            format!("{root}/v1/messages")
        };

        let msg_vals: Vec<Value> = messages
            .iter()
            .map(|m| json!({"role": m.role, "content": m.content}))
            .collect();

        let (max_tokens, enable_thinking) = match mode {
            ThinkingMode::Fast => (2048_i64, false),
            ThinkingMode::Balanced => (3072_i64, false),
            ThinkingMode::Deep => (12000_i64, true),
        };
        // Anthropic Extended Thinking strictly requires omitting `temperature`
        let omit_temp = enable_thinking || should_omit_anthropic_temperature(model);
        let mut payload = json!({
            "model": model,
            "max_tokens": max_tokens,
            "stream": true,
            "system": system_prompt,
            "messages": msg_vals,
        });
        if enable_thinking {
            if let Some(obj) = payload.as_object_mut() {
                obj.insert(
                    "thinking".to_string(),
                    json!({
                        "type": "enabled",
                        "budget_tokens": 6000,
                    }),
                );
            }
        }
        if !omit_temp {
            if let Some(obj) = payload.as_object_mut() {
                obj.insert(
                    "temperature".to_string(),
                    json!(temperature.clamp(0.0, 1.0)),
                );
            }
        }

        let mut current = payload;
        loop {
            let client = self.client_for_url(&url, false);
            let resp = client
                .post(&url)
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .header(reqwest::header::ACCEPT, "application/json, text/event-stream")
                .json(&current)
                .send()
                .await
                .map_err(|e| e.to_string())?;

            let status = resp.status();
            if !status.is_success() {
                let raw = read_error_body_snippet(resp).await;
                let err = extract_http_error_detail(
                    status.as_u16(),
                    status.canonical_reason().unwrap_or("Error"),
                    &raw,
                );
                let err_low = err.to_ascii_lowercase();

                if status.as_u16() == 400 {
                    let mut retried = false;
                    if let Some(obj) = current.as_object_mut() {
                        if obj.remove("thinking").is_some() {
                            obj.insert("max_tokens".to_string(), json!(4096));
                            retried = true;
                        } else if err_low.contains("temperature")
                            && obj.remove("temperature").is_some()
                        {
                            retried = true;
                        }
                    }
                    if retried {
                        continue;
                    }
                }
                if api_key.starts_with("sk-ant-oat") && status.as_u16() == 401 {
                    return Err(
                        "HTTP 401: `sk-ant-oat...` は OAuth トークンのため Anthropic API キー（`sk-ant-api03-...`）が必要です"
                            .to_string(),
                    );
                }
                return Err(err);
            }

            let ctype = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();

            if ctype.contains("text/event-stream") {
                let res = parse_anthropic_sse_response_stream(
                    resp,
                    event_tx,
                    thinking_step_done,
                    thinking_started_at,
                    thinking_done_ms,
                )
                .await?;
                let trimmed = res.text.trim().to_string();
                if !trimmed.is_empty() {
                    return Ok(LlmResponse {
                        text: trimmed,
                        thinking: res.thinking,
                    });
                }
                return Err("Anthropic API returned an empty stream response".to_string());
            }

            let body_txt = read_response_text_limited(resp, MAX_LLM_JSON_BODY_BYTES).await?;
            let data: Value = serde_json::from_str(&body_txt)
                .map_err(|e| format!("Invalid Anthropic JSON response: {e}"))?;
            if let Some(blocks) = data.get("content").and_then(|v| v.as_array()) {
                let mut joined_text = String::new();
                let mut joined_thinking = String::new();
                for b in blocks {
                    match b.get("type").and_then(|t| t.as_str()) {
                        Some("text") => {
                            if let Some(t) = b.get("text").and_then(|v| v.as_str()) {
                                joined_text.push_str(t);
                            }
                        }
                        Some("thinking") => {
                            if let Some(t) = b.get("thinking").and_then(|v| v.as_str()) {
                                joined_thinking.push_str(t);
                            }
                        }
                        _ => {}
                    }
                }
                let trimmed = joined_text.trim();
                if !trimmed.is_empty() {
                    let thinking = {
                        let th = joined_thinking.trim();
                        (!th.is_empty()).then(|| th.to_string())
                    };
                    return Ok(LlmResponse {
                        text: trimmed.to_string(),
                        thinking,
                    });
                }
            }
            return Err("Anthropic API returned an empty response".to_string());
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn call_live_provider(
        &self,
        provider: AssistantProvider,
        model: &str,
        base_url: &str,
        api_key: &str,
        temperature: f64,
        mode: ThinkingMode,
        bundle: &LegalContextBundle,
        action: AssistantAction,
        question: &str,
        history: &[AssistantHistoryMessage],
        enrichment: Option<&DeepSearchEnrichment>,
        event_tx: Option<&mpsc::Sender<AssistantStreamEvent>>,
        thinking_step_done: &mut bool,
        thinking_started_at: Instant,
        thinking_done_ms: &mut Option<i64>,
    ) -> Result<(LlmResponse, bool), String> {
        let (system_prompt, messages) =
            build_llm_prompts_with_mode(bundle, action, question, history, mode, enrichment);
        match provider {
            AssistantProvider::Ollama => {
                let r = self
                    .call_ollama(model, base_url, temperature, mode, &system_prompt, &messages)
                    .await?;
                Ok((r, false))
            }
            AssistantProvider::OpenaiCompat => {
                let r = self
                    .call_openai_compat(
                        model,
                        base_url,
                        api_key,
                        temperature,
                        mode,
                        &system_prompt,
                        &messages,
                    )
                    .await?;
                Ok((r, false))
            }
            AssistantProvider::Gemini => {
                let r = self
                    .call_gemini(
                        model,
                        base_url,
                        api_key,
                        temperature,
                        mode,
                        &system_prompt,
                        &messages,
                    )
                    .await?;
                Ok((r, false))
            }
            AssistantProvider::Anthropic => {
                let before_done = *thinking_step_done;
                let r = self
                    .call_anthropic_with_mode(
                        model,
                        base_url,
                        api_key,
                        temperature,
                        mode,
                        &system_prompt,
                        &messages,
                        event_tx,
                        thinking_step_done,
                        thinking_started_at,
                        thinking_done_ms,
                    )
                    .await?;
                let streamed_live = event_tx.is_some() && (*thinking_step_done || !before_done);
                Ok((r, streamed_live))
            }
            AssistantProvider::Local => Err("Local provider should not use live call".to_string()),
        }
    }

    // ------------------------------------------------------------------
    // Local Synthesis Dispatch & Unified Chat / SSE Streaming Engine
    // ------------------------------------------------------------------

    pub async fn run_local_synthesis(
        &self,
        bundle: &LegalContextBundle,
        action: AssistantAction,
        question: &str,
        searcher: &dyn CorpusSearcher,
    ) -> (String, Vec<AssistantCitation>) {
        match bundle.target_kind {
            ContextTargetKind::Corpus => synthesize_corpus_custom(question, searcher).await,
            ContextTargetKind::Case => match action {
                AssistantAction::CaseSummary => {
                    (synthesize_case_summary(bundle), bundle.citations.clone())
                }
                AssistantAction::Explain => {
                    (synthesize_case_explain(bundle), bundle.citations.clone())
                }
                AssistantAction::AmendmentImpact => (
                    synthesize_case_amendment_impact(bundle),
                    bundle.citations.clone(),
                ),
                AssistantAction::TranslateEn => {
                    (synthesize_case_translate_en(bundle), bundle.citations.clone())
                }
                AssistantAction::Custom => synthesize_case_custom(bundle, question, searcher).await,
            },
            ContextTargetKind::Article => match action {
                AssistantAction::Explain => {
                    (synthesize_article_explain(bundle), bundle.citations.clone())
                }
                AssistantAction::AmendmentImpact => (
                    synthesize_article_amendment_impact(bundle),
                    bundle.citations.clone(),
                ),
                AssistantAction::CaseSummary => (
                    synthesize_article_case_summary(bundle),
                    bundle.citations.clone(),
                ),
                AssistantAction::TranslateEn => (
                    synthesize_article_translate_en(bundle),
                    bundle.citations.clone(),
                ),
                AssistantAction::Custom => {
                    synthesize_article_custom(bundle, question, searcher).await
                }
            },
        }
    }

    pub fn context_prompt_from_bundle(
        &self,
        bundle: &LegalContextBundle,
    ) -> AssistantContextPromptResponse {
        AssistantContextPromptResponse {
            title: bundle.title.clone(),
            char_count: bundle.prompt_text.chars().count() as i64,
            prompt_text: bundle.prompt_text.clone(),
            citations: bundle.citations.clone(),
        }
    }

    fn resolve_thinking_mode(&self, req: &AssistantChatRequest) -> ThinkingMode {
        if let Some(raw) = req.thinking_mode.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            ThinkingMode::from_str_lossy(raw)
        } else {
            self.state.read().thinking_mode
        }
    }

    /// Stream UTF-8 text in clean char-boundary chunks so the UI renders progressive updates.
    async fn emit_chunks(
        tx: &mpsc::Sender<AssistantStreamEvent>,
        text: &str,
        chars_per_chunk: usize,
        is_thinking: bool,
    ) {
        if text.is_empty() {
            return;
        }
        let mut chunk_start = 0usize;
        let mut count = 0usize;
        for (idx, _) in text.char_indices() {
            if count >= chars_per_chunk {
                let slice = text[chunk_start..idx].to_string();
                let evt = if is_thinking {
                    AssistantStreamEvent::ThinkingDelta { delta: slice }
                } else {
                    AssistantStreamEvent::TextDelta { delta: slice }
                };
                if tx.send(evt).await.is_err() {
                    return;
                }
                tokio::task::yield_now().await;
                chunk_start = idx;
                count = 0;
            }
            count += 1;
        }
        if chunk_start < text.len() {
            let slice = text[chunk_start..].to_string();
            let evt = if is_thinking {
                AssistantStreamEvent::ThinkingDelta { delta: slice }
            } else {
                AssistantStreamEvent::TextDelta { delta: slice }
            };
            let _ = tx.send(evt).await;
        }
    }

    fn context_step_done_detail(bundle: &LegalContextBundle) -> String {
        match bundle.target_kind {
            ContextTargetKind::Article => {
                let junyo_cnt = bundle.junyo.as_ref().map(|j| j.count).unwrap_or(0);
                format!(
                    "完了（定義 {}語・参照 {}件・準用 {}件）",
                    bundle.definitions.len(),
                    bundle.outgoing_refs.len(),
                    junyo_cnt
                )
            }
            ContextTargetKind::Case => {
                let cited_cnt = bundle
                    .case_detail
                    .as_ref()
                    .map(|d| d.cited_statutes.len())
                    .unwrap_or(0);
                format!(
                    "完了（引用条文 {}件・判決後改正 {}件）",
                    cited_cnt,
                    bundle.amended_statutes.len()
                )
            }
            ContextTargetKind::Corpus => "完了（横断検索クエリ解析済）".to_string(),
        }
    }

    /// Unified core chat executor shared by synchronous `chat*` and SSE `chat_stream*`.
    #[allow(clippy::too_many_arguments)]
    async fn execute_chat_with_bundle(
        &self,
        bundle: &LegalContextBundle,
        req: &AssistantChatRequest,
        searcher: &dyn CorpusSearcher,
        pool: Option<&PgPool>,
        user_id: Option<&str>,
        pre_steps: Vec<ThinkingStep>,
        event_tx: Option<&mpsc::Sender<AssistantStreamEvent>>,
        started_at: Instant,
    ) -> AssistantChatResponse {
        let mode = self.resolve_thinking_mode(req);
        let (provider, model, base_url, temperature) = {
            let g = self.state.read();
            (g.provider, g.model.clone(), g.base_url.clone(), g.temperature)
        };

        let mut thinking_steps = pre_steps;

        // If called directly with a pre-built bundle (no pre_steps), record/emit context step cleanly
        if thinking_steps.is_empty() {
            let ctx_step = ThinkingStep {
                phase: "context".to_string(),
                label: "条文・定義・準用を展開".to_string(),
                detail: Some(Self::context_step_done_detail(bundle)),
                status: "done".to_string(),
                duration_ms: Some(0),
            };
            if let Some(tx) = event_tx {
                let _ = tx.send(AssistantStreamEvent::Step(ctx_step.clone())).await;
            }
            thinking_steps.push(ctx_step);
        }

        // Phase 2: Search (Deep mode runs multi-query PGroonga across articles & cases)
        let search_t0 = Instant::now();
        if let Some(tx) = event_tx {
            let _ = tx
                .send(AssistantStreamEvent::Step(ThinkingStep {
                    phase: "search".to_string(),
                    label: "PGroonga で関連条文・判例を検索中…".to_string(),
                    detail: Some(format!("モード: {}", mode.as_str())),
                    status: "running".to_string(),
                    duration_ms: None,
                }))
                .await;
        }
        let deep_enrichment = if mode == ThinkingMode::Deep {
            Some(run_deep_corpus_search(bundle, &req.question, searcher).await)
        } else {
            None
        };
        let search_ms = search_t0.elapsed().as_millis() as i64;
        let search_detail = if let Some(ref enr) = deep_enrichment {
            format!(
                "完了（関連条文 {}件・関連判例 {}件・他法令参照 {}件）",
                enr.article_hits.len(),
                bundle.top_cases.len().max(enr.case_hits.len()),
                bundle.cross_exact_total
            )
        } else {
            format!(
                "完了（関連判例 {}件・他法令参照 {}件）",
                bundle.top_cases.len(),
                bundle.cross_exact_total
            )
        };
        let search_done_step = ThinkingStep {
            phase: "search".to_string(),
            label: "PGroonga で関連条文・判例を検索".to_string(),
            detail: Some(search_detail),
            status: "done".to_string(),
            duration_ms: Some(search_ms),
        };
        if let Some(tx) = event_tx {
            let _ = tx
                .send(AssistantStreamEvent::Step(search_done_step.clone()))
                .await;
        }
        thinking_steps.push(search_done_step);

        // Session resolution + persist user message (if PostgreSQL pool is available)
        let mut active_session_id: Option<String> = None;
        let mut effective_history: Vec<AssistantHistoryMessage> = req.history.clone();

        if let Some(pg) = pool {
            let requested_sid = req
                .session_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let resolved_sid = if let Some(sid) = requested_sid {
                if persistence::session_exists_for_user(pg, sid, user_id)
                    .await
                    .unwrap_or(false)
                {
                    if effective_history.is_empty() {
                        effective_history = persistence::load_recent_history(pg, sid, 8).await;
                    }
                    Some(sid.to_string())
                } else {
                    None
                }
            } else {
                None
            };

            let sid_final = match resolved_sid {
                Some(s) => Some(s),
                None => {
                    let title = persistence::generate_session_title(
                        &bundle.title,
                        req.action,
                        &req.question,
                    );
                    let target_kind_str = match req.target_kind {
                        TargetKind::Case => "case",
                        TargetKind::Article => "article",
                    };
                    match persistence::create_session(
                        pg,
                        user_id,
                        req.project_id.as_deref(),
                        &title,
                        target_kind_str,
                        req.law_path.as_deref(),
                        req.file.as_deref(),
                        req.case_id.as_deref(),
                    )
                    .await
                    {
                        Ok(created) => Some(created.id),
                        Err(err) => {
                            tracing::warn!(error = %err, "Failed to auto-create AI chat session");
                            None
                        }
                    }
                }
            };

            if let Some(ref sid) = sid_final {
                let user_msg_content = if !req.question.trim().is_empty() {
                    req.question.trim().to_string()
                } else {
                    format!(
                        "{} — {}",
                        bundle.title,
                        persistence::action_label_ja(req.action)
                    )
                };
                let _ = persistence::append_chat_message(
                    pg,
                    &NewChatMessage {
                        session_id: sid,
                        role: "user",
                        action: Some(req.action.as_str()),
                        content: &user_msg_content,
                        thinking_text: None,
                        thinking_steps: &[],
                        citations: &[],
                        provider_used: None,
                        model_used: None,
                        fallback_notice: None,
                        latency_ms: 0,
                    },
                )
                .await;
            }
            active_session_id = sid_final;
        }

        // Phase 3 & 4: Thinking + Generation
        let mut provider_used = provider.as_str().to_string();
        let mut model_used = model.clone();
        let mut fallback_notice: Option<String> = None;
        let mut citations = bundle.citations.clone();
        if let Some(ref enr) = deep_enrichment {
            citations.extend(enr.extra_citations.clone());
        }
        let max_cites = if mode == ThinkingMode::Deep { 24 } else { 18 };
        let thinking_text: Option<String>;

        let thinking_t0 = Instant::now();
        let thinking_running_label = if mode == ThinkingMode::Deep {
            "じっくり思考中…"
        } else if provider != AssistantProvider::Local {
            "プロバイダへ接続・推論中…"
        } else {
            "法的論点を整理中…"
        };
        if let Some(tx) = event_tx {
            let _ = tx
                .send(AssistantStreamEvent::Step(ThinkingStep {
                    phase: "thinking".to_string(),
                    label: thinking_running_label.to_string(),
                    detail: Some(format!("{} / {}", provider.as_str(), mode.as_str())),
                    status: "running".to_string(),
                    duration_ms: None,
                }))
                .await;
        }

        let mut thinking_step_done_live = false;
        let mut thinking_done_ms_live: Option<i64> = None;
        let mut streamed_live_text = false;
        let mut gen_t0 = Instant::now();

        let answer_md = if provider == AssistantProvider::Local {
            let local_trace = build_local_reasoning_trace(
                bundle,
                req.action,
                &req.question,
                mode,
                deep_enrichment.as_ref(),
            );
            if let (Some(tx), Some(ref trace)) = (event_tx, &local_trace) {
                Self::emit_chunks(tx, trace, 96, true).await;
            }
            thinking_text = local_trace;
            let th_ms = thinking_t0.elapsed().as_millis() as i64;
            let th_done = ThinkingStep {
                phase: "thinking".to_string(),
                label: "思考完了".to_string(),
                detail: Some(match mode {
                    ThinkingMode::Deep => "4段階の構造的リーガル推論を完了".to_string(),
                    ThinkingMode::Balanced => "根拠資料の照合を完了".to_string(),
                    ThinkingMode::Fast => "高速モードでスキップ".to_string(),
                }),
                status: "done".to_string(),
                duration_ms: Some(th_ms),
            };
            if let Some(tx) = event_tx {
                let _ = tx.send(AssistantStreamEvent::Step(th_done.clone())).await;
            }
            thinking_steps.push(th_done);

            gen_t0 = Instant::now();
            if let Some(tx) = event_tx {
                let _ = tx
                    .send(AssistantStreamEvent::Step(ThinkingStep {
                        phase: "generate".to_string(),
                        label: "回答を生成中…".to_string(),
                        detail: None,
                        status: "running".to_string(),
                        duration_ms: None,
                    }))
                    .await;
            }
            let (mut md, mut cites) = self
                .run_local_synthesis(bundle, req.action, &req.question, searcher)
                .await;
            if mode == ThinkingMode::Deep {
                md = append_deep_local_synthesis(md, bundle, deep_enrichment.as_ref());
                if let Some(ref enr) = deep_enrichment {
                    cites.extend(enr.extra_citations.clone());
                }
            }
            citations = dedupe_citations(cites, max_cites);
            provider_used = "local".to_string();
            model_used = DEFAULT_LOCAL_MODEL.to_string();
            md
        } else {
            let api_key = self.api_key_for_endpoint(provider, &base_url);
            match self
                .call_live_provider(
                    provider,
                    &model,
                    &base_url,
                    &api_key,
                    temperature,
                    mode,
                    bundle,
                    req.action,
                    &req.question,
                    &effective_history,
                    deep_enrichment.as_ref(),
                    event_tx,
                    &mut thinking_step_done_live,
                    thinking_t0,
                    &mut thinking_done_ms_live,
                )
                .await
            {
                Ok((live_resp, did_stream)) => {
                    streamed_live_text = did_stream;
                    thinking_text = live_resp.thinking;
                    if !thinking_step_done_live {
                        if let (Some(tx), Some(ref th)) = (event_tx, &thinking_text) {
                            Self::emit_chunks(tx, th, 96, true).await;
                        }
                        let th_ms = thinking_t0.elapsed().as_millis() as i64;
                        let th_done = ThinkingStep {
                            phase: "thinking".to_string(),
                            label: "思考完了".to_string(),
                            detail: Some(format!("{} ({})", provider.as_str(), model)),
                            status: "done".to_string(),
                            duration_ms: Some(th_ms),
                        };
                        if let Some(tx) = event_tx {
                            let _ = tx.send(AssistantStreamEvent::Step(th_done.clone())).await;
                        }
                        thinking_steps.push(th_done);
                        gen_t0 = Instant::now();
                        if let Some(tx) = event_tx {
                            let _ = tx
                                .send(AssistantStreamEvent::Step(ThinkingStep {
                                    phase: "generate".to_string(),
                                    label: "回答を生成中…".to_string(),
                                    detail: None,
                                    status: "running".to_string(),
                                    duration_ms: None,
                                }))
                                .await;
                        }
                    } else {
                        thinking_steps.push(ThinkingStep {
                            phase: "thinking".to_string(),
                            label: "思考完了".to_string(),
                            detail: Some(format!("{} ({})", provider.as_str(), model)),
                            status: "done".to_string(),
                            duration_ms: thinking_done_ms_live,
                        });
                    }
                    citations = dedupe_citations(citations, max_cites);
                    live_resp.text
                }
                Err(err_msg) => {
                    let reason = sanitize_error_reason(&err_msg, &[api_key.as_str()]);
                    let p_label = provider_label(provider);
                    fallback_notice = Some(format!(
                        "{p_label} (`{model}`) への接続に失敗したため、ローカル RAG エンジンに自動フォールバックしました（理由: {reason}）。"
                    ));
                    let local_trace = build_local_reasoning_trace(
                        bundle,
                        req.action,
                        &req.question,
                        mode,
                        deep_enrichment.as_ref(),
                    );
                    if let (Some(tx), Some(ref trace)) = (event_tx, &local_trace) {
                        Self::emit_chunks(tx, trace, 96, true).await;
                    }
                    thinking_text = local_trace;
                    if !thinking_step_done_live {
                        let th_ms = thinking_t0.elapsed().as_millis() as i64;
                        let th_done = ThinkingStep {
                            phase: "thinking".to_string(),
                            label: "思考完了（ローカルRAGへ切替）".to_string(),
                            detail: Some(reason),
                            status: "done".to_string(),
                            duration_ms: Some(th_ms),
                        };
                        if let Some(tx) = event_tx {
                            let _ = tx.send(AssistantStreamEvent::Step(th_done.clone())).await;
                        }
                        thinking_steps.push(th_done);
                    }
                    gen_t0 = Instant::now();
                    if let Some(tx) = event_tx {
                        let _ = tx
                            .send(AssistantStreamEvent::Step(ThinkingStep {
                                phase: "generate".to_string(),
                                label: "回答を生成中…".to_string(),
                                detail: None,
                                status: "running".to_string(),
                                duration_ms: None,
                            }))
                            .await;
                    }
                    let (mut md, mut cites) = self
                        .run_local_synthesis(bundle, req.action, &req.question, searcher)
                        .await;
                    if mode == ThinkingMode::Deep {
                        md = append_deep_local_synthesis(md, bundle, deep_enrichment.as_ref());
                        if let Some(ref enr) = deep_enrichment {
                            cites.extend(enr.extra_citations.clone());
                        }
                    }
                    citations = dedupe_citations(cites, max_cites);
                    provider_used = "local".to_string();
                    model_used = DEFAULT_LOCAL_MODEL.to_string();
                    md
                }
            }
        };

        // Stream answer chunks if not already streamed token-by-token by live SSE
        if let Some(tx) = event_tx {
            if !streamed_live_text {
                Self::emit_chunks(tx, &answer_md, 64, false).await;
            }
        }
        let gen_ms = gen_t0.elapsed().as_millis() as i64;
        let gen_done = ThinkingStep {
            phase: "generate".to_string(),
            label: "回答を生成".to_string(),
            detail: Some(format!("完了（{}文字）", answer_md.chars().count())),
            status: "done".to_string(),
            duration_ms: Some(gen_ms),
        };
        if let Some(tx) = event_tx {
            let _ = tx.send(AssistantStreamEvent::Step(gen_done.clone())).await;
        }
        thinking_steps.push(gen_done);

        let latency_ms = started_at.elapsed().as_millis() as i64;

        // Persist assistant message into `ai_chat_messages` if PostgreSQL pool is available
        let mut assistant_message_id: Option<String> = None;
        if let (Some(pg), Some(ref sid)) = (pool, &active_session_id) {
            match persistence::append_chat_message(
                pg,
                &NewChatMessage {
                    session_id: sid,
                    role: "assistant",
                    action: Some(req.action.as_str()),
                    content: &answer_md,
                    thinking_text: thinking_text.as_deref(),
                    thinking_steps: &thinking_steps,
                    citations: &citations,
                    provider_used: Some(&provider_used),
                    model_used: Some(&model_used),
                    fallback_notice: fallback_notice.as_deref(),
                    latency_ms,
                },
            )
            .await
            {
                Ok(mid) => assistant_message_id = Some(mid),
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to persist assistant chat message");
                }
            }
        }

        AssistantChatResponse {
            answer_markdown: answer_md,
            provider_used,
            model_used,
            action: req.action.as_str().to_string(),
            context_title: bundle.title.clone(),
            context_badges: bundle.badges.clone(),
            citations,
            fallback_notice,
            latency_ms,
            session_id: active_session_id,
            message_id: assistant_message_id,
            thinking_text,
            thinking_steps,
        }
    }

    pub async fn chat_with_bundle(
        &self,
        bundle: &LegalContextBundle,
        req: &AssistantChatRequest,
        searcher: &dyn CorpusSearcher,
    ) -> AssistantChatResponse {
        self.execute_chat_with_bundle(
            bundle,
            req,
            searcher,
            None,
            None,
            Vec::new(),
            None,
            Instant::now(),
        )
        .await
    }

    /// Stream real-time SSE events (`Step` -> `ThinkingDelta` -> `TextDelta` -> `Done`)
    /// from an already-assembled `LegalContextBundle` (also ideal for unit/mock tests).
    pub fn chat_stream_with_bundle(
        self: Arc<Self>,
        bundle: LegalContextBundle,
        req: AssistantChatRequest,
        searcher: Arc<dyn CorpusSearcher>,
        pool: Option<PgPool>,
        user_id: Option<String>,
    ) -> AssistantEventStream {
        let (tx, rx) = mpsc::channel(128);
        let task = tokio::spawn(async move {
            let started_at = Instant::now();
            let resp = self
                .execute_chat_with_bundle(
                    &bundle,
                    &req,
                    searcher.as_ref(),
                    pool.as_ref(),
                    user_id.as_deref(),
                    Vec::new(),
                    Some(&tx),
                    started_at,
                )
                .await;
            let _ = tx.send(AssistantStreamEvent::Done(resp)).await;
        });
        AssistantEventStream::new(rx, task)
    }

    // ------------------------------------------------------------------
    // Full Live Server Entrypoints (PostgreSQL + Git + Parser + Comparative)
    // ------------------------------------------------------------------

    /// Assemble a grounded `LegalContextBundle` for an article from live services.
    pub async fn build_article_bundle(
        &self,
        deps: &LiveAssistantDeps<'_>,
        law_path: &str,
        file_name: &str,
        as_of_date: Option<&str>,
    ) -> AppResult<LegalContextBundle> {
        deps.catalog.ensure_loaded();
        let (norm_law, law_dir) = validate_law_path(law_path, deps.catalog.repo_dir(), false)?;
        let (norm_file, file_path) = validate_article_file(&law_dir, file_name, false)?;
        let norm_date = match as_of_date.map(str::trim).filter(|s| !s.is_empty()) {
            Some(d) => Some(validate_iso_date(d, "as_of_date")?),
            None => None,
        };

        let git = deps.catalog.git().clone();
        let hist_paths = deps.catalog.get_historical_paths(&norm_law);

        // 1. Read raw markdown (honoring `as_of_date` time-travel if provided)
        let (raw_markdown, resolved_in_force_date) = if let Some(ref target_date) = norm_date {
            if let Ok(Some(res)) = git
                .resolve_file_at_date_async(
                    norm_law.clone(),
                    norm_file.clone(),
                    target_date.clone(),
                    hist_paths.clone(),
                )
                .await
            {
                (res.content, res.in_force_date)
            } else if let Ok(Some(fb)) = git
                .resolve_file_at_date_with_fallback_async(
                    norm_law.clone(),
                    norm_file.clone(),
                    target_date.clone(),
                    hist_paths.clone(),
                    false,
                    Some(file_path.clone()),
                )
                .await
            {
                (fb.content, fb.status.resolved_in_force_date)
            } else {
                return Err(AppError::NotFound(format!(
                    "Article not found in force on {target_date}: {norm_law}/{norm_file}"
                )));
            }
        } else {
            if !file_path.is_file() {
                return Err(AppError::NotFound(format!(
                    "Article not found: {norm_law}/{norm_file}"
                )));
            }
            let content = tokio::fs::read_to_string(&file_path)
                .await
                .map_err(|e| AppError::Internal(format!("Failed to read article: {e}")))?;
            (content, None)
        };

        let law_summary = deps.catalog.get_law(&norm_law).unwrap_or_else(|| {
            let first_seg = norm_law.split('/').next().unwrap_or("other");
            LawSummary {
                law_path: norm_law.clone(),
                kind: first_seg.to_string(),
                kind_label: kind_label(first_seg).to_string(),
                title: norm_law.clone(),
                ..Default::default()
            }
        });

        // 2. Parse definitions/aliases, article AST, same-law incoming refs, junyo expansions
        let (defs_raw, aliases) = if law_dir.is_dir() {
            extract_law_definitions_and_aliases(&law_dir, &norm_law, Some(deps.parser_catalog))
        } else {
            (Vec::new(), HashMap::new())
        };
        let parsed = parse_article(
            &raw_markdown,
            &norm_law,
            &norm_file,
            deps.parser_catalog,
            &defs_raw,
            &aliases,
        );
        let article_num = if !parsed.article_num.is_empty() {
            parsed.article_num.clone()
        } else {
            file_stem(&norm_file)
        };

        let same_law_incoming: Vec<IncomingReference> = if law_dir.is_dir() {
            find_incoming_references(
                &law_dir,
                &norm_law,
                &law_summary.title,
                &norm_file,
                &article_num,
                deps.parser_catalog,
                &aliases,
            )
            .into_iter()
            .map(|mut inc| {
                if inc
                    .source_kind_label
                    .as_deref()
                    .map(str::is_empty)
                    .unwrap_or(true)
                {
                    inc.source_kind_label = Some(law_summary.kind_label.clone());
                }
                if inc.snippet.contains("準用") {
                    inc.is_junyo = true;
                }
                inc
            })
            .collect()
        } else {
            Vec::new()
        };

        let junyo_resp = {
            let catalog_ref = deps.catalog;
            let parser_cat = deps.parser_catalog;
            let git_ref = git.as_ref();
            let date_ref = norm_date.as_deref();
            analyze_article_junyo(
                &raw_markdown,
                &norm_law,
                &norm_file,
                parser_cat,
                Some(&aliases),
                date_ref,
                |t_law, t_file| {
                    if let Some(d) = date_ref {
                        let t_hist = catalog_ref.get_historical_paths(t_law);
                        let t_title = catalog_ref
                            .get_law(t_law)
                            .map(|l| l.title)
                            .unwrap_or_else(|| t_law.to_string());
                        if let Some(res) = git_ref.resolve_file_at_date(t_law, t_file, d, &t_hist) {
                            return Some((res.content, t_title));
                        }
                    }
                    load_target_from_catalog(parser_cat, t_law, t_file)
                },
            )
        };

        // 3. Mishiko pending amendment, diff & junyo-target mishiko map
        let mishiko_idx = deps.catalog.get_mishiko_index();
        let m_entry = mishiko_idx.by_law.get(&norm_law);
        let m_change_raw = m_entry.and_then(|e| e.files.get(&norm_file));
        let law_mishiko_count = m_entry.map(|e| e.files.len()).unwrap_or(0);
        let law_mishiko_next_date = m_entry.and_then(|e| {
            let mut dates: Vec<&str> = e
                .files
                .values()
                .filter_map(|c| c.in_force_date.as_deref())
                .filter(|s| !s.is_empty())
                .collect();
            dates.sort();
            dates.first().map(|s| (*s).to_string())
        });

        let mishiko_change = m_change_raw.map(|mc| MishikoChangeInfo {
            status: mc.status.clone(),
            in_force_date: mc.in_force_date.clone(),
            promulgated_date: mc.promulgated_date.clone(),
            date_note: mc.date_note.clone(),
            amending_law: mc.amending_law.clone(),
            commit_sha: mc.commit_sha.clone(),
        });

        let mishiko_diff = if let Some(mc) = m_change_raw {
            let main_head = git.get_head_sha("main");
            let main_txt = if file_path.is_file() {
                std::fs::read_to_string(&file_path).unwrap_or_default()
            } else {
                git.read_file_at_ref(&git.get_main_ref(), &mc.repo_rel_path)
                    .unwrap_or_default()
            };
            let mishiko_txt = if mc.status != "D" {
                git.get_mishiko_ref()
                    .and_then(|mref| git.read_file_at_ref(&mref, &mc.repo_rel_path))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let to_label = match mc.in_force_date.as_deref() {
                Some(d) if !d.is_empty() => format!("施行予定 ({d})"),
                _ => "施行予定 (mishiko)".to_string(),
            };
            Some(compute_article_diff(
                &norm_law,
                &norm_file,
                &main_txt,
                &mishiko_txt,
                "現行 (main)",
                &to_label,
                main_head,
                mc.commit_sha.clone().or_else(|| git.get_head_sha("mishiko")),
            ))
        } else {
            None
        };

        let mut junyo_target_mishiko: HashMap<(String, String), Option<String>> = HashMap::new();
        for exp in &junyo_resp.expansions {
            if let Some(t_m) = mishiko_idx.by_law.get(&exp.target_law) {
                if let Some(t_chg) = t_m.files.get(&exp.target_file) {
                    junyo_target_mishiko.insert(
                        (exp.target_law.clone(), exp.target_file.clone()),
                        t_chg.in_force_date.clone(),
                    );
                }
            }
        }

        // 4. Concurrently fetch PostgreSQL cross-law refs, cases, diagnostics & Git history
        let crossref_fut = async {
            if let Some(pool) = deps.pool {
                lawide_db::crossref::get_cross_law_incoming(pool, &norm_law, &norm_file, 12)
                    .await
                    .unwrap_or_default()
            } else {
                (Vec::new(), 0, 0)
            }
        };
        let cases_fut = async {
            if let Some(pool) = deps.pool {
                lawide_db::caselaw::get_article_cases(
                    pool,
                    &norm_law,
                    &norm_file,
                    Some(&article_num),
                    15,
                )
                .await
                .ok()
            } else {
                None
            }
        };
        let diag_fut = async {
            if let Some(pool) = deps.pool {
                lawide_db::diagnostics::get_article_diagnostics(
                    pool,
                    &norm_law,
                    &norm_file,
                    &parsed,
                )
                .await
                .ok()
            } else {
                None
            }
        };
        let hist_fut = git.get_article_history_async(norm_law.clone(), norm_file.clone(), hist_paths);

        let ((cross_law_incoming, cross_exact_total, cross_law_level_total), cases_opt, diagnostics, hist_res) =
            tokio::join!(crossref_fut, cases_fut, diag_fut, hist_fut);

        let (history_total, history_revisions) = match hist_res {
            Ok(hr) => {
                let total = hr.revisions.len();
                let revs: Vec<RevisionEntry> = hr.revisions.into_iter().take(8).collect();
                (total, revs)
            }
            Err(_) => (0, Vec::new()),
        };

        let (cases_exact_total, cases_law_total, top_cases, cases_are_law_level) = match cases_opt {
            Some(ac) => {
                if !ac.exact_article_cases.is_empty() {
                    (ac.total_exact, ac.total_law, ac.exact_article_cases, false)
                } else if !ac.law_level_cases.is_empty() {
                    (ac.total_exact, ac.total_law, ac.law_level_cases, true)
                } else {
                    (ac.total_exact, ac.total_law, Vec::new(), false)
                }
            }
            None => (0, 0, Vec::new(), false),
        };

        // Build law-title lookup for definitions & outgoing refs
        let mut law_title_lookup: HashMap<String, String> = HashMap::new();
        for d in &parsed.definitions_in_article {
            if !d.def_law.is_empty() && !law_title_lookup.contains_key(&d.def_law) {
                if let Some(l) = deps.catalog.get_law(&d.def_law) {
                    law_title_lookup.insert(d.def_law.clone(), l.title);
                }
            }
        }
        for r in &parsed.outgoing_refs {
            if let Some(ref tl) = r.target_law {
                if !law_title_lookup.contains_key(tl) {
                    if let Some(l) = deps.catalog.get_law(tl) {
                        law_title_lookup.insert(tl.clone(), l.title);
                    }
                }
            }
        }

        let bilingual = deps.comparative.map(|comp| {
            comp.get_bilingual_article(&norm_law, &norm_file, &law_summary.title, &parsed)
        });

        Ok(LegalContextBundle::from_article_parts(ArticleBundleInput {
            law_summary,
            law_path: norm_law,
            file_name: norm_file,
            as_of_date: norm_date,
            resolved_in_force_date,
            raw_markdown,
            parsed,
            law_title_lookup,
            same_law_incoming,
            cross_law_incoming,
            cross_exact_total,
            cross_law_level_total,
            junyo: Some(junyo_resp),
            junyo_target_mishiko,
            mishiko_change,
            mishiko_diff,
            law_mishiko_count,
            law_mishiko_next_date,
            history_revisions,
            history_total,
            cases_exact_total,
            cases_law_total,
            top_cases,
            cases_are_law_level,
            diagnostics,
            bilingual,
        }))
    }

    /// Assemble a grounded `LegalContextBundle` for a court judgment (`case_id`) from PostgreSQL + caselaw repo.
    pub async fn build_case_bundle(
        &self,
        deps: &LiveAssistantDeps<'_>,
        case_id: &str,
    ) -> AppResult<LegalContextBundle> {
        let norm_id = validate_case_id(case_id)?;
        let Some(pool) = deps.pool else {
            return Err(AppError::ServiceUnavailable(
                "Case law database is not connected".to_string(),
            ));
        };
        let Some(case_summary) = lawide_db::caselaw::get_case_row(pool, &norm_id).await? else {
            return Err(AppError::NotFound(format!("Case not found: {norm_id}")));
        };

        let (_norm_rel, abs_path) =
            validate_case_path(&case_summary.path, deps.caselaw_repo_dir, true)?;
        let raw_file = tokio::fs::read_to_string(&abs_path)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to read judgment file: {e}")))?;
        let raw_text = sanitize_case_text(&raw_file);

        let (sections, lines, mut cited_statutes) =
            deps.citation_resolver.parse_case_detail(&raw_text);

        // Enrich cited_statutes with batched post-judgment `amended_since` checks
        if let Some(ref dec_date) = case_summary.decision_date {
            if !dec_date.is_empty() {
                let items: Vec<(String, String, Vec<String>)> = cited_statutes
                    .iter()
                    .filter(|s| s.resolved)
                    .filter_map(|s| {
                        let lp = s.target_law.as_ref()?;
                        let fn_str = s.target_file.as_ref()?;
                        let hist = deps.catalog.get_historical_paths(lp);
                        Some((lp.clone(), fn_str.clone(), hist))
                    })
                    .collect();
                if !items.is_empty() {
                    let git = deps.catalog.git().clone();
                    let date_owned = dec_date.clone();
                    let status_map = tokio::task::spawn_blocking(move || {
                        git.get_articles_amendment_status_batch(&items, &date_owned)
                    })
                    .await
                    .unwrap_or_default();

                    for s in &mut cited_statutes {
                        if let (Some(ref lp), Some(ref fn_str)) = (&s.target_law, &s.target_file) {
                            if let Some(st) = status_map.get(&(lp.clone(), fn_str.clone())) {
                                s.amended_since = st.amended_since;
                                s.amendment_count_since = st.amendment_count_since;
                                s.latest_in_force_date = st.latest_in_force_date.clone();
                                s.predates_history = st.predates_history;
                            }
                        }
                    }
                }
            }
        }

        let cited_pairs: Vec<(String, String)> = cited_statutes
            .iter()
            .filter_map(|s| Some((s.target_law.clone()?, s.target_file.clone()?)))
            .collect();
        let related_cases = lawide_db::caselaw::get_related_cases(
            pool,
            &case_summary.case_id,
            &cited_pairs,
            &case_summary.cited_laws,
            10,
        )
        .await
        .unwrap_or_default();

        let source_url = build_source_url(&case_summary.case_id);
        let detail = CaseDetailResponse {
            case: case_summary,
            raw_text,
            source_url,
            commit_message: None,
            sections,
            lines,
            cited_statutes,
            related_cases,
        };
        Ok(LegalContextBundle::from_case_detail(detail))
    }

    async fn resolve_bundle_for_chat(
        &self,
        deps: &LiveAssistantDeps<'_>,
        req: &AssistantChatRequest,
    ) -> AppResult<LegalContextBundle> {
        let has_law = req
            .law_path
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let has_file = req
            .file
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let has_case = req
            .case_id
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

        if req.target_kind == TargetKind::Case {
            let cid = req.case_id.as_deref().unwrap_or("");
            if cid.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "case_id is required when target_kind is 'case'".to_string(),
                ));
            }
            self.build_case_bundle(deps, cid).await
        } else if !has_law
            && !has_file
            && !has_case
            && req.action == AssistantAction::Custom
            && !req.question.trim().is_empty()
        {
            if let Some(d) = req.as_of_date.as_deref().filter(|s| !s.trim().is_empty()) {
                validate_iso_date(d, "as_of_date")?;
            }
            Ok(LegalContextBundle::corpus(&req.question))
        } else {
            let lp = req.law_path.as_deref().unwrap_or("");
            let fn_str = req.file.as_deref().unwrap_or("");
            if lp.trim().is_empty() || fn_str.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "law_path and file are required when target_kind is 'article'".to_string(),
                ));
            }
            self.build_article_bundle(deps, lp, fn_str, req.as_of_date.as_deref())
                .await
        }
    }

    /// Full server entrypoint for `POST /api/assistant/chat` (backward-compatible signature).
    pub async fn chat(
        &self,
        deps: &LiveAssistantDeps<'_>,
        req: &AssistantChatRequest,
    ) -> AppResult<AssistantChatResponse> {
        self.chat_for_user(deps, None, req).await
    }

    /// Full server entrypoint for `POST /api/assistant/chat` with optional authenticated `user_id`
    /// and automatic PostgreSQL session/message persistence.
    pub async fn chat_for_user(
        &self,
        deps: &LiveAssistantDeps<'_>,
        user_id: Option<&str>,
        req: &AssistantChatRequest,
    ) -> AppResult<AssistantChatResponse> {
        let started_at = Instant::now();
        let ctx_t0 = Instant::now();
        let bundle = self.resolve_bundle_for_chat(deps, req).await?;
        let ctx_ms = ctx_t0.elapsed().as_millis() as i64;
        let pre_steps = vec![ThinkingStep {
            phase: "context".to_string(),
            label: "条文・定義・準用を展開".to_string(),
            detail: Some(Self::context_step_done_detail(&bundle)),
            status: "done".to_string(),
            duration_ms: Some(ctx_ms),
        }];

        if let Some(pool) = deps.pool {
            let searcher = PgCorpusSearcher(pool);
            Ok(self
                .execute_chat_with_bundle(
                    &bundle,
                    req,
                    &searcher,
                    Some(pool),
                    user_id,
                    pre_steps,
                    None,
                    started_at,
                )
                .await)
        } else {
            Ok(self
                .execute_chat_with_bundle(
                    &bundle,
                    req,
                    &NoopCorpusSearcher,
                    None,
                    user_id,
                    pre_steps,
                    None,
                    started_at,
                )
                .await)
        }
    }

    /// Full server entrypoint for `POST /api/assistant/chat/stream`.
    /// Returns a channel of typed `AssistantStreamEvent`s (`step`, `thinking`, `delta`, `done`, `error`)
    /// so `lawide-server` can wrap directly into `axum::response::Sse`.
    pub fn chat_stream(
        self: Arc<Self>,
        deps: OwnedAssistantDeps,
        user_id: Option<String>,
        req: AssistantChatRequest,
    ) -> AssistantEventStream {
        let (tx, rx) = mpsc::channel(128);
        let task = tokio::spawn(async move {
            let started_at = Instant::now();
            let ctx_label = match req.target_kind {
                TargetKind::Case => "判例本文・引用条文の改正状況を解析中…",
                TargetKind::Article => "条文・定義・準用を展開中…",
            };
            let _ = tx
                .send(AssistantStreamEvent::Step(ThinkingStep {
                    phase: "context".to_string(),
                    label: ctx_label.to_string(),
                    detail: None,
                    status: "running".to_string(),
                    duration_ms: None,
                }))
                .await;

            let ctx_t0 = Instant::now();
            let borrowed = deps.as_borrowed();
            let bundle = match self.resolve_bundle_for_chat(&borrowed, &req).await {
                Ok(b) => b,
                Err(err) => {
                    let _ = tx
                        .send(AssistantStreamEvent::Error {
                            message: err.to_string(),
                        })
                        .await;
                    return;
                }
            };
            let ctx_ms = ctx_t0.elapsed().as_millis() as i64;
            let ctx_done = ThinkingStep {
                phase: "context".to_string(),
                label: match bundle.target_kind {
                    ContextTargetKind::Case => "判例本文・引用条文を解析".to_string(),
                    ContextTargetKind::Corpus => "横断検索クエリを解析".to_string(),
                    ContextTargetKind::Article => "条文・定義・準用を展開".to_string(),
                },
                detail: Some(Self::context_step_done_detail(&bundle)),
                status: "done".to_string(),
                duration_ms: Some(ctx_ms),
            };
            let _ = tx
                .send(AssistantStreamEvent::Step(ctx_done.clone()))
                .await;

            let resp = if let Some(ref pool) = deps.pool {
                let searcher = PgCorpusSearcher(pool);
                self.execute_chat_with_bundle(
                    &bundle,
                    &req,
                    &searcher,
                    Some(pool),
                    user_id.as_deref(),
                    vec![ctx_done],
                    Some(&tx),
                    started_at,
                )
                .await
            } else {
                self.execute_chat_with_bundle(
                    &bundle,
                    &req,
                    &NoopCorpusSearcher,
                    None,
                    user_id.as_deref(),
                    vec![ctx_done],
                    Some(&tx),
                    started_at,
                )
                .await
            };
            let _ = tx.send(AssistantStreamEvent::Done(resp)).await;
        });
        AssistantEventStream::new(rx, task)
    }

    /// Full server entrypoint for `POST /api/assistant/context-prompt`.
    pub async fn build_context_prompt(
        &self,
        deps: &LiveAssistantDeps<'_>,
        req: &AssistantContextPromptRequest,
    ) -> AppResult<AssistantContextPromptResponse> {
        let bundle = if req.target_kind == TargetKind::Case {
            let cid = req.case_id.as_deref().unwrap_or("");
            if cid.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "case_id is required when target_kind is 'case'".to_string(),
                ));
            }
            self.build_case_bundle(deps, cid).await?
        } else {
            let lp = req.law_path.as_deref().unwrap_or("");
            let fn_str = req.file.as_deref().unwrap_or("");
            if lp.trim().is_empty() || fn_str.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "law_path and file are required when target_kind is 'article'".to_string(),
                ));
            }
            self.build_article_bundle(deps, lp, fn_str, req.as_of_date.as_deref())
                .await?
        };
        Ok(self.context_prompt_from_bundle(&bundle))
    }
}

/// Borrowed dependencies required by `AssistantService::chat` and `build_context_prompt`.
pub struct LiveAssistantDeps<'a> {
    pub pool: Option<&'a PgPool>,
    pub catalog: &'a LawCatalog,
    pub parser_catalog: &'a LawCatalogIndex,
    pub comparative: Option<&'a ComparativeService>,
    pub caselaw_repo_dir: &'a Path,
    pub citation_resolver: &'a CaselawCitationResolver,
}

/// Owned (`Arc`-backed) dependencies required by `AssistantService::chat_stream`.
#[derive(Clone)]
pub struct OwnedAssistantDeps {
    pub pool: Option<PgPool>,
    pub catalog: Arc<LawCatalog>,
    pub parser_catalog: Arc<LawCatalogIndex>,
    pub comparative: Option<Arc<ComparativeService>>,
    pub caselaw_repo_dir: PathBuf,
    pub citation_resolver: Arc<CaselawCitationResolver>,
}

impl OwnedAssistantDeps {
    pub fn as_borrowed(&self) -> LiveAssistantDeps<'_> {
        LiveAssistantDeps {
            pool: self.pool.as_ref(),
            catalog: self.catalog.as_ref(),
            parser_catalog: self.parser_catalog.as_ref(),
            comparative: self.comparative.as_deref(),
            caselaw_repo_dir: self.caselaw_repo_dir.as_path(),
            citation_resolver: self.citation_resolver.as_ref(),
        }
    }
}

/// PGroonga-backed `CorpusSearcher` for cross-corpus statutory + case-law RAG lookup.
pub struct PgCorpusSearcher<'a>(pub &'a PgPool);

impl CorpusSearcher for PgCorpusSearcher<'_> {
    fn search_statutes(
        &self,
        query: &str,
        scope: &str,
        limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<SearchResponse>> + Send + '_>>
    {
        let q = query.to_string();
        let sc = scope.to_string();
        let lim = limit as i64;
        Box::pin(async move { lawide_db::search::search(self.0, &q, &sc, "", "", lim).await.ok() })
    }

    fn search_cases(
        &self,
        query: &str,
        limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<CaseSearchHit>> + Send + '_>> {
        let q = query.to_string();
        let lim = limit as i64;
        Box::pin(async move {
            lawide_db::search::search_cases(self.0, &q, "", lim)
                .await
                .unwrap_or_default()
        })
    }
}

/// Owned PGroonga-backed `CorpusSearcher` for `'static` streaming tasks.
#[derive(Clone)]
pub struct OwnedPgCorpusSearcher(pub PgPool);

impl CorpusSearcher for OwnedPgCorpusSearcher {
    fn search_statutes(
        &self,
        query: &str,
        scope: &str,
        limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<SearchResponse>> + Send + '_>>
    {
        let q = query.to_string();
        let sc = scope.to_string();
        let lim = limit as i64;
        let pool = self.0.clone();
        Box::pin(async move { lawide_db::search::search(&pool, &q, &sc, "", "", lim).await.ok() })
    }

    fn search_cases(
        &self,
        query: &str,
        limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<CaseSearchHit>> + Send + '_>> {
        let q = query.to_string();
        let lim = limit as i64;
        let pool = self.0.clone();
        Box::pin(async move {
            lawide_db::search::search_cases(&pool, &q, "", lim)
                .await
                .unwrap_or_default()
        })
    }
}
