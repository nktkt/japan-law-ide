//! AI Legal RAG Assistant, Compliance Impact Check, JP/EN Bilingual Glossary,
//! and Comparative Global Law services for Japan Law IDE Viewer.

pub mod assistant;
pub mod comparative;
pub mod compliance;
pub mod crypto;
pub mod http_client;
pub mod persistence;

pub use assistant::{
    append_deep_local_synthesis, build_llm_prompts, build_llm_prompts_with_mode,
    build_local_reasoning_trace, detect_modality, extract_case_excerpts, extract_keywords,
    format_article_prompt, format_article_prompt_with_mode, format_case_prompt,
    format_case_prompt_with_mode, mask_key_hint, parse_anthropic_sse_bytes,
    parse_anthropic_sse_bytes_with_thinking, prompt_char_budget, run_deep_corpus_search,
    sanitize_api_key_input, sanitize_error_reason, should_omit_anthropic_temperature,
    split_main_and_proviso, supported_providers_json, ArticleBundleInput, AssistantEventStream,
    AssistantService, AssistantStreamEvent, ContextTargetKind, CorpusSearcher, DeepSearchEnrichment,
    LegalContextBundle, LiveAssistantDeps, LlmMessage, LlmResponse, MishikoChangeInfo,
    NoopCorpusSearcher, OwnedAssistantDeps, OwnedPgCorpusSearcher, PgCorpusSearcher,
    DEEP_PROMPT_CHARS, DEFAULT_LOCAL_MODEL, DEFAULT_OLLAMA_BASE_URL, FAST_PROMPT_CHARS,
    LIVE_LLM_TIMEOUT_SECS, MAX_PROMPT_CHARS, OLLAMA_PROBE_TIMEOUT_MS,
};
pub use comparative::{
    clean_foreign_title, comparative_presets, make_cache_key, strip_frontmatter,
    translate_article_num_en, ComparativeService, GLOBAL_LAW_API_BASE, TTL_JURISDICTIONS_SEC,
    TTL_PROVISION_SEC, TTL_SEARCH_SEC,
};
pub use compliance::{
    build_parser_catalog_index, compliance_presets, is_recent_amended, make_line_snippet,
    ComplianceContext, ComplianceExtractedCitation, ComplianceMishikoFileInfo,
    ComplianceMishikoLawInfo, ComplianceService, MAX_COMPLIANCE_TEXT_CHARS,
};
pub use crypto::{
    decrypt_secret, decrypt_secret_with_key, encrypt_secret, encrypt_secret_with_key,
    load_master_key, load_or_create_master_key_at, resolve_master_key_path,
};
pub use persistence::{
    action_label_ja, generate_session_title, make_message_preview, sanitize_session_title,
    GLOBAL_CONFIG_ID,
};
