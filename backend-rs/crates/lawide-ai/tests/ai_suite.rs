//! Comprehensive test suite for `lawide-ai` covering:
//! - Feature 10: MOJ 307-term glossary matching, curated & non-curated bilingual alignment,
//!   7 comparative presets, cache-key parity, Global Law HTTP client + stale-if-error + SSRF checks.
//! - Feature 6: Compliance presets, validation, citation+keyword matching, pruning, severity ranking.
//! - Feature 9: Assistant runtime config, key sanitization/masking, alternating roles,
//!   Anthropic SSE streaming, temperature omit & HTTP 400 retry, live mock providers (Ollama/OpenAI/Gemini/Anthropic),
//!   graceful fallback with secret redaction, and all local RAG synthesis actions on article/case/corpus.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{Duration, Local};
use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::net::TcpListener;

use lawide_ai::{
    build_llm_prompts, build_llm_prompts_with_mode, build_parser_catalog_index,
    clean_foreign_title, comparative_presets, decrypt_secret_with_key, detect_modality,
    encrypt_secret_with_key, extract_keywords, format_article_prompt_with_mode,
    load_or_create_master_key_at, make_cache_key, mask_key_hint, parse_anthropic_sse_bytes,
    parse_anthropic_sse_bytes_with_thinking, run_deep_corpus_search, sanitize_api_key_input,
    sanitize_error_reason, should_omit_anthropic_temperature, split_main_and_proviso,
    strip_frontmatter, supported_providers_json, translate_article_num_en, ArticleBundleInput,
    AssistantService, AssistantStreamEvent, ComparativeService, ComplianceContext,
    ComplianceExtractedCitation, ComplianceMishikoFileInfo, ComplianceMishikoLawInfo,
    ComplianceService, CorpusSearcher, LegalContextBundle, LiveAssistantDeps, MishikoChangeInfo,
    NoopCorpusSearcher, DEEP_PROMPT_CHARS, FAST_PROMPT_CHARS, MAX_COMPLIANCE_TEXT_CHARS,
    MAX_PROMPT_CHARS,
};
use lawide_git::{GitService, LawCatalog};
use lawide_models::{
    validate_global_law_path, AppError, ArticleComplexityMetrics, ArticleDiagnosticsResponse,
    ArticleDiffResponse, ArticleJunyoResponse, AssistantAction, AssistantChatRequest,
    AssistantConfigRequest, AssistantContextPromptRequest, AssistantHistoryMessage,
    AssistantProvider, AssistantRole, CaseDetailResponse, CaseLine, CaseLineKind, CaseSearchHit,
    CaseSection, CaseSummary, ChatSessionCreateRequest, ChatSessionUpdateRequest, CitedStatute,
    ComplexityGrade, ComplianceCheckRequest, ComplianceMatchType, ComplianceSeverity,
    DefinitionInfo, DiagnosticItem, DiagnosticSeverity, DiagnosticSource, DiffOp, DiffRow,
    DiffRowType, DiffSegment, DiffStats, IncomingReference, JunyoExpansion, JunyoSubstitution,
    LawSummary, ParagraphKind, ParsedArticleResult, ParsedParagraph, RevisionEntry,
    SearchArticleHit, SearchResponse, TargetKind, ThinkingMode,
};
use lawide_parser::CaselawCitationResolver;

fn glossary_json_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/legal_glossary_en.json")
}

async fn spawn_mock_server(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://127.0.0.1:{}", addr.port())
}

// ===========================================================================
// 1. Feature 10: ComparativeService & MOJ Legal Glossary
// ===========================================================================

#[test]
fn test_glossary_loaded_counts_and_longest_match() {
    let svc = ComparativeService::new(glossary_json_path());
    assert!(svc.is_ready(), "legal_glossary_en.json should load cleanly");
    assert_eq!(svc.glossary_terms_count(), 307);
    assert_eq!(svc.law_titles_count(), 55);
    assert_eq!(svc.curated_translations_count(), 31);

    let sample = "仮名加工情報取扱事業者は、法令に基づく場合を除くほか、仮名加工情報を第三者に提供してはならない。\
                  ただし、準用する場合において、使用者は使用者の義務を負う。";
    let terms = svc.extract_glossary_terms(sample);
    let by_ja: HashMap<&str, _> = terms.iter().map(|t| (t.ja.as_str(), t)).collect();

    assert!(by_ja.contains_key("仮名加工情報取扱事業者"));
    assert!(by_ja.contains_key("仮名加工情報"));
    assert_eq!(by_ja["準用する"].en, "apply mutatis mutandis");
    assert_eq!(by_ja["使用者"].occurrences, 2);

    // Verify descending occurrence order
    let occs: Vec<i32> = terms.iter().map(|t| t.occurrences).collect();
    let mut sorted = occs.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(occs, sorted);
}

#[test]
fn test_translate_article_num_en_variants() {
    let cases = [
        ("第一条", Some("Article 1")),
        ("第三十七条", Some("Article 37")),
        ("第三十条の四", Some("Article 30-4")),
        ("第七百九条", Some("Article 709")),
        ("第七〇九条", Some("Article 709")),
        ("第四百二十九条", Some("Article 429")),
        ("附則第一条", Some("Supplementary Provisions, Article 1")),
        ("invalid", None),
        ("", None),
    ];
    for (ja, expected) in cases {
        assert_eq!(
            translate_article_num_en(ja).as_deref(),
            expected,
            "failed for {ja}"
        );
    }
}

#[test]
fn test_bilingual_curated_exact_and_by_para_and_non_curated() {
    let svc = ComparativeService::new(glossary_json_path());

    // 1) Curated flagship exact line match: Copyright Act Art. 30-4 (1 para + 3 items = 4 lines)
    let parsed_30_4 = ParsedArticleResult {
        article_num: "第三十条の四".into(),
        caption: "著作物に表現された思想又は感情の享受を目的としない利用".into(),
        paragraphs: vec![
            ParsedParagraph {
                line_no: 1,
                para_num: None,
                text: "# 第三十条の四".into(),
                kind: ParagraphKind::Heading,
                ..Default::default()
            },
            ParsedParagraph {
                line_no: 3,
                para_num: Some(1),
                text: "著作物は、次に掲げる場合その他の当該著作物に表現された思想又は感情を自ら享受し又は他人に享受させることを目的としない場合には、その必要と認められる限度において、いずれの方法によるかを問わず、利用することができる。ただし、当該著作物の種類及び用途並びに当該利用の態様に照らし著作権者の利益を不当に害することとなる場合は、この限りでない。".into(),
                kind: ParagraphKind::Paragraph,
                ..Default::default()
            },
            ParsedParagraph {
                line_no: 4,
                para_num: Some(1),
                text: "- 一 著作物の録音、録画その他の利用に係る技術の開発又は実用化のための試験の用に供する場合".into(),
                kind: ParagraphKind::Item,
                ..Default::default()
            },
            ParsedParagraph {
                line_no: 5,
                para_num: Some(1),
                text: "- 二 情報解析の用に供する場合".into(),
                kind: ParagraphKind::Item,
                ..Default::default()
            },
            ParsedParagraph {
                line_no: 6,
                para_num: Some(1),
                text: "- 三 前二号に掲げる場合のほか、電子計算機による情報処理の過程における利用".into(),
                kind: ParagraphKind::Item,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let bi_curated = svc.get_bilingual_article("act/1970/048", "art-030-4.md", "著作権法", &parsed_30_4);
    assert!(bi_curated.has_official_translation);
    assert_eq!(bi_curated.law_title_en.as_deref(), Some("Copyright Act"));
    assert_eq!(bi_curated.article_num_en.as_deref(), Some("Article 30-4"));
    assert!(bi_curated.caption_en.is_some());
    assert!(bi_curated.translation_source.is_some());
    assert!(bi_curated.jlt_search_url.contains("japaneselawtranslation.go.jp"));
    assert_eq!(bi_curated.pairs.len(), 4);
    assert!(bi_curated.pairs.iter().all(|p| p.en_text.is_some()));
    assert!(!bi_curated.glossary_terms.is_empty());

    // 2) Curated fallback `by_para` when line count does not equal curated.lines.len()
    let parsed_by_para = ParsedArticleResult {
        article_num: "第三十条の四".into(),
        caption: "非享受目的利用".into(),
        paragraphs: vec![ParsedParagraph {
            line_no: 3,
            para_num: Some(1),
            text: "著作物は、非享受目的の場合には利用することができる。".into(),
            kind: ParagraphKind::Paragraph,
            ..Default::default()
        }],
        ..Default::default()
    };
    let bi_fb = svc.get_bilingual_article("act/1970/048", "art-030-4.md", "著作権法", &parsed_by_para);
    assert!(bi_fb.has_official_translation);
    assert_eq!(bi_fb.pairs.len(), 1);
    assert!(bi_fb.pairs[0].en_text.as_deref().unwrap().contains("Article 30-4"));

    // 3) Non-curated article still maps law_title_en, auto-converts article_num_en, extracts glossary
    let parsed_37 = ParsedArticleResult {
        article_num: "第三十七条".into(),
        caption: "時間外、休日及び深夜の割増賃金".into(),
        paragraphs: vec![ParsedParagraph {
            line_no: 3,
            para_num: Some(1),
            text: "使用者が、労働時間を延長し、又は休日に労働させた場合においては、割増賃金を支払わなければならない。".into(),
            kind: ParagraphKind::Paragraph,
            ..Default::default()
        }],
        ..Default::default()
    };
    let bi_non = svc.get_bilingual_article("act/1947/049", "art-037.md", "労働基準法", &parsed_37);
    assert!(!bi_non.has_official_translation);
    assert_eq!(bi_non.law_title_en.as_deref(), Some("Labor Standards Act"));
    assert_eq!(bi_non.article_num_en.as_deref(), Some("Article 37"));
    assert!(bi_non.pairs.iter().all(|p| p.en_text.is_none()));
    let ja_set: Vec<&str> = bi_non.glossary_terms.iter().map(|t| t.ja.as_str()).collect();
    assert!(ja_set.contains(&"使用者"));
    assert!(ja_set.contains(&"割増賃金"));
    assert!(ja_set.contains(&"労働時間"));
}

#[test]
fn test_comparative_presets_and_cache_key_parity() {
    let presets = comparative_presets();
    assert_eq!(presets.len(), 7);
    for p in &presets {
        assert!(!p.id.is_empty());
        assert!(p.comparison_notes.len() >= 2);
        assert_eq!(
            validate_global_law_path(&p.foreign_provision_path).unwrap(),
            p.foreign_provision_path
        );
    }

    // Exact parity with Python `global_law_cache.db` cache keys!
    let mut read_params = BTreeMap::new();
    read_params.insert(
        "path".to_string(),
        "united-states/federal/usc/title-17/107.md".to_string(),
    );
    assert_eq!(
        make_cache_key("read_law", &read_params),
        "read_law?path=united-states%2Ffederal%2Fusc%2Ftitle-17%2F107.md"
    );
    assert_eq!(
        make_cache_key("list_jurisdictions", &BTreeMap::new()),
        "list_jurisdictions"
    );
    let mut search_params = BTreeMap::new();
    search_params.insert("query".to_string(), "copyright".to_string());
    search_params.insert("jurisdiction".to_string(), "united-states".to_string());
    search_params.insert("limit".to_string(), "30".to_string());
    assert_eq!(
        make_cache_key("search_law", &search_params),
        "search_law?jurisdiction=united-states&limit=30&query=copyright"
    );

    // Frontmatter stripping & GDPR title cleanup
    let stripped = strip_frontmatter("---\ntitle: Test\nstatus: In force\n---\n\n# Section 1\nBody");
    assert_eq!(stripped, "# Section 1\nBody");
    assert_eq!(
        clean_foreign_title(
            "Regulation (EU) 2016/679 (General Data Protection Regulation)",
            "GDPR",
            "Article 6",
            "Lawfulness of processing"
        ),
        "EU GDPR (Regulation 2016/679), Article 6 — Lawfulness of processing"
    );
}

#[tokio::test]
async fn test_comparative_http_caching_stale_fallback_and_validation() {
    let jur_hits = Arc::new(AtomicUsize::new(0));
    let prov_mode = Arc::new(Mutex::new("ok".to_string()));

    let jur_hits_c = jur_hits.clone();
    let prov_mode_c = prov_mode.clone();

    let app = Router::new()
        .route(
            "/list_jurisdictions",
            get(move || {
                let hits = jur_hits_c.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    Json(json!({
                        "tool": "list_jurisdictions",
                        "data": {
                            "countries": [
                                {"country": "united-states", "corpora": 209, "with_text": 208},
                                {"country": "germany", "corpora": 14, "with_text": 14}
                            ]
                        }
                    }))
                }
            }),
        )
        .route(
            "/search_law",
            get(|| async {
                Json(json!({
                    "tool": "search_law",
                    "data": {
                        "summary": "65 provision(s) contain 'fair use'",
                        "popular_name_for": ["united-states/federal/usc/title-17/107.md"],
                        "hints": ["'fair use' refers to united-states/federal/usc/title-17/107.md."],
                        "matches": [
                            {
                                "path": "united-states/federal/usc/title-17/107.md",
                                "title": "17 U.S.C. § 107",
                                "act": "United States Code",
                                "unit": "§ 107",
                                "heading": "Fair use",
                                "excerpt": [{"text": "fair use of a copyrighted work", "match": true}]
                            },
                            {
                                "path": "united-states/california/statutes/bpc/14247.md",
                                "title": "California BPC § 14247",
                                "act": "California BPC",
                                "unit": "§ 14247",
                                "heading": "",
                                "excerpt": [{"text": "Any fair use of a famous mark", "match": true}]
                            }
                        ]
                    }
                }))
            }),
        )
        .route(
            "/read_law",
            get(move || {
                let mode = prov_mode_c.clone();
                async move {
                    let cur = mode.lock().clone();
                    if cur == "rate_limit" {
                        return Response::builder()
                            .status(StatusCode::TOO_MANY_REQUESTS)
                            .header("content-type", "application/json")
                            .body(Body::from(r#"{"error":"rate limit"}"#))
                            .unwrap();
                    }
                    Response::builder()
                        .status(StatusCode::OK)
                        .header("content-type", "application/json")
                        .body(Body::from(
                            json!({
                                "tool": "read_law",
                                "data": {
                                    "path": "united-kingdom/uk/legislation/ukpga/1988/48/section/30.md",
                                    "title": "Copyright, Designs and Patents Act 1988, s. 30",
                                    "act": "Copyright, Designs and Patents Act 1988",
                                    "unit": "s. 30",
                                    "heading": "Criticism, review, quotation",
                                    "date": "2026-12-12",
                                    "cite": {"official_url": "https://www.legislation.gov.uk/ukpga/1988/48/section/30"},
                                    "text": "---\ntitle: UK CDPA\n---\n\n# 30 Criticism\n\nFair dealing with a work..."
                                }
                            })
                            .to_string(),
                        ))
                        .unwrap()
                }
            }),
        );

    let base_url = spawn_mock_server(app).await;
    let svc = ComparativeService::with_api_base(glossary_json_path(), &base_url);

    // 1) Jurisdictions: live then cached
    let j1 = svc.get_jurisdictions(None).await;
    assert!(!j1.cached);
    assert_eq!(j1.jurisdictions.len(), 22);
    assert_eq!(
        j1.jurisdictions
            .iter()
            .find(|j| j.id == "united-states")
            .unwrap()
            .corpus_count,
        208
    );
    let j2 = svc.get_jurisdictions(None).await;
    assert!(j2.cached);
    assert_eq!(jur_hits.load(Ordering::SeqCst), 1);

    // 2) Search: popular_name_for + matches dedupe + cached
    let s1 = svc
        .search_global_law(None, "fair use", "united-states", 10)
        .await
        .unwrap();
    assert!(!s1.cached);
    assert!(s1.offline_error.is_none());
    assert_eq!(s1.total_shown, 2);
    assert_eq!(s1.items[0].path, "united-states/federal/usc/title-17/107.md");

    let s2 = svc
        .search_global_law(None, "fair use", "united-states", 10)
        .await
        .unwrap();
    assert!(s2.cached);

    // 3) Provision + frontmatter strip + stale-if-error fallback on HTTP 429
    let target = "united-kingdom/uk/legislation/ukpga/1988/48/section/30.md";
    let p1 = svc.get_provision(None, target, None).await.unwrap();
    assert!(!p1.cached);
    assert_eq!(p1.jurisdiction_label_ja, "イギリス");
    assert!(!p1.raw_text.starts_with("---"));
    assert!(p1.raw_text.contains("# 30 Criticism"));
    assert_eq!(
        p1.source_url.as_deref(),
        Some("https://www.legislation.gov.uk/ukpga/1988/48/section/30")
    );

    // Expire cache entry and switch upstream to HTTP 429 -> stale-if-error returns cached content!
    let mut p_params = BTreeMap::new();
    p_params.insert("path".to_string(), target.to_string());
    svc.seed_memory_cache(
        "read_law",
        &p_params,
        json!({
            "data": {
                "title": "UK CDPA s. 30",
                "text": "Fair dealing cached stale text"
            }
        }),
        -10,
    );
    *prov_mode.lock() = "rate_limit".to_string();

    let p_stale = svc.get_provision(None, target, None).await.unwrap();
    assert!(p_stale.cached);
    assert!(p_stale.offline_error.is_none());
    assert!(p_stale.raw_text.contains("Fair dealing cached stale text"));

    // 4) Validation errors -> AppError::BadRequest (HTTP 400)
    assert!(matches!(
        svc.search_global_law(None, "   ", "united-states", 10).await,
        Err(AppError::BadRequest(_))
    ));
    assert!(matches!(
        svc.search_global_law(None, "copyright", "../etc", 10).await,
        Err(AppError::BadRequest(_))
    ));
    assert!(matches!(
        svc.get_provision(None, "../../etc/passwd", None).await,
        Err(AppError::BadRequest(_))
    ));
    assert!(matches!(
        svc.get_provision(None, "http://169.254.169.254/latest/meta-data", None)
            .await,
        Err(AppError::BadRequest(_))
    ));
    assert!(matches!(
        svc.get_provision(None, target, Some("2026/12/12")).await,
        Err(AppError::BadRequest(_))
    ));
}

// ===========================================================================
// 2. Feature 6: ComplianceService
// ===========================================================================

struct MockComplianceCtx {
    laws: HashMap<String, LawSummary>,
    existing_files: HashMap<(String, String), (String, Option<String>)>,
    mishiko: HashMap<String, ComplianceMishikoLawInfo>,
    citations: Vec<ComplianceExtractedCitation>,
}

impl ComplianceContext for MockComplianceCtx {
    fn all_laws(&self) -> Vec<LawSummary> {
        self.laws.values().cloned().collect()
    }
    fn get_law(&self, law_path: &str) -> Option<LawSummary> {
        self.laws.get(law_path).cloned()
    }
    fn article_file_exists(&self, law_path: &str, file_name: &str) -> bool {
        self.existing_files
            .contains_key(&(law_path.to_string(), file_name.to_string()))
    }
    fn read_article_header(&self, law_path: &str, file_name: &str) -> (String, Option<String>) {
        self.existing_files
            .get(&(law_path.to_string(), file_name.to_string()))
            .cloned()
            .unwrap_or_else(|| (file_name.to_string(), None))
    }
    fn get_mishiko_for_law(&self, law_path: &str) -> Option<ComplianceMishikoLawInfo> {
        self.mishiko.get(law_path).cloned()
    }
    fn extract_line_citations(&self, _norm_text: &str) -> Vec<ComplianceExtractedCitation> {
        self.citations.clone()
    }
}

#[test]
fn test_compliance_presets_validation_and_severities() {
    let svc = ComplianceService::new();
    let presets = svc.get_presets().presets;
    assert_eq!(presets.len(), 3);
    let ids: Vec<&str> = presets.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["privacy-policy", "work-rules", "terms-of-service"]);
    assert!(presets.iter().all(|p| !p.text.is_empty()));

    let recent_date = (Local::now().date_naive() - Duration::days(30))
        .format("%Y-%m-%d")
        .to_string();

    let mut laws = HashMap::new();
    laws.insert(
        "act/2003/057".into(),
        LawSummary {
            law_path: "act/2003/057".into(),
            kind: "act".into(),
            kind_label: "法律".into(),
            title: "個人情報の保護に関する法律".into(),
            law_num: "平成十五年法律第五十七号".into(),
            latest_in_force: Some(recent_date.clone()),
            ..Default::default()
        },
    );
    laws.insert(
        "act/1947/049".into(),
        LawSummary {
            law_path: "act/1947/049".into(),
            kind: "act".into(),
            kind_label: "法律".into(),
            title: "労働基準法".into(),
            law_num: "昭和二十二年法律第四十九号".into(),
            latest_in_force: Some(recent_date.clone()),
            ..Default::default()
        },
    );
    laws.insert(
        "act/2004/122".into(),
        LawSummary {
            law_path: "act/2004/122".into(),
            kind: "act".into(),
            kind_label: "法律".into(),
            title: "公益通報者保護法".into(),
            latest_in_force: Some(recent_date.clone()),
            ..Default::default()
        },
    );
    laws.insert(
        "act/2007/128".into(),
        LawSummary {
            law_path: "act/2007/128".into(),
            kind: "act".into(),
            kind_label: "法律".into(),
            title: "労働契約法".into(),
            latest_in_force: Some("2020-04-01".into()),
            ..Default::default()
        },
    );

    let mut existing_files = HashMap::new();
    existing_files.insert(
        ("act/2003/057".into(), "art-042.md".into()),
        ("第四十二条".into(), Some("仮名加工情報の提供制限".into())),
    );
    existing_files.insert(
        ("act/1947/049".into(), "art-115.md".into()),
        ("第百十五条".into(), Some("時効".into())),
    );
    existing_files.insert(
        ("act/1947/049".into(), "art-039.md".into()),
        ("第三十九条".into(), Some("年次有給休暇".into())),
    );
    existing_files.insert(
        ("act/2004/122".into(), "art-011.md".into()),
        ("第十一条".into(), Some("事業者がとるべき措置".into())),
    );
    existing_files.insert(
        ("act/2007/128".into(), "art-001.md".into()),
        ("第一条".into(), Some("目的".into())),
    );

    let mut mishiko = HashMap::new();
    let mut appi_files = HashMap::new();
    appi_files.insert(
        "art-042.md".into(),
        ComplianceMishikoFileInfo {
            in_force_date: Some("2028-07-16".into()),
            amending_law: Some("令和八年法律第五十六号".into()),
            date_note: None,
        },
    );
    appi_files.insert(
        "suppl/art-001.md".into(),
        ComplianceMishikoFileInfo {
            in_force_date: Some("2028-07-16".into()),
            amending_law: Some("令和八年法律第五十六号".into()),
            date_note: None,
        },
    );
    mishiko.insert(
        "act/2003/057".into(),
        ComplianceMishikoLawInfo {
            earliest_in_force: Some("2028-07-16".into()),
            amending_law: Some("令和八年法律第五十六号".into()),
            date_note: None,
            files: appi_files,
        },
    );

    let mut lsa_files = HashMap::new();
    lsa_files.insert(
        "art-115.md".into(),
        ComplianceMishikoFileInfo {
            in_force_date: Some("2027-04-01".into()),
            amending_law: Some("令和八年法律第六十号".into()),
            date_note: None,
        },
    );
    mishiko.insert(
        "act/1947/049".into(),
        ComplianceMishikoLawInfo {
            earliest_in_force: Some("2027-04-01".into()),
            amending_law: Some("令和八年法律第六十号".into()),
            date_note: None,
            files: lsa_files,
        },
    );

    let ctx = MockComplianceCtx {
        laws,
        existing_files,
        mishiko,
        citations: vec![
            ComplianceExtractedCitation {
                line_no: 2,
                matched_text: "個人情報保護法第42条".into(),
                target_law: "act/2003/057".into(),
                target_file: Some("art-042.md".into()),
            },
            ComplianceExtractedCitation {
                line_no: 3,
                matched_text: "労働基準法第115条".into(),
                target_law: "act/1947/049".into(),
                target_file: Some("art-115.md".into()),
            },
            ComplianceExtractedCitation {
                line_no: 4,
                matched_text: "労働基準法第39条".into(),
                target_law: "act/1947/049".into(),
                target_file: Some("art-039.md".into()),
            },
            ComplianceExtractedCitation {
                line_no: 5,
                matched_text: "公益通報者保護法第11条".into(),
                target_law: "act/2004/122".into(),
                target_file: Some("art-011.md".into()),
            },
            ComplianceExtractedCitation {
                line_no: 6,
                matched_text: "労働契約法第1条".into(),
                target_law: "act/2007/128".into(),
                target_file: Some("art-001.md".into()),
            },
        ],
    };

    // Validation checks
    let empty_req = ComplianceCheckRequest {
        text: "   \n\t ".into(),
        title: "空".into(),
        max_laws: 20,
    };
    assert!(matches!(
        svc.check_document_with_context(&empty_req, &ctx),
        Err(AppError::BadRequest(_))
    ));
    let huge_req = ComplianceCheckRequest {
        text: "あ".repeat(MAX_COMPLIANCE_TEXT_CHARS + 1),
        title: "巨大".into(),
        max_laws: 20,
    };
    assert!(matches!(
        svc.check_document_with_context(&huge_req, &ctx),
        Err(AppError::BadRequest(_))
    ));

    let doc = concat!(
        "社内規程チェックサンプル\n",
        "第1条 当社は仮名加工情報を個人情報保護法第42条に従い管理する。\n",
        "第2条 賃金請求権の消滅時効は労働基準法第115条による。\n",
        "第3条 年次有給休暇については労働基準法第39条に基づき付与する。\n",
        "第4条 公益通報窓口を公益通報者保護法第11条に基づき設置する。\n",
        "第5条 労働契約法第1条の趣旨を尊重する。\n",
    );
    let resp = svc
        .check_document_with_context(
            &ComplianceCheckRequest {
                text: doc.into(),
                title: "テスト社内規程".into(),
                max_laws: 20,
            },
            &ctx,
        )
        .unwrap();

    assert_eq!(resp.doc_title, "テスト社内規程");
    assert_eq!(resp.char_count, doc.chars().count() as i64);
    assert_eq!(resp.line_count, 6);

    let by_id: HashMap<&str, _> = resp.findings.iter().map(|f| (f.id.as_str(), f)).collect();
    // HIGH: exact mishiko articles
    let appi42 = by_id["act/2003/057:art-042.md"];
    assert_eq!(appi42.severity, ComplianceSeverity::High);
    assert!(appi42.has_mishiko_article);
    assert_eq!(appi42.mishiko_in_force_date.as_deref(), Some("2028-07-16"));
    assert_eq!(appi42.mishiko_changed_files[0], "art-042.md"); // main art prioritized over suppl/
    assert!(appi42
        .doc_matches
        .iter()
        .any(|m| m.match_type == ComplianceMatchType::Citation));
    assert!(appi42
        .doc_matches
        .iter()
        .any(|m| m.match_type == ComplianceMatchType::Keyword));

    let lsa115 = by_id["act/1947/049:art-115.md"];
    assert_eq!(lsa115.severity, ComplianceSeverity::High);
    assert_eq!(lsa115.mishiko_in_force_date.as_deref(), Some("2027-04-01"));

    // MEDIUM: law has mishiko, article itself does not
    let lsa39 = by_id["act/1947/049:art-039.md"];
    assert_eq!(lsa39.severity, ComplianceSeverity::Medium);
    assert!(!lsa39.has_mishiko_article);
    assert!(lsa39.has_mishiko_law);

    // INFO: recently amended, no mishiko
    let wb11 = by_id["act/2004/122:art-011.md"];
    assert_eq!(wb11.severity, ComplianceSeverity::Info);
    assert!(wb11.recent_amended);

    // OK: older law, no mishiko
    let lca1 = by_id["act/2007/128:art-001.md"];
    assert_eq!(lca1.severity, ComplianceSeverity::Ok);
    assert!(!lca1.recent_amended);

    // Redundant bare law-level `(lp, None)` targets must be pruned
    assert!(!by_id.contains_key("act/2003/057:*"));
    assert!(!by_id.contains_key("act/1947/049:*"));

    // Summary totals & strict severity ordering
    assert_eq!(resp.summary.high_risk, 2);
    assert_eq!(resp.summary.medium_risk, 1);
    assert_eq!(resp.summary.recent_amended, 1);
    assert_eq!(resp.summary.ok_count, 1);
    assert_eq!(resp.summary.total_findings, 5);
    assert_eq!(resp.findings[0].severity, ComplianceSeverity::High);
    assert_eq!(resp.findings[1].severity, ComplianceSeverity::High);
    assert_eq!(resp.findings[2].severity, ComplianceSeverity::Medium);
    assert_eq!(resp.findings[3].severity, ComplianceSeverity::Info);
    assert_eq!(resp.findings[4].severity, ComplianceSeverity::Ok);
}

// ===========================================================================
// 3. Feature 9: AssistantService Unit & Mock Live Provider Tests
// ===========================================================================

#[test]
fn test_assistant_key_sanitization_masking_sse_and_alternating_roles() {
    // 2026 presets check
    let providers = supported_providers_json();
    assert_eq!(providers.len(), 5);
    let anthropic = providers.iter().find(|p| p["id"] == "anthropic").unwrap();
    assert_eq!(anthropic["default_model"], "claude-sonnet-4-6");
    let gemini = providers.iter().find(|p| p["id"] == "gemini").unwrap();
    assert_eq!(gemini["default_model"], "gemini-4-neon");
    let openai = providers.iter().find(|p| p["id"] == "openai_compat").unwrap();
    assert_eq!(openai["default_model"], "gpt-6.2-sol");

    // Key sanitization & masking
    let pasted = "  'sk-ant-api03-wrapped\nline-secret9999'  ";
    let clean = sanitize_api_key_input(pasted);
    assert_eq!(clean, "sk-ant-api03-wrappedline-secret9999");
    assert_eq!(mask_key_hint(&clean), "sk-ant-•••9999");
    assert_eq!(mask_key_hint("short"), "••••");
    assert_eq!(mask_key_hint(""), "");

    // Error secret redaction
    let redacted = sanitize_error_reason("Upstream timeout using AIza-super-secret-777", &["AIza-super-secret-777"]);
    assert!(!redacted.contains("AIza-super-secret-777"));
    assert!(redacted.contains("***"));

    // Temperature deprecation detector
    assert!(should_omit_anthropic_temperature("claude-opus-5-5"));
    assert!(should_omit_anthropic_temperature("claude-sonnet-5-5"));
    assert!(should_omit_anthropic_temperature("claude-opus-4-7"));
    assert!(should_omit_anthropic_temperature("claude-fable-preview"));
    assert!(!should_omit_anthropic_temperature("claude-sonnet-4-6"));
    assert!(!should_omit_anthropic_temperature("claude-haiku-4-5-20251001"));

    // Alternating role coalescing
    let bundle = LegalContextBundle::corpus("テスト");
    let history = vec![
        AssistantHistoryMessage {
            role: AssistantRole::Assistant,
            content: "prev assistant reply".into(),
        },
        AssistantHistoryMessage {
            role: AssistantRole::User,
            content: "first follow-up".into(),
        },
        AssistantHistoryMessage {
            role: AssistantRole::User,
            content: "second follow-up".into(),
        },
    ];
    let (_sys, msgs) = build_llm_prompts(&bundle, AssistantAction::Custom, "final question", &history);
    assert_eq!(msgs.first().unwrap().role, "user");
    assert_eq!(msgs.last().unwrap().role, "user");
    for w in msgs.windows(2) {
        assert_ne!(w[0].role, w[1].role, "adjacent roles must alternate!");
    }

    // Anthropic SSE stream parsing (UTF-8 multi-chunk & error handling)
    let sse = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\"}}\n",
        "\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"労働基準法\"}}\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"第39条\"}}\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n",
    );
    assert_eq!(parse_anthropic_sse_bytes(sse.as_bytes()).unwrap(), "労働基準法第39条");

    let sse_err = "data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n";
    let err = parse_anthropic_sse_bytes(sse_err.as_bytes()).unwrap_err();
    assert!(err.contains("Overloaded"));

    // Modality & proviso & keyword extraction helpers
    assert_eq!(detect_modality("使用者は与えなければならない。"), "義務規定");
    assert_eq!(detect_modality("第三者に提供してはならない。"), "禁止規定");
    assert_eq!(detect_modality("第二十七条の規定を準用する。"), "準用・読替え規定");
    let (main_c, prov_c) = split_main_and_proviso("原則として付与する。ただし、事業の正常な運営を妨げる場合はこの限りでない。");
    assert_eq!(main_c, "原則として付与する。");
    assert!(prov_c.unwrap().starts_with("ただし、"));

    let kws = extract_keywords("年次有給休暇の時季変更権と5日取得義務の要件は？");
    assert!(kws.contains(&"五日".to_string()));
    assert!(kws.contains(&"年次有給休暇".to_string()));
    assert!(kws.contains(&"有給休暇".to_string()));
}

fn sample_article_bundle() -> LegalContextBundle {
    let comp = ComparativeService::new(glossary_json_path());
    let parsed = ParsedArticleResult {
        article_num: "第四十二条".into(),
        caption: "仮名加工情報の第三者提供の制限等".into(),
        paragraphs: vec![
            ParsedParagraph {
                line_no: 1,
                para_num: None,
                text: "# 第四十二条（仮名加工情報の第三者提供の制限等）".into(),
                kind: ParagraphKind::Heading,
                ..Default::default()
            },
            ParsedParagraph {
                line_no: 3,
                para_num: Some(1),
                text: "仮名加工情報取扱事業者は、法令に基づく場合を除くほか、仮名加工情報を第三者に提供してはならない。ただし、委託に伴う提供はこの限りでない。".into(),
                kind: ParagraphKind::Paragraph,
                ..Default::default()
            },
            ParsedParagraph {
                line_no: 4,
                para_num: Some(2),
                text: "第二十七条第五項及び第六項の規定は、仮名加工情報の提供を受ける者について準用する。".into(),
                kind: ParagraphKind::Paragraph,
                ..Default::default()
            },
            ParsedParagraph {
                line_no: 5,
                para_num: Some(3),
                text: "第二十三条から第二十五条までの規定は、仮名加工情報取扱事業者による仮名加工情報の取扱いについて準用する。".into(),
                kind: ParagraphKind::Paragraph,
                ..Default::default()
            },
        ],
        definitions_in_article: vec![DefinitionInfo {
            term: "仮名加工情報".into(),
            def_kind: "statutory".into(),
            def_law: "act/2003/057".into(),
            def_file: "art-002.md".into(),
            def_article_num: "第二条".into(),
            def_para: Some(5),
            def_text: "他の情報と照合しない限り特定の個人を識別することができないように個人情報を加工して得られる個人に関する情報をいう。".into(),
            scope: "law".into(),
        }],
        outgoing_refs: vec![],
    };
    let bi = comp.get_bilingual_article("act/2003/057", "art-042.md", "個人情報の保護に関する法律", &parsed);

    let mut junyo_mishiko = HashMap::new();
    junyo_mishiko.insert(
        ("act/2003/057".to_string(), "art-027.md".to_string()),
        Some("2028-07-16".to_string()),
    );

    LegalContextBundle::from_article_parts(ArticleBundleInput {
        law_summary: LawSummary {
            law_path: "act/2003/057".into(),
            kind: "act".into(),
            kind_label: "法律".into(),
            title: "個人情報の保護に関する法律".into(),
            law_num: "平成十五年法律第五十七号".into(),
            latest_in_force: Some("2026-04-01".into()),
            ..Default::default()
        },
        law_path: "act/2003/057".into(),
        file_name: "art-042.md".into(),
        raw_markdown: "# 第四十二条\n\n仮名加工情報取扱事業者は、第三者に提供してはならない。".into(),
        parsed,
        cross_exact_total: 12,
        cross_law_level_total: 45,
        cross_law_incoming: vec![IncomingReference {
            source_law: "cabinet-order/2003/507".into(),
            source_law_title: "個人情報保護法施行令".into(),
            source_file: "art-010.md".into(),
            source_article_num: "第十条".into(),
            line_no: 3,
            snippet: "法第四十二条の規定を準用する".into(),
            is_junyo: true,
            ..Default::default()
        }],
        junyo: Some(ArticleJunyoResponse {
            law_path: "act/2003/057".into(),
            file: "art-042.md".into(),
            article_num: "第四十二条".into(),
            count: 1,
            expansions: vec![JunyoExpansion {
                id: "exp-1".into(),
                source_line_no: 4,
                source_para_num: Some(2),
                source_clause: "第二十七条第五項を準用する".into(),
                target_law: "act/2003/057".into(),
                target_law_title: "個人情報の保護に関する法律".into(),
                target_file: "art-027.md".into(),
                target_article_num: "第二十七条".into(),
                substitutions: vec![JunyoSubstitution {
                    old_text: "個人データ".into(),
                    new_text: "仮名加工情報".into(),
                    ..Default::default()
                }],
                original_text: "個人データの提供".into(),
                expanded_text: "仮名加工情報の提供".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
        junyo_target_mishiko: junyo_mishiko,
        mishiko_change: Some(MishikoChangeInfo {
            status: "M".into(),
            in_force_date: Some("2028-07-16".into()),
            amending_law: Some("令和八年法律第五十六号".into()),
            ..Default::default()
        }),
        mishiko_diff: Some(ArticleDiffResponse {
            law_path: "act/2003/057".into(),
            file: "art-042.md".into(),
            from_label: "現行 (main)".into(),
            to_label: "施行予定 (2028-07-16)".into(),
            stats: DiffStats { added: 2, deleted: 1 },
            rows: vec![DiffRow {
                row_type: DiffRowType::Replace,
                old_line_no: Some(3),
                new_line_no: Some(3),
                old_segments: vec![DiffSegment {
                    op: DiffOp::Delete,
                    text: "法令に基づく場合".into(),
                }],
                new_segments: vec![DiffSegment {
                    op: DiffOp::Insert,
                    text: "法令に基づく場合又は統計作成目的".into(),
                }],
            }],
            ..Default::default()
        }),
        history_total: 2,
        history_revisions: vec![RevisionEntry {
            commit_sha: "abcdef12".into(),
            in_force: Some("2022-04-01".into()),
            amending_laws: vec!["令和二年法律第四十四号".into()],
            lines_added: 10,
            lines_deleted: 2,
            ..Default::default()
        }],
        cases_exact_total: 1,
        cases_law_total: 5,
        top_cases: vec![CaseSummary {
            case_id: "87617".into(),
            court: "最高裁判所第一小法廷".into(),
            court_group: "supreme".into(),
            court_group_label: "最高裁".into(),
            decision_date: Some("2020-03-24".into()),
            case_no: "平成30(受)100".into(),
            case_name: "個人情報損害賠償請求事件".into(),
            ..Default::default()
        }],
        diagnostics: Some(ArticleDiagnosticsResponse {
            law_path: "act/2003/057".into(),
            file: "art-042.md".into(),
            article_num: "第四十二条".into(),
            index_ready: true,
            metrics: ArticleComplexityMetrics {
                char_count: 420,
                paragraph_count: 3,
                max_paren_depth: 2,
                total_parens: 4,
                ref_count: 3,
                unresolved_ref_count: 0,
                complexity_score: 48,
                complexity_grade: ComplexityGrade::B,
            },
            items: vec![DiagnosticItem {
                id: "d1".into(),
                source: DiagnosticSource::Linter,
                severity: DiagnosticSeverity::Warning,
                category: "deep_parens".into(),
                category_label: "括弧ネスト".into(),
                message: "括弧深度2を検出".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
        bilingual: Some(bi),
        ..Default::default()
    })
}

fn sample_case_bundle() -> LegalContextBundle {
    let detail = CaseDetailResponse {
        case: CaseSummary {
            case_id: "87617".into(),
            path: "supreme/2017/87617.txt".into(),
            court: "最高裁判所第二小法廷".into(),
            court_group: "supreme".into(),
            court_group_label: "最高裁".into(),
            decision_date: Some("2017-07-07".into()),
            case_no: "平成27(受)1998".into(),
            case_name: "未払賃金等支払請求事件".into(),
            case_type: "民事".into(),
            decision_type: "判決".into(),
            ..Default::default()
        },
        sections: vec![
            CaseSection { title: "主　文".into(), line_no: 1, level: 1 },
            CaseSection { title: "事案の概要".into(), line_no: 4, level: 1 },
            CaseSection { title: "当裁判所の判断".into(), line_no: 7, level: 1 },
        ],
        lines: vec![
            CaseLine { line_no: 1, text: "主　文".into(), kind: CaseLineKind::Section, spans: vec![] },
            CaseLine { line_no: 2, text: "原判決を破棄する。".into(), kind: CaseLineKind::Paragraph, spans: vec![] },
            CaseLine { line_no: 4, text: "事案の概要".into(), kind: CaseLineKind::Section, spans: vec![] },
            CaseLine { line_no: 5, text: "本件は、年次有給休暇の時季変更権の適法性が争われた事案である。".into(), kind: CaseLineKind::Paragraph, spans: vec![] },
            CaseLine { line_no: 7, text: "当裁判所の判断".into(), kind: CaseLineKind::Section, spans: vec![] },
            CaseLine { line_no: 8, text: "使用者が労基法３９条５項ただし書の時季変更権を行使するには合理的配慮を要すると解するのが相当である。".into(), kind: CaseLineKind::Paragraph, spans: vec![] },
        ],
        cited_statutes: vec![
            CitedStatute {
                text: "労基法３９条５項".into(),
                target_law: Some("act/1947/049".into()),
                target_law_title: Some("労働基準法".into()),
                target_file: Some("art-039.md".into()),
                target_article_num: Some("第三十九条".into()),
                resolved: true,
                occurrences: 3,
                amended_since: true,
                amendment_count_since: 2,
                latest_in_force_date: Some("2019-04-01".into()),
                ..Default::default()
            },
            CitedStatute {
                text: "民法７０９条".into(),
                target_law: Some("act/1896/089".into()),
                target_law_title: Some("民法".into()),
                target_file: Some("art-709.md".into()),
                target_article_num: Some("第七百九条".into()),
                resolved: true,
                occurrences: 1,
                amended_since: false,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    LegalContextBundle::from_case_detail(detail)
}

struct MockSearcher;

impl CorpusSearcher for MockSearcher {
    fn search_statutes(
        &self,
        query: &str,
        _scope: &str,
        _limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<SearchResponse>> + Send + '_>>
    {
        let q = query.to_string();
        Box::pin(async move {
            Some(SearchResponse {
                query: q,
                laws: vec![],
                articles: vec![SearchArticleHit {
                    law_path: "act/1947/049".into(),
                    law_title: "労働基準法".into(),
                    kind_label: "法律".into(),
                    file: "art-039.md".into(),
                    article_num: "第三十九条".into(),
                    caption: "年次有給休暇".into(),
                    snippet: "使用者は<mark>年次有給休暇</mark>を与えなければならない。".into(),
                    has_mishiko: false,
                }],
                cases: vec![],
            })
        })
    }

    fn search_cases(
        &self,
        _query: &str,
        _limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<CaseSearchHit>> + Send + '_>> {
        Box::pin(async move {
            vec![CaseSearchHit {
                case_id: "97313".into(),
                path: "supreme/2025/97313.txt".into(),
                court: "最高裁判所大法廷".into(),
                court_group: "supreme".into(),
                court_group_label: "最高裁".into(),
                decision_date: Some("2025-05-01".into()),
                case_no: "令和5(オ)100".into(),
                case_name: "重要憲法事件".into(),
                case_type: "行政".into(),
                snippet: "<mark>違憲</mark>審査基準".into(),
                cited_count: 5,
            }]
        })
    }
}

#[tokio::test]
async fn test_local_rag_synthesis_all_actions_article_case_corpus_and_prompt_cap() {
    let svc = AssistantService::new();
    let art_bundle = sample_article_bundle();
    let case_bundle = sample_case_bundle();
    let searcher = MockSearcher;

    // Context prompt check
    let cp = svc.context_prompt_from_bundle(&art_bundle);
    assert_eq!(cp.char_count as usize, cp.prompt_text.chars().count());
    assert!(cp.char_count > 200 && (cp.char_count as usize) <= MAX_PROMPT_CHARS);
    assert!(cp.prompt_text.contains("仮名加工情報"));
    assert!(cp.prompt_text.contains("2028-07-16"));
    assert!(cp.prompt_text.contains("準用・読替えマクロ展開"));

    // Prompt 12,000 char hard cap verification
    let huge_input = ArticleBundleInput {
        law_summary: LawSummary {
            law_path: "act/2003/057".into(),
            title: "テスト法".into(),
            ..Default::default()
        },
        law_path: "act/2003/057".into(),
        file_name: "art-001.md".into(),
        raw_markdown: "あ".repeat(20_000),
        ..Default::default()
    };
    let huge_bundle = LegalContextBundle::from_article_parts(huge_input);
    assert!(huge_bundle.prompt_text.chars().count() <= MAX_PROMPT_CHARS);

    // Article: explain
    let r_exp = svc
        .chat_with_bundle(
            &art_bundle,
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_exp.provider_used, "local");
    assert!(r_exp.fallback_notice.is_none());
    assert!(r_exp.answer_markdown.contains("条文の骨子"));
    assert!(r_exp.answer_markdown.contains("ただし書"));
    assert!(r_exp.answer_markdown.contains("仮名加工情報"));
    assert!(r_exp.answer_markdown.contains("準用・読替え展開"));
    assert!(r_exp.answer_markdown.contains("可読性・構造診断"));

    // Article: amendment_impact
    let r_imp = svc
        .chat_with_bundle(
            &art_bundle,
            &AssistantChatRequest {
                action: AssistantAction::AmendmentImpact,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert!(r_imp.answer_markdown.contains("2028-07-16"));
    assert!(r_imp.answer_markdown.contains("令和八年法律第五十六号"));
    assert!(r_imp.answer_markdown.contains("準用元にも未施行改正あり"));
    assert!(r_imp.answer_markdown.contains("実務チェックリスト"));

    // Article: case_summary
    let r_cs = svc
        .chat_with_bundle(
            &art_bundle,
            &AssistantChatRequest {
                action: AssistantAction::CaseSummary,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert!(r_cs.answer_markdown.contains("最高裁"));

    // Article: translate_en
    let r_en = svc
        .chat_with_bundle(
            &art_bundle,
            &AssistantChatRequest {
                action: AssistantAction::TranslateEn,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert!(r_en.answer_markdown.contains("公式・収録対訳あり"));
    assert!(r_en.answer_markdown.contains("MOJ Legal Glossary"));

    // Article: custom with cross-corpus search
    let r_cust = svc
        .chat_with_bundle(
            &art_bundle,
            &AssistantChatRequest {
                action: AssistantAction::Custom,
                question: "仮名加工情報の第三者提供制限と改正予定は？".into(),
                ..Default::default()
            },
            &searcher,
        )
        .await;
    assert!(r_cust.answer_markdown.contains("第1項"));
    assert!(r_cust.answer_markdown.contains("未施行改正あり"));
    assert!(r_cust.answer_markdown.contains("横断検索"));
    assert!(r_cust
        .citations
        .iter()
        .any(|c| c.badge.as_deref() == Some("検索ヒット")));

    // Case: case_summary, explain, amendment_impact, translate_en, custom
    let c_sum = svc
        .chat_with_bundle(
            &case_bundle,
            &AssistantChatRequest {
                target_kind: TargetKind::Case,
                action: AssistantAction::CaseSummary,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert!(c_sum.answer_markdown.contains("3行エグゼクティブ・サマリー"));
    assert!(c_sum.answer_markdown.contains("労基法３９条５項"));
    assert!(c_sum.answer_markdown.contains("2019-04-01"));
    assert!(c_sum
        .citations
        .iter()
        .any(|c| c.badge.as_deref() == Some("判決後改正あり")));

    let c_exp = svc
        .chat_with_bundle(
            &case_bundle,
            &AssistantChatRequest {
                target_kind: TargetKind::Case,
                action: AssistantAction::Explain,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert!(c_exp.answer_markdown.contains("法的規範・判断基準"));

    let c_imp = svc
        .chat_with_bundle(
            &case_bundle,
            &AssistantChatRequest {
                target_kind: TargetKind::Case,
                action: AssistantAction::AmendmentImpact,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert!(c_imp.answer_markdown.contains("判決後に改正された引用条文"));

    let c_en = svc
        .chat_with_bundle(
            &case_bundle,
            &AssistantChatRequest {
                target_kind: TargetKind::Case,
                action: AssistantAction::TranslateEn,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert!(c_en.answer_markdown.contains("Supreme Court of Japan"));

    // Corpus-wide custom Q&A
    let corpus_bundle = LegalContextBundle::corpus("年次有給休暇");
    let r_corp = svc
        .chat_with_bundle(
            &corpus_bundle,
            &AssistantChatRequest {
                action: AssistantAction::Custom,
                question: "年次有給休暇".into(),
                ..Default::default()
            },
            &searcher,
        )
        .await;
    assert_eq!(r_corp.context_title, "法令・判例コーパス横断検索");
    assert!(r_corp.answer_markdown.contains("労働基準法 第三十九条"));
    assert!(r_corp.citations.len() >= 2);
}

#[tokio::test]
async fn test_live_anthropic_sse_temperature_omit_retry_and_fallback() {
    #[derive(Clone, Default)]
    struct MockLlmState {
        captured_payloads: Arc<Mutex<Vec<Value>>>,
        force_fail: Arc<Mutex<bool>>,
    }

    let st = MockLlmState::default();

    let app = Router::new()
        .route(
            "/v1/models",
            get(|headers: HeaderMap| async move {
                let key = headers
                    .get("x-api-key")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if key.starts_with("sk-ant-oat") {
                    return (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({"error": {"type": "authentication_error", "message": "invalid x-api-key"}})),
                    );
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "data": [
                            {"id": "claude-sonnet-4-6"},
                            {"id": "claude-opus-5-5"}
                        ]
                    })),
                )
            }),
        )
        .route(
            "/v1/messages",
            post(|State(state): State<MockLlmState>, headers: HeaderMap, Json(payload): Json<Value>| async move {
                state.captured_payloads.lock().push(payload.clone());
                let key = headers
                    .get("x-api-key")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if *state.force_fail.lock() {
                    return Response::builder()
                        .status(StatusCode::INTERNAL_SERVER_ERROR)
                        .header("content-type", "application/json")
                        .body(Body::from(format!(
                            r#"{{"error":{{"message":"boom with secret {key}"}}}}"#
                        )))
                        .unwrap();
                }
                let model = payload["model"].as_str().unwrap_or("");
                let has_temp = payload.as_object().map(|o| o.contains_key("temperature")).unwrap_or(false);

                // Simulate a future Claude model rejecting `temperature` with HTTP 400
                if model == "claude-future-x" && has_temp {
                    return Response::builder()
                        .status(StatusCode::BAD_REQUEST)
                        .header("content-type", "application/json")
                        .body(Body::from(
                            r#"{"error":{"type":"invalid_request_error","message":"`temperature` is deprecated for this model."}}"#,
                        ))
                        .unwrap();
                }

                // Stream genuine Anthropic SSE events (with Japanese text split across chunks!)
                let reply_text = if model == "claude-opus-5-5" {
                    assert!(!has_temp, "claude-opus-5-5 must omit temperature proactively!");
                    "Opus 5.5 ストリーム回答"
                } else {
                    "Claude SSE 解説成功"
                };
                let chunks: Vec<Result<Vec<u8>, std::io::Error>> = vec![
                    Ok(b"event: message_start\ndata: {\"type\":\"message_start\"}\n\n".to_vec()),
                    Ok(format!(
                        "event: content_block_delta\ndata: {{\"type\":\"content_block_delta\",\"delta\":{{\"type\":\"text_delta\",\"text\":\"{reply_text}\"}}}}\n\n"
                    )
                    .into_bytes()),
                    Ok(b"event: message_stop\ndata: {\"type\":\"message_stop\"}\n".to_vec()),
                ];
                let body_stream = futures::stream::iter(chunks);
                Response::builder()
                    .status(StatusCode::OK)
                    .header("content-type", "text/event-stream")
                    .body(Body::from_stream(body_stream))
                    .unwrap()
            }),
        )
        .route(
            "/api/tags",
            get(|| async {
                Json(json!({
                    "models": [{"name": "qwen3:14b"}, {"name": "gemma3:12b"}]
                }))
            }),
        )
        .route(
            "/api/chat",
            post(|| async {
                Json(json!({
                    "message": {"content": "## Ollama 回答\n年次有給休暇の解説です。"}
                }))
            }),
        )
        .with_state(st.clone());

    let mock_base = spawn_mock_server(app).await;
    let svc = AssistantService::new();

    // 1) SSRF / bad URL / bad temperature rejected with 400
    for bad_url in [
        "file:///etc/passwd",
        "http://169.254.169.254/latest/meta-data",
        "http://metadata.google.internal/v1",
        "http://user:pass@example.com/v1",
    ] {
        let res = svc
            .update_config(&AssistantConfigRequest {
                provider: AssistantProvider::OpenaiCompat,
                base_url: bad_url.into(),
                ..Default::default()
            })
            .await;
        assert!(matches!(res, Err(AppError::BadRequest(_))), "must reject {bad_url}");
    }
    assert!(matches!(
        svc.update_config(&AssistantConfigRequest {
            provider: AssistantProvider::Local,
            temperature: 2.5,
            ..Default::default()
        })
        .await,
        Err(AppError::BadRequest(_))
    ));

    // 2) Configure Anthropic with pasted messy key -> sanitized & masked hint, never leaked
    let secret = "sk-ant-api03-secret-token-9999";
    let status = svc
        .update_config(&AssistantConfigRequest {
            provider: AssistantProvider::Anthropic,
            model: "claude-opus-5-5".into(),
            base_url: mock_base.clone(),
            api_key: Some(format!("  '{secret}\n'  ")),
            temperature: 0.4,
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(status.has_api_key);
    assert!(status.configured_providers.contains(&"anthropic".to_string()));
    assert_eq!(
        status.api_key_hints.get("anthropic").map(String::as_str),
        Some("sk-ant-•••9999")
    );
    assert!(!serde_json::to_string(&status).unwrap().contains(secret));

    // 3) `test_provider` for Anthropic (valid key + OAuth key hint)
    let t_ok = svc
        .test_provider(&AssistantConfigRequest {
            provider: AssistantProvider::Anthropic,
            model: "claude-opus-5-5".into(),
            base_url: mock_base.clone(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(t_ok.ok);
    assert!(t_ok.available_models.contains(&"claude-sonnet-4-6".to_string()));

    let oat_secret = "sk-ant-oat01-oauth-secret-12345";
    let t_oat = svc
        .test_provider(&AssistantConfigRequest {
            provider: AssistantProvider::Anthropic,
            model: "claude-sonnet-4-6".into(),
            base_url: mock_base.clone(),
            api_key: Some(oat_secret.into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(!t_oat.ok);
    assert!(t_oat.message.contains("OAuth"));
    assert!(!t_oat.message.contains(oat_secret));

    // 4) Live Anthropic SSE chat with `claude-opus-5-5` (temperature omitted proactively)
    let bundle = sample_article_bundle();
    let r_opus5 = svc
        .chat_with_bundle(
            &bundle,
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_opus5.provider_used, "anthropic");
    assert_eq!(r_opus5.model_used, "claude-opus-5-5");
    assert!(r_opus5.fallback_notice.is_none());
    assert_eq!(r_opus5.answer_markdown, "Opus 5.5 ストリーム回答");

    // 5) Live Anthropic HTTP 400 temperature retry on unknown future model
    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Anthropic,
        model: "claude-future-x".into(),
        base_url: mock_base.clone(),
        api_key: None, // preserves stored key!
        temperature: 0.3,
        ..Default::default()
    })
    .await
    .unwrap();
    let r_retry = svc
        .chat_with_bundle(
            &bundle,
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_retry.provider_used, "anthropic");
    assert_eq!(r_retry.answer_markdown, "Claude SSE 解説成功");
    {
        let payloads = st.captured_payloads.lock();
        // Payload 0 = opus-5-5 (no temp), Payload 1 = future-x (with temp -> 400), Payload 2 = future-x retry (no temp -> 200)
        assert_eq!(payloads.len(), 3);
        assert!(payloads[0].get("temperature").is_none());
        assert!(payloads[1].get("temperature").is_some());
        assert!(payloads[2].get("temperature").is_none());
    }

    // 6) Graceful automatic fallback to local RAG with secret redaction on upstream 500
    *st.force_fail.lock() = true;
    let r_fb = svc
        .chat_with_bundle(
            &bundle,
            &AssistantChatRequest {
                action: AssistantAction::AmendmentImpact,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_fb.provider_used, "local");
    assert_eq!(r_fb.model_used, "grounded-rag-v1");
    let notice = r_fb.fallback_notice.as_deref().unwrap();
    assert!(notice.contains("自動フォールバック"));
    assert!(!notice.contains(secret), "secret MUST be redacted from fallback_notice!");
    assert!(r_fb.answer_markdown.contains("2028-07-16"));

    // 7) Live Ollama test & chat (loopback no_proxy)
    let ol_test = svc
        .test_provider(&AssistantConfigRequest {
            provider: AssistantProvider::Ollama,
            base_url: mock_base.clone(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(ol_test.ok);
    assert!(ol_test.available_models.contains(&"qwen3:14b".to_string()));

    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Ollama,
        model: "qwen3:14b".into(),
        base_url: mock_base.clone(),
        ..Default::default()
    })
    .await
    .unwrap();
    let r_ol = svc
        .chat_with_bundle(
            &bundle,
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_ol.provider_used, "ollama");
    assert!(r_ol.answer_markdown.contains("Ollama 回答"));
}

#[tokio::test]
async fn test_live_openai_temp_retry_gemini_header_and_key_clearing() {
    let openai_payloads: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let gemini_seen_key: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let gemini_seen_uri: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    let op_c = openai_payloads.clone();
    let gk_c = gemini_seen_key.clone();
    let gu_c = gemini_seen_uri.clone();

    let app = Router::new()
        .route(
            "/v1/models",
            get(|| async {
                Json(json!({
                    "data": [{"id": "gpt-6.2-sol"}, {"id": "gpt-6.2-astra"}]
                }))
            }),
        )
        .route(
            "/v1/chat/completions",
            post(move |headers: HeaderMap, Json(payload): Json<Value>| {
                let captured = op_c.clone();
                async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    assert_eq!(auth, "Bearer sk-openai-test-12345");
                    captured.lock().push(payload.clone());
                    if payload.get("temperature").is_some() {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"error": {"message": "temperature unsupported for reasoning model"}})),
                        );
                    }
                    (
                        StatusCode::OK,
                        Json(json!({
                            "choices": [{"message": {"content": "OpenAI 互換モデルによる解説です。"}}]
                        })),
                    )
                }
            }),
        )
        .route(
            "/v1beta/models",
            get(|headers: HeaderMap| async move {
                let k = headers
                    .get("x-goog-api-key")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                assert_eq!(k, "AIza-fake-gemini-key-9999");
                Json(json!({
                    "models": [
                        {"name": "models/gemini-4-neon", "supportedGenerationMethods": ["generateContent"]},
                        {"name": "models/embedding-001", "supportedGenerationMethods": ["embedContent"]}
                    ]
                }))
            }),
        )
        .route(
            "/v1beta/models/{model_action}",
            post(move |uri: axum::http::Uri, headers: HeaderMap, Json(_payload): Json<Value>| {
                let gk = gk_c.clone();
                let gu = gu_c.clone();
                async move {
                    *gk.lock() = headers
                        .get("x-goog-api-key")
                        .and_then(|v| v.to_str().ok())
                        .map(String::from);
                    *gu.lock() = Some(uri.to_string());
                    Json(json!({
                        "candidates": [{"content": {"parts": [{"text": "Gemini による民法709条解説です。"}]}}]
                    }))
                }
            }),
        );

    let mock_base = spawn_mock_server(app).await;
    let svc = AssistantService::new();
    let bundle = sample_article_bundle();

    // 1) OpenAI compat: test_provider + chat with HTTP 400 temperature retry
    let op_test = svc
        .test_provider(&AssistantConfigRequest {
            provider: AssistantProvider::OpenaiCompat,
            base_url: format!("{mock_base}/v1"),
            api_key: Some("sk-openai-test-12345".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(op_test.ok);
    assert!(op_test.available_models.contains(&"gpt-6.2-sol".to_string()));

    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::OpenaiCompat,
        model: "gpt-6.2-sol".into(),
        base_url: format!("{mock_base}/v1"),
        api_key: Some("sk-openai-test-12345".into()),
        temperature: 0.2,
        ..Default::default()
    })
    .await
    .unwrap();
    let r_op = svc
        .chat_with_bundle(
            &bundle,
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_op.provider_used, "openai_compat");
    assert_eq!(r_op.answer_markdown, "OpenAI 互換モデルによる解説です。");
    assert_eq!(openai_payloads.lock().len(), 2);
    assert!(openai_payloads.lock()[0].get("temperature").is_some());
    assert!(openai_payloads.lock()[1].get("temperature").is_none());

    // 2) Gemini: key passed via x-goog-api-key header, NEVER in URL
    let g_key = "AIza-fake-gemini-key-9999";
    let g_test = svc
        .test_provider(&AssistantConfigRequest {
            provider: AssistantProvider::Gemini,
            base_url: mock_base.clone(),
            api_key: Some(g_key.into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(g_test.ok);
    assert_eq!(g_test.available_models, vec!["gemini-4-neon".to_string()]);

    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Gemini,
        model: "gemini-4-neon".into(),
        base_url: mock_base.clone(),
        api_key: Some(g_key.into()),
        temperature: 0.2,
        ..Default::default()
    })
    .await
    .unwrap();
    let r_gem = svc
        .chat_with_bundle(
            &bundle,
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_gem.provider_used, "gemini");
    assert_eq!(r_gem.answer_markdown, "Gemini による民法709条解説です。");
    assert_eq!(gemini_seen_key.lock().as_deref(), Some(g_key));
    assert!(!gemini_seen_uri.lock().as_deref().unwrap().contains(g_key));

    // 3) Clearing stored API key via `api_key: Some("")`
    let cleared = svc
        .update_config(&AssistantConfigRequest {
            provider: AssistantProvider::Gemini,
            model: "gemini-4-neon".into(),
            base_url: mock_base.clone(),
            api_key: Some(String::new()),
            temperature: 0.2,
            ..Default::default()
        })
        .await
        .unwrap();
    // If no env var GEMINI_API_KEY/GOOGLE_API_KEY is set, has_api_key must be false
    if std::env::var("GEMINI_API_KEY").unwrap_or_default().trim().is_empty()
        && std::env::var("GOOGLE_API_KEY").unwrap_or_default().trim().is_empty()
    {
        assert!(!cleared.has_api_key);
    }
}

// ===========================================================================
// 4. Real `data/japan-law` End-to-End Integration (Compliance + Bilingual + Assistant)
// ===========================================================================

#[tokio::test]
async fn test_real_japan_law_repo_compliance_bilingual_and_assistant() {
    let repo_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../data/japan-law");
    if !repo_dir.join("act/1947/049/art-039.md").is_file() {
        eprintln!("Skipping real repo integration test: japan-law repo not found");
        return;
    }

    let git = Arc::new(GitService::new(&repo_dir));
    let catalog = LawCatalog::load(&repo_dir, git);
    let parser_catalog = build_parser_catalog_index(&catalog);
    let resolver = CaselawCitationResolver::new(parser_catalog.clone());
    let comp_svc = ComparativeService::new(glossary_json_path());
    let compliance_svc = ComplianceService::new();
    let assistant_svc = AssistantService::new();

    // 1) All 7 comparative presets point to real existing JP statutory files
    for p in comparative_presets() {
        assert!(
            repo_dir.join(&p.jp_law_path).join(&p.jp_file).is_file(),
            "missing JP file for preset {}",
            p.id
        );
    }

    // 2) Real bilingual alignment on flagship curated art-039.md and non-curated art-037.md
    let raw_39 = catalog
        .read_article_file("act/1947/049", "art-039.md")
        .unwrap();
    let bi_39 = comp_svc.get_bilingual_article_from_markdown(
        "act/1947/049",
        "art-039.md",
        &raw_39,
        "労働基準法",
    );
    assert!(bi_39.has_official_translation);
    assert_eq!(bi_39.law_title_en.as_deref(), Some("Labor Standards Act"));
    assert_eq!(bi_39.article_num_en.as_deref(), Some("Article 39"));
    assert!(bi_39.pairs.len() >= 15);
    assert!(bi_39.pairs.iter().all(|p| p.en_text.is_some()));
    assert!(bi_39.glossary_terms.len() >= 20);

    let raw_37 = catalog
        .read_article_file("act/1947/049", "art-037.md")
        .unwrap();
    let bi_37 = comp_svc.get_bilingual_article_from_markdown(
        "act/1947/049",
        "art-037.md",
        &raw_37,
        "労働基準法",
    );
    assert!(!bi_37.has_official_translation);
    assert_eq!(bi_37.article_num_en.as_deref(), Some("Article 37"));
    assert!(bi_37.glossary_terms.len() >= 15);

    // 3) Compliance check across ALL 3 presets against real 8,999 laws + 707 mishiko laws!
    for preset in compliance_svc.get_presets().presets {
        let res = compliance_svc
            .check_document(
                &ComplianceCheckRequest {
                    text: preset.text.clone(),
                    title: preset.title.clone(),
                    max_laws: 20,
                },
                &catalog,
                &resolver,
            )
            .unwrap();
        assert!(
            res.summary.total_findings >= 3,
            "preset {} should match >= 3 statutes",
            preset.id
        );
        assert!(
            res.summary.high_risk + res.summary.medium_risk >= 1,
            "preset {} should hit at least 1 real mishiko alert",
            preset.id
        );
    }

    // 4) Live AssistantService on real APPI art-042.md (mishiko + 6 junyo) & LSA art-039.md (time-travel)
    let deps = LiveAssistantDeps {
        pool: None,
        catalog: &catalog,
        parser_catalog: &parser_catalog,
        comparative: Some(&comp_svc),
        caselaw_repo_dir: &repo_dir,
        citation_resolver: &resolver,
    };

    let r_appi = assistant_svc
        .chat(
            &deps,
            &AssistantChatRequest {
                target_kind: TargetKind::Article,
                law_path: Some("act/2003/057".into()),
                file: Some("art-042.md".into()),
                action: AssistantAction::AmendmentImpact,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(r_appi.provider_used, "local");
    assert!(r_appi.answer_markdown.contains("2028-07-16"));
    assert!(r_appi.answer_markdown.contains("準用"));
    assert!(r_appi.context_badges.iter().any(|b| b.contains("未施行改正")));
    assert!(r_appi.context_badges.iter().any(|b| b.contains("準用 6件")));
    assert!(r_appi.citations.iter().any(|c| c.badge.as_deref() == Some("準用元")));

    let r_hist = assistant_svc
        .chat(
            &deps,
            &AssistantChatRequest {
                target_kind: TargetKind::Article,
                law_path: Some("act/1947/049".into()),
                file: Some("art-039.md".into()),
                as_of_date: Some("2018-04-01".into()),
                action: AssistantAction::Explain,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(r_hist.context_badges.iter().any(|b| b.contains("2018-04-01")));
    assert!(r_hist.answer_markdown.contains("2018-04-01"));

    let cp = assistant_svc
        .build_context_prompt(
            &deps,
            &AssistantContextPromptRequest {
                target_kind: TargetKind::Article,
                law_path: Some("act/2003/057".into()),
                file: Some("art-042.md".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(cp.char_count > 500 && (cp.char_count as usize) <= MAX_PROMPT_CHARS);
    assert!(cp.prompt_text.contains("仮名加工情報"));

    // 5) Security: traversal & invalid inputs -> 400; nonexistent article -> 404
    let r_trav = assistant_svc
        .chat(
            &deps,
            &AssistantChatRequest {
                target_kind: TargetKind::Article,
                law_path: Some("../../etc".into()),
                file: Some("passwd.md".into()),
                action: AssistantAction::Explain,
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(r_trav, Err(AppError::BadRequest(_))));

    let r_404 = assistant_svc
        .chat(
            &deps,
            &AssistantChatRequest {
                target_kind: TargetKind::Article,
                law_path: Some("act/1947/049".into()),
                file: Some("art-99999.md".into()),
                action: AssistantAction::Explain,
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(r_404, Err(AppError::NotFound(_))));
}

#[tokio::test]
async fn test_live_postgres_prewarmed_global_law_and_assistant_case_87617() {
    let Ok(db_url) = lawide_db::resolve_safe_test_database_url() else {
        eprintln!("Skipping live Postgres test: LAWIDE_TEST_DATABASE_URL not set to a dedicated test DB");
        return;
    };
    let Ok(pool) = lawide_db::create_pool(&db_url).await else {
        eprintln!("Skipping live Postgres test: DB unreachable at {db_url}");
        return;
    };

    // 1) Verify ALL 7 flagship comparative presets hit pre-warmed PostgreSQL `global_law_cache`!
    let comp_svc = ComparativeService::new(glossary_json_path());
    for preset in comparative_presets() {
        let res = comp_svc
            .get_provision(Some(&pool), &preset.foreign_provision_path, None)
            .await
            .unwrap();
        assert!(
            res.cached,
            "preset {} should hit pre-warmed Postgres global_law_cache",
            preset.id
        );
        assert!(res.offline_error.is_none());
        assert!(res.raw_text.len() > 100);
        assert!(res.lines.len() >= 3);
    }

    // 2) Live Postgres AssistantService on real case 87617 + PGroonga custom Q&A on art-039.md
    let repo_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../data/japan-law");
    let caselaw_dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../data/japan-law-caselaw");
    if !repo_dir.join("act/1947/049/art-039.md").is_file() || !caselaw_dir.is_dir() {
        return;
    }

    let git = Arc::new(GitService::new(&repo_dir));
    let catalog = LawCatalog::load(&repo_dir, git);
    let parser_catalog = build_parser_catalog_index(&catalog);
    let resolver = CaselawCitationResolver::new(parser_catalog.clone());
    let assistant_svc = AssistantService::new();
    let deps = LiveAssistantDeps {
        pool: Some(&pool),
        catalog: &catalog,
        parser_catalog: &parser_catalog,
        comparative: Some(&comp_svc),
        caselaw_repo_dir: &caselaw_dir,
        citation_resolver: &resolver,
    };

    // Judgment 87617 `case_summary` with real batched `amended_since` detection!
    let c_sum = assistant_svc
        .chat(
            &deps,
            &AssistantChatRequest {
                target_kind: TargetKind::Case,
                case_id: Some("87617".into()),
                action: AssistantAction::CaseSummary,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(c_sum.answer_markdown.contains("3行エグゼクティブ・サマリー"));
    assert!(c_sum.answer_markdown.contains("判決後改正"));
    assert!(c_sum.answer_markdown.contains("2019-04-01"));
    assert!(c_sum
        .citations
        .iter()
        .any(|c| c.badge.as_deref() == Some("判決後改正あり")
            && c.law_path.as_deref() == Some("act/1947/049")));

    // Article `act/1947/049/art-039.md` `custom` Q&A with live PGroonga search!
    let a_cust = assistant_svc
        .chat(
            &deps,
            &AssistantChatRequest {
                target_kind: TargetKind::Article,
                law_path: Some("act/1947/049".into()),
                file: Some("art-039.md".into()),
                action: AssistantAction::Custom,
                question: "年次有給休暇の時季変更権と5日取得義務の要件は？".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(a_cust.answer_markdown.contains("第7項") || a_cust.answer_markdown.contains("五日"));
    assert!(a_cust.answer_markdown.contains("横断検索"));
    assert!(a_cust.citations.len() >= 5);

    // Corpus-wide PGroonga Q&A with no target
    let corp = assistant_svc
        .chat(
            &deps,
            &AssistantChatRequest {
                target_kind: TargetKind::Article,
                action: AssistantAction::Custom,
                question: "不法行為による損害賠償".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(corp.context_title, "法令・判例コーパス横断検索");
    assert!(!corp.citations.is_empty());

    // Clean up auto-persisted chat sessions created by this live DB test
    for sid in [c_sum.session_id, a_cust.session_id, corp.session_id]
        .into_iter()
        .flatten()
    {
        let _ = assistant_svc.delete_session(&pool, &sid).await;
    }
}

#[tokio::test]
async fn test_outbound_https_with_custom_ca_bundle() {
    // If SSL_CERT_FILE is present in the environment, verify it actually loads >= 1 certificate
    if let Ok(path) = std::env::var("SSL_CERT_FILE") {
        if std::path::Path::new(path.trim()).is_file() {
            assert!(
                !lawide_ai::http_client::load_extra_ca_certs().is_empty(),
                "SSL_CERT_FILE should yield at least 1 parsed root certificate"
            );
        }
    }

    // Verify live uncached HTTPS search against global-law.lexifina.com succeeds behind proxy CA!
    let comp = ComparativeService::new(glossary_json_path());
    let resp = comp
        .search_global_law(None, "fair use", "united-states", 5)
        .await
        .unwrap();
    assert!(
        resp.offline_error.is_none(),
        "live HTTPS search should succeed behind custom CA: {:?}",
        resp.offline_error
    );
    assert!(
        !resp.items.is_empty(),
        "live search for 'fair use' should return statutory hits"
    );
    assert!(
        resp.items
            .iter()
            .any(|it| it.path == "united-states/federal/usc/title-17/107.md"),
        "expected 17 U.S.C. § 107 in live search hits: {:?}",
        resp.items
    );

    // Verify AssistantService::test_provider reaches Anthropic HTTPS endpoint (HTTP 401, NOT TLS failure)
    let assistant = AssistantService::new();
    let t = assistant
        .test_provider(&AssistantConfigRequest {
            provider: AssistantProvider::Anthropic,
            model: "claude-sonnet-4-6".into(),
            api_key: Some("sk-ant-api03-invalid-test-key-0000".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(!t.ok);
    assert!(
        t.message.contains("401"),
        "expected live HTTP 401 from Anthropic (not TLS handshake error), got: {}",
        t.message
    );
}

// ===========================================================================
// 5. Wave 5: AES-256-GCM Encrypted Config, Chat Sessions, Deep Thinking & SSE
// ===========================================================================

#[test]
fn test_aes256_gcm_crypto_and_master_keyfile_roundtrip() {
    let key_a = [0x42u8; 32];
    let key_b = [0x99u8; 32];
    let secret = "sk-ant-api03-ultra-secret-legal-key-1234";

    let enc1 = encrypt_secret_with_key(&key_a, secret).unwrap();
    let enc2 = encrypt_secret_with_key(&key_a, secret).unwrap();
    assert!(enc1.starts_with("v1:"));
    assert_ne!(enc1, enc2, "random 96-bit nonces must yield distinct ciphertexts");
    assert!(!enc1.contains(secret));

    assert_eq!(decrypt_secret_with_key(&key_a, &enc1).unwrap(), secret);
    assert_eq!(decrypt_secret_with_key(&key_a, &enc2).unwrap(), secret);
    // Also accepts raw base64 without v1: prefix
    assert_eq!(
        decrypt_secret_with_key(&key_a, enc1.strip_prefix("v1:").unwrap()).unwrap(),
        secret
    );
    // Wrong key or tampered ciphertext must fail cleanly
    assert!(decrypt_secret_with_key(&key_b, &enc1).is_err());
    let mut tampered = enc1.clone();
    tampered.push('A');
    assert!(decrypt_secret_with_key(&key_a, &tampered).is_err());

    // Keyfile auto-creation with 0600 permissions & deterministic reload
    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join(".lawide-master.key");
    assert!(!key_path.exists());
    let k1 = load_or_create_master_key_at(&key_path).unwrap();
    assert!(key_path.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&key_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "master key file must be chmod 0600");
    }
    let k2 = load_or_create_master_key_at(&key_path).unwrap();
    assert_eq!(k1, k2);
}

#[tokio::test]
async fn test_postgres_encrypted_config_persistence_roundtrip() {
    let Ok(db_url) = lawide_db::resolve_safe_test_database_url() else {
        eprintln!("Skipping destructive AI config test: LAWIDE_TEST_DATABASE_URL not set to a dedicated test DB");
        return;
    };
    let Ok(pool) = lawide_db::create_pool(&db_url).await else {
        eprintln!("Skipping live Postgres AI config test: DB unreachable at {db_url}");
        return;
    };

    // Clean any existing test row before starting
    let _ = sqlx::query("DELETE FROM ai_provider_configs WHERE id = 'global'")
        .execute(&pool)
        .await;

    let secret = "sk-ant-api03-persist-roundtrip-7777";
    let svc1 = AssistantService::new();

    // Reject invalid thinking_mode with HTTP 400
    let bad_mode = svc1
        .update_config_persisted(
            &pool,
            Some("test-user-wave5"),
            &AssistantConfigRequest {
                provider: AssistantProvider::Local,
                thinking_mode: Some("turbo_invalid".into()),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(bad_mode, Err(AppError::BadRequest(_))));

    // Persist Anthropic config + encrypted key + deep thinking mode
    let st1 = svc1
        .update_config_persisted(
            &pool,
            Some("test-user-wave5"),
            &AssistantConfigRequest {
                provider: AssistantProvider::Anthropic,
                model: "claude-sonnet-4-6".into(),
                base_url: "https://api.anthropic.com".into(),
                api_key: Some(secret.into()),
                temperature: 0.35,
                thinking_mode: Some("deep".into()),
            },
        )
        .await
        .unwrap();
    assert!(st1.persisted);
    assert_eq!(st1.thinking_mode, "deep");
    assert_eq!(st1.active_provider, AssistantProvider::Anthropic);
    assert_eq!(
        st1.api_key_hints.get("anthropic").map(String::as_str),
        Some("sk-ant-•••7777")
    );

    // Verify DB stores AES-256-GCM ciphertext, NEVER plaintext!
    let raw_enc: Value =
        sqlx::query_scalar("SELECT api_keys_enc FROM ai_provider_configs WHERE id = 'global'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let enc_str = raw_enc.get("anthropic").and_then(|v| v.as_str()).unwrap();
    assert!(enc_str.starts_with("v1:"));
    assert!(!enc_str.contains(secret));

    // Simulate full server restart with fresh AssistantService::new() + load_from_db
    let svc2 = AssistantService::new();
    let loaded = svc2.load_from_db(&pool).await.unwrap();
    assert!(loaded);
    assert_eq!(svc2.active_thinking_mode(), ThinkingMode::Deep);
    assert_eq!(svc2.get_effective_api_key(AssistantProvider::Anthropic), secret);
    let st2 = svc2.get_status().await;
    assert!(st2.persisted);
    assert_eq!(st2.active_provider, AssistantProvider::Anthropic);
    assert_eq!(st2.active_model, "claude-sonnet-4-6");
    assert_eq!(st2.thinking_mode, "deep");
    assert_eq!(
        st2.api_key_hints.get("anthropic").map(String::as_str),
        Some("sk-ant-•••7777")
    );

    // Clean up test row
    let _ = sqlx::query("DELETE FROM ai_provider_configs WHERE id = 'global'")
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn test_postgres_chat_sessions_crud_archive_pin_and_stream_persistence() {
    let Ok(db_url) = lawide_db::resolve_safe_test_database_url() else {
        eprintln!("Skipping Postgres chat sessions test: LAWIDE_TEST_DATABASE_URL not set to a dedicated test DB");
        return;
    };
    let Ok(pool) = lawide_db::create_pool(&db_url).await else {
        eprintln!("Skipping live Postgres chat sessions test: DB unreachable at {db_url}");
        return;
    };

    let svc = Arc::new(AssistantService::new());
    let uid = format!("wave5-test-user-{}", uuid::Uuid::new_v4());

    // 1) Create two sessions linked to different projects
    let s1 = svc
        .create_session(
            &pool,
            Some(&uid),
            &ChatSessionCreateRequest {
                project_id: Some("proj-alpha".into()),
                title: Some("労働基準法 第39条 リサーチ".into()),
                target_kind: "article".into(),
                law_path: Some("act/1947/049".into()),
                file: Some("art-039.md".into()),
                case_id: None,
            },
        )
        .await
        .unwrap();
    let s2 = svc
        .create_session(
            &pool,
            Some(&uid),
            &ChatSessionCreateRequest {
                project_id: Some("proj-beta".into()),
                title: Some("個人情報保護法 改正チェック".into()),
                target_kind: "article".into(),
                law_path: Some("act/2003/057".into()),
                file: Some("art-042.md".into()),
                case_id: None,
            },
        )
        .await
        .unwrap();

    // 2) Pin s1 & rename -> pinned sorts first!
    let s1_upd = svc
        .update_session(
            &pool,
            &s1.id,
            &ChatSessionUpdateRequest {
                title: Some("労基法39条（ピン留め）".into()),
                pinned: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(s1_upd.pinned);
    assert_eq!(s1_upd.title, "労基法39条（ピン留め）");

    // Empty title rejected with 400
    assert!(matches!(
        svc.update_session(
            &pool,
            &s1.id,
            &ChatSessionUpdateRequest {
                title: Some("   ".into()),
                ..Default::default()
            },
        )
        .await,
        Err(AppError::BadRequest(_))
    ));

    let listed = svc
        .list_sessions(&pool, Some(&uid), None, false)
        .await
        .unwrap();
    assert!(listed.items.len() >= 2);
    assert_eq!(listed.items[0].id, s1.id, "pinned session must sort first");

    // Filter by project_id
    let alpha_only = svc
        .list_sessions(&pool, Some(&uid), Some("proj-alpha"), false)
        .await
        .unwrap();
    assert_eq!(alpha_only.items.len(), 1);
    assert_eq!(alpha_only.items[0].id, s1.id);

    // 3) Archive s2 -> hidden when include_archived=false, visible when true
    let s2_arch = svc
        .update_session(
            &pool,
            &s2.id,
            &ChatSessionUpdateRequest {
                archived: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(s2_arch.archived);

    let active_list = svc
        .list_sessions(&pool, Some(&uid), None, false)
        .await
        .unwrap();
    assert!(!active_list.items.iter().any(|x| x.id == s2.id));
    let all_list = svc
        .list_sessions(&pool, Some(&uid), None, true)
        .await
        .unwrap();
    assert!(all_list.items.iter().any(|x| x.id == s2.id && x.archived));

    // 4) Auto-session creation & message persistence during chat_stream_with_bundle
    let bundle = sample_article_bundle();
    let mut rx = Arc::clone(&svc).chat_stream_with_bundle(
        bundle.clone(),
        AssistantChatRequest {
            target_kind: TargetKind::Article,
            law_path: Some("act/2003/057".into()),
            file: Some("art-042.md".into()),
            project_id: Some("proj-alpha".into()),
            action: AssistantAction::Explain,
            thinking_mode: Some("deep".into()),
            ..Default::default()
        },
        Arc::new(NoopCorpusSearcher),
        Some(pool.clone()),
        Some(uid.clone()),
    );
    let mut done_resp = None;
    while let Some(evt) = rx.recv().await {
        if let AssistantStreamEvent::Done(resp) = evt {
            done_resp = Some(resp);
        }
    }
    let resp1 = done_resp.expect("stream must emit Done event");
    let auto_sid = resp1.session_id.clone().expect("auto session_id created");
    assert!(resp1.message_id.is_some());
    assert!(resp1.thinking_text.as_deref().unwrap_or("").contains("① 規定の法的構造と要件分解"));

    // Verify persisted user + assistant messages via get_session_detail
    let det1 = svc.get_session_detail(&pool, &auto_sid).await.unwrap();
    assert_eq!(det1.session.message_count, 2);
    assert_eq!(det1.messages.len(), 2);
    assert_eq!(det1.messages[0].role, "user");
    assert_eq!(det1.messages[1].role, "assistant");
    assert!(det1.messages[1].thinking_text.is_some());
    assert!(!det1.messages[1].thinking_steps.is_empty());
    assert!(!det1.messages[1].citations.is_empty());

    // Follow-up turn on same session_id -> message_count becomes 4
    let mut rx2 = Arc::clone(&svc).chat_stream_with_bundle(
        bundle,
        AssistantChatRequest {
            target_kind: TargetKind::Article,
            law_path: Some("act/2003/057".into()),
            file: Some("art-042.md".into()),
            session_id: Some(auto_sid.clone()),
            action: AssistantAction::Custom,
            question: "未施行改正の施行予定日はいつですか？".into(),
            thinking_mode: Some("fast".into()),
            ..Default::default()
        },
        Arc::new(NoopCorpusSearcher),
        Some(pool.clone()),
        Some(uid.clone()),
    );
    while let Some(_evt) = rx2.recv().await {}
    let det2 = svc.get_session_detail(&pool, &auto_sid).await.unwrap();
    assert_eq!(det2.messages.len(), 4);
    assert_eq!(det2.session.message_count, 4);
    assert!(!det2.session.last_message_preview.is_empty());

    // 5) Delete all test sessions & verify 404 after delete
    for sid in [s1.id, s2.id, auto_sid] {
        svc.delete_session(&pool, &sid).await.unwrap();
        assert!(matches!(
            svc.get_session_detail(&pool, &sid).await,
            Err(AppError::NotFound(_))
        ));
    }
}

#[tokio::test]
async fn test_deep_thinking_context_expansion_and_live_provider_fallbacks() {
    // 1) Context budget expansion: Fast (<=6k) < Balanced (<=12k) < Deep (<=24k, >12k!)
    let mut rich_bundle = sample_article_bundle();
    rich_bundle.raw_markdown = "条文本文の詳細な規定内容です。".repeat(350); // ~5,250 chars
    for i in 0..8 {
        rich_bundle.top_cases.push(CaseSummary {
            case_id: format!("9900{i}"),
            court: "最高裁判所".into(),
            court_group: "supreme".into(),
            court_group_label: "最高裁".into(),
            decision_date: Some(format!("202{}-01-01", i % 5)),
            case_no: format!("令和{i}年(受)第100号"),
            case_name: format!("個人情報保護法関連事件{i}"),
            summary: "最高裁が判断枠組みを示した重要判例の概要文です。".repeat(4),
            ..Default::default()
        });
    }
    for i in 0..9 {
        rich_bundle.cross_law_incoming.push(IncomingReference {
            source_law: format!("act/2020/00{i}"),
            source_law_title: format!("関連特別法{i}"),
            source_file: format!("art-01{i}.md"),
            source_article_num: format!("第1{i}条"),
            snippet: "個人情報保護法第42条の規定を準用する。".into(),
            is_junyo: true,
            ..Default::default()
        });
    }

    struct DeepMockSearcher;
    impl CorpusSearcher for DeepMockSearcher {
        fn search_statutes(
            &self,
            _query: &str,
            _scope: &str,
            _limit: usize,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<SearchResponse>> + Send + '_>>
        {
            Box::pin(async {
                Some(SearchResponse {
                    articles: (0..6)
                        .map(|i| SearchArticleHit {
                            law_path: format!("act/2021/10{i}"),
                            law_title: format!("関連法規{i}"),
                            file: format!("art-00{i}.md"),
                            article_num: format!("第{i}条"),
                            caption: "仮名加工情報の安全管理措置".into(),
                            snippet: "安全管理措置および第三者提供禁止の詳細な要件規定です。".repeat(3),
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                })
            })
        }

        fn search_cases(
            &self,
            _query: &str,
            _limit: usize,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<CaseSearchHit>> + Send + '_>> {
            Box::pin(async {
                (0..6)
                    .map(|i| CaseSearchHit {
                        case_id: format!("8800{i}"),
                        court_group_label: "最高裁".into(),
                        decision_date: Some("2023-05-01".into()),
                        case_no: format!("令和5年(受)第{i}号"),
                        case_name: format!("仮名加工情報漏えい損害賠償請求事件{i}"),
                        snippet: "安全管理義務違反と因果関係の判断基準を判示した。".repeat(3),
                        ..Default::default()
                    })
                    .collect()
            })
        }
    }

    let enr = run_deep_corpus_search(&rich_bundle, "仮名加工情報の第三者提供制限", &DeepMockSearcher).await;
    assert!(!enr.article_hits.is_empty());
    assert!(!enr.case_hits.is_empty());

    let p_fast = format_article_prompt_with_mode(&rich_bundle, ThinkingMode::Fast, Some(&enr));
    let p_bal = format_article_prompt_with_mode(&rich_bundle, ThinkingMode::Balanced, Some(&enr));
    let p_deep = format_article_prompt_with_mode(&rich_bundle, ThinkingMode::Deep, Some(&enr));

    assert!(p_fast.chars().count() <= FAST_PROMPT_CHARS);
    assert!(p_bal.chars().count() <= MAX_PROMPT_CHARS);
    assert!(p_deep.chars().count() <= DEEP_PROMPT_CHARS);
    assert!(
        p_deep.chars().count() > p_bal.chars().count(),
        "Deep prompt ({}) should expand significantly beyond Balanced ({})",
        p_deep.chars().count(),
        p_bal.chars().count()
    );
    assert!(p_deep.contains("深層横断検索"));
    let (sys_deep, _) = build_llm_prompts_with_mode(
        &rich_bundle,
        AssistantAction::Explain,
        "",
        &[],
        ThinkingMode::Deep,
        Some(&enr),
    );
    assert!(sys_deep.contains("じっくり思考モード"));

    // 2) Unit test Anthropic SSE parser for BOTH thinking_delta + text_delta!
    let sse_raw = concat!(
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"① 要件分解を確認。\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"② 準用読替えを確認。\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"## 解説\\n\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"本条は第三者提供を禁止します。\"}}\n\n"
    );
    let (txt, thk) = parse_anthropic_sse_bytes_with_thinking(sse_raw.as_bytes()).unwrap();
    assert_eq!(thk, "① 要件分解を確認。② 準用読替えを確認。");
    assert_eq!(txt, "## 解説\n本条は第三者提供を禁止します。");

    // 3) Live Mock Server testing:
    //    - Anthropic Extended Thinking SSE streaming (thinking_delta + text_delta, temperature omitted)
    //    - Anthropic HTTP 400 rejecting `thinking` -> clean automatic retry without `thinking`
    //    - Gemini `thinkingConfig` + thought-part separation + HTTP 400 fallback
    //    - OpenAI `reasoning_effort: "high"` + `max_completion_tokens` + HTTP 400 fallback
    //    - Ollama `<think>...</think>` separation
    #[derive(Clone, Default)]
    struct DeepMockState {
        anthropic_payloads: Arc<Mutex<Vec<Value>>>,
        gemini_payloads: Arc<Mutex<Vec<Value>>>,
        openai_payloads: Arc<Mutex<Vec<Value>>>,
        reject_anthropic_thinking: Arc<Mutex<bool>>,
        reject_gemini_thinking: Arc<Mutex<bool>>,
        reject_openai_reasoning: Arc<Mutex<bool>>,
    }

    let st = DeepMockState::default();
    let app = Router::new()
        .route(
            "/v1/messages",
            post(|State(st): State<DeepMockState>, Json(payload): Json<Value>| async move {
                st.anthropic_payloads.lock().push(payload.clone());
                if *st.reject_anthropic_thinking.lock() && payload.get("thinking").is_some() {
                    return Response::builder()
                        .status(StatusCode::BAD_REQUEST)
                        .header("content-type", "application/json")
                        .body(Body::from(
                            json!({"error": {"message": "thinking is not supported on this model"}})
                                .to_string(),
                        ))
                        .unwrap();
                }
                let has_thinking = payload.get("thinking").is_some();
                let mut chunks: Vec<Result<Vec<u8>, std::io::Error>> = Vec::new();
                if has_thinking {
                    chunks.push(Ok("event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Claude 拡張思考トレース\"}}\n\n".as_bytes().to_vec()));
                }
                chunks.push(Ok("event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Anthropic 回答本文\"}}\n\n".as_bytes().to_vec()));
                Response::builder()
                    .status(StatusCode::OK)
                    .header("content-type", "text/event-stream")
                    .body(Body::from_stream(futures::stream::iter(chunks)))
                    .unwrap()
            }),
        )
        .route(
            "/v1beta/models/{model_action}",
            post(|State(st): State<DeepMockState>, Json(payload): Json<Value>| async move {
                st.gemini_payloads.lock().push(payload.clone());
                let has_tc = payload
                    .get("generationConfig")
                    .and_then(|g| g.get("thinkingConfig"))
                    .is_some();
                if *st.reject_gemini_thinking.lock() && has_tc {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error": {"message": "thinkingConfig unsupported"}})),
                    );
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "candidates": [{
                            "content": {
                                "parts": [
                                    {"thought": true, "text": "Gemini 思考ステップ"},
                                    {"text": "Gemini 深層回答"}
                                ]
                            }
                        }]
                    })),
                )
            }),
        )
        .route(
            "/v1/chat/completions",
            post(|State(st): State<DeepMockState>, Json(payload): Json<Value>| async move {
                st.openai_payloads.lock().push(payload.clone());
                if *st.reject_openai_reasoning.lock() && payload.get("reasoning_effort").is_some() {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error": {"message": "reasoning_effort unsupported"}})),
                    );
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "choices": [{
                            "message": {
                                "reasoning_content": "OpenAI 推論トレース",
                                "content": "OpenAI 深層回答"
                            }
                        }]
                    })),
                )
            }),
        )
        .route(
            "/api/chat",
            post(|| async {
                Json(json!({
                    "message": {
                        "content": "<think>Qwen3 思考内容</think>\nOllama 深層回答"
                    }
                }))
            }),
        )
        .with_state(st.clone());

    let mock_base = spawn_mock_server(app).await;
    let svc = Arc::new(AssistantService::new());

    // 3a) Anthropic Deep Thinking SSE live streaming
    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Anthropic,
        model: "claude-sonnet-4-6".into(),
        base_url: mock_base.clone(),
        api_key: Some("sk-ant-api03-deep-test-1234".into()),
        temperature: 0.3,
        thinking_mode: Some("deep".into()),
    })
    .await
    .unwrap();

    let mut rx = Arc::clone(&svc).chat_stream_with_bundle(
        sample_article_bundle(),
        AssistantChatRequest {
            action: AssistantAction::Explain,
            thinking_mode: Some("deep".into()),
            ..Default::default()
        },
        Arc::new(NoopCorpusSearcher),
        None,
        None,
    );
    let mut got_thinking_delta = String::new();
    let mut got_text_delta = String::new();
    let mut got_done = None;
    while let Some(evt) = rx.recv().await {
        match evt {
            AssistantStreamEvent::ThinkingDelta { delta } => got_thinking_delta.push_str(&delta),
            AssistantStreamEvent::TextDelta { delta } => got_text_delta.push_str(&delta),
            AssistantStreamEvent::Done(resp) => got_done = Some(resp),
            _ => {}
        }
    }
    let r_anth = got_done.unwrap();
    assert_eq!(got_thinking_delta, "Claude 拡張思考トレース");
    assert_eq!(got_text_delta, "Anthropic 回答本文");
    assert_eq!(r_anth.thinking_text.as_deref(), Some("Claude 拡張思考トレース"));
    assert_eq!(r_anth.answer_markdown, "Anthropic 回答本文");
    {
        let payloads = st.anthropic_payloads.lock();
        assert_eq!(payloads.len(), 1);
        assert_eq!(payloads[0]["thinking"]["type"], "enabled");
        assert_eq!(payloads[0]["thinking"]["budget_tokens"], 6000);
        assert_eq!(payloads[0]["max_tokens"], 12000);
        assert!(payloads[0].get("temperature").is_none(), "temperature MUST be omitted when Anthropic thinking is enabled");
    }

    // 3b) Anthropic HTTP 400 rejecting `thinking` -> automatic fallback retry without `thinking`
    *st.reject_anthropic_thinking.lock() = true;
    let r_anth_fb = svc
        .chat_with_bundle(
            &sample_article_bundle(),
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                thinking_mode: Some("deep".into()),
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_anth_fb.provider_used, "anthropic");
    assert_eq!(r_anth_fb.answer_markdown, "Anthropic 回答本文");
    {
        let payloads = st.anthropic_payloads.lock();
        assert_eq!(payloads.len(), 3); // 1 from 3a + 1 rejected + 1 retried
        assert!(payloads[1].get("thinking").is_some());
        assert!(payloads[2].get("thinking").is_none());
    }

    // 3c) Gemini thinkingConfig + thought separation + HTTP 400 fallback
    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Gemini,
        model: "gemini-4-neon".into(),
        base_url: mock_base.clone(),
        api_key: Some("AIza-gemini-deep-test".into()),
        temperature: 0.2,
        thinking_mode: Some("deep".into()),
    })
    .await
    .unwrap();
    let r_gem = svc
        .chat_with_bundle(
            &sample_article_bundle(),
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                thinking_mode: Some("deep".into()),
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_gem.provider_used, "gemini");
    assert_eq!(r_gem.thinking_text.as_deref(), Some("Gemini 思考ステップ"));
    assert_eq!(r_gem.answer_markdown, "Gemini 深層回答");
    assert_eq!(
        st.gemini_payloads.lock()[0]["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        4096
    );

    *st.reject_gemini_thinking.lock() = true;
    let r_gem_fb = svc
        .chat_with_bundle(
            &sample_article_bundle(),
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                thinking_mode: Some("deep".into()),
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_gem_fb.provider_used, "gemini");
    assert!(st.gemini_payloads.lock().last().unwrap()["generationConfig"].get("thinkingConfig").is_none());

    // 3d) OpenAI-compat reasoning_effort + HTTP 400 fallback + reasoning_content extraction
    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::OpenaiCompat,
        model: "gpt-6.2-sol".into(),
        base_url: format!("{mock_base}/v1"),
        api_key: Some("sk-openai-deep-test".into()),
        temperature: 0.2,
        thinking_mode: Some("deep".into()),
    })
    .await
    .unwrap();
    *st.reject_openai_reasoning.lock() = true;
    let r_op = svc
        .chat_with_bundle(
            &sample_article_bundle(),
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                thinking_mode: Some("deep".into()),
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_op.provider_used, "openai_compat");
    assert_eq!(r_op.thinking_text.as_deref(), Some("OpenAI 推論トレース"));
    assert_eq!(r_op.answer_markdown, "OpenAI 深層回答");
    assert_eq!(st.openai_payloads.lock()[0]["reasoning_effort"], "high");
    assert!(st.openai_payloads.lock()[1].get("reasoning_effort").is_none());

    // 3e) Ollama `<think>` tag separation
    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Ollama,
        model: "qwen3:14b".into(),
        base_url: mock_base.clone(),
        thinking_mode: Some("deep".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    let r_ol = svc
        .chat_with_bundle(
            &sample_article_bundle(),
            &AssistantChatRequest {
                action: AssistantAction::Explain,
                thinking_mode: Some("deep".into()),
                ..Default::default()
            },
            &NoopCorpusSearcher,
        )
        .await;
    assert_eq!(r_ol.provider_used, "ollama");
    assert_eq!(r_ol.thinking_text.as_deref(), Some("Qwen3 思考内容"));
    assert_eq!(r_ol.answer_markdown, "Ollama 深層回答");
}

#[tokio::test]
async fn test_local_deep_thinking_stream_event_order_and_4stage_trace() {
    let svc = Arc::new(AssistantService::new());
    let bundle = sample_article_bundle();

    let mut rx = Arc::clone(&svc).chat_stream_with_bundle(
        bundle,
        AssistantChatRequest {
            target_kind: TargetKind::Article,
            action: AssistantAction::Explain,
            thinking_mode: Some("deep".into()),
            ..Default::default()
        },
        Arc::new(NoopCorpusSearcher),
        None,
        None,
    );

    let mut events: Vec<AssistantStreamEvent> = Vec::new();
    while let Some(evt) = rx.recv().await {
        events.push(evt);
    }

    // Verify exact SSE event ordering: Step -> ThinkingDelta -> TextDelta -> Done
    let first_step = events
        .iter()
        .position(|e| matches!(e, AssistantStreamEvent::Step(_)))
        .expect("must emit Step");
    let first_thinking = events
        .iter()
        .position(|e| matches!(e, AssistantStreamEvent::ThinkingDelta { .. }))
        .expect("must emit ThinkingDelta in deep mode");
    let first_text = events
        .iter()
        .position(|e| matches!(e, AssistantStreamEvent::TextDelta { .. }))
        .expect("must emit TextDelta");
    let done_pos = events
        .iter()
        .position(|e| matches!(e, AssistantStreamEvent::Done(_)))
        .expect("must emit Done");

    assert!(first_step < first_thinking);
    assert!(first_thinking < first_text);
    assert!(first_text < done_pos);
    assert_eq!(done_pos, events.len() - 1, "Done must be the final event");

    // Verify event_name() & payload_json() match exact SSE wire contract
    for e in &events {
        assert!(matches!(
            e.event_name(),
            "step" | "thinking" | "delta" | "done" | "error"
        ));
        assert!(serde_json::from_str::<Value>(&e.payload_json()).is_ok());
    }

    let streamed_thinking: String = events
        .iter()
        .filter_map(|e| match e {
            AssistantStreamEvent::ThinkingDelta { delta } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    let streamed_text: String = events
        .iter()
        .filter_map(|e| match e {
            AssistantStreamEvent::TextDelta { delta } => Some(delta.as_str()),
            _ => None,
        })
        .collect();

    let done_resp = match events.last().unwrap() {
        AssistantStreamEvent::Done(r) => r,
        _ => unreachable!(),
    };
    assert_eq!(Some(streamed_thinking.as_str()), done_resp.thinking_text.as_deref());
    assert_eq!(streamed_text, done_resp.answer_markdown);

    // Verify all 4 structured legal reasoning stages + deeper synthesis sections
    assert!(streamed_thinking.contains("① 規定の法的構造と要件分解"));
    assert!(streamed_thinking.contains("② 定義語・準用読替えの適用確認"));
    assert!(streamed_thinking.contains("③ 施行予定・改正履歴の確認"));
    assert!(streamed_thinking.contains("④ 関連最高裁判例と実務射程の統合"));
    assert!(done_resp.answer_markdown.contains("深層分析（じっくり思考モード）"));
    assert!(done_resp.answer_markdown.contains("要件・ただし書・各号の体系マトリクス"));
    assert!(done_resp.thinking_steps.len() >= 4);
    assert!(done_resp.thinking_steps.iter().all(|s| s.status == "done"));
}

#[tokio::test]
async fn test_live_owned_deps_chat_stream_deep_mode_end_to_end() {
    let Ok(db_url) = lawide_db::resolve_safe_test_database_url() else {
        eprintln!("Skipping live chat stream test: LAWIDE_TEST_DATABASE_URL not set to a dedicated test DB");
        return;
    };
    let Ok(pool) = lawide_db::create_pool(&db_url).await else {
        return;
    };
    let repo_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../data/japan-law");
    let caselaw_dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../data/japan-law-caselaw");
    if !repo_dir.join("act/1947/049/art-039.md").is_file() || !caselaw_dir.is_dir() {
        return;
    }

    let git = Arc::new(GitService::new(&repo_dir));
    let catalog = Arc::new(LawCatalog::load(&repo_dir, git));
    let parser_catalog = build_parser_catalog_index(&catalog);
    let resolver = Arc::new(CaselawCitationResolver::new(Arc::clone(&parser_catalog)));
    let comp_svc = Arc::new(ComparativeService::new(glossary_json_path()));
    let svc = Arc::new(AssistantService::new());

    let owned_deps = lawide_ai::OwnedAssistantDeps {
        pool: Some(pool.clone()),
        catalog,
        parser_catalog,
        comparative: Some(comp_svc),
        caselaw_repo_dir: caselaw_dir,
        citation_resolver: resolver,
    };

    let uid = format!("wave5-e2e-{}", uuid::Uuid::new_v4());
    let mut rx = Arc::clone(&svc).chat_stream(
        owned_deps,
        Some(uid.clone()),
        AssistantChatRequest {
            target_kind: TargetKind::Article,
            law_path: Some("act/1947/049".into()),
            file: Some("art-039.md".into()),
            project_id: Some("default".into()),
            action: AssistantAction::Explain,
            thinking_mode: Some("deep".into()),
            ..Default::default()
        },
    );

    let mut step_phases: Vec<(String, String)> = Vec::new();
    let mut thinking_chunks = 0usize;
    let mut text_chunks = 0usize;
    let mut final_resp = None;

    while let Some(evt) = rx.recv().await {
        match evt {
            AssistantStreamEvent::Step(s) => step_phases.push((s.phase, s.status)),
            AssistantStreamEvent::ThinkingDelta { .. } => thinking_chunks += 1,
            AssistantStreamEvent::TextDelta { .. } => text_chunks += 1,
            AssistantStreamEvent::Done(r) => final_resp = Some(r),
            AssistantStreamEvent::Error { message } => panic!("unexpected stream error: {message}"),
        }
    }

    assert!(step_phases.iter().any(|(p, s)| p == "context" && s == "running"));
    assert!(step_phases.iter().any(|(p, s)| p == "context" && s == "done"));
    assert!(step_phases.iter().any(|(p, s)| p == "search" && s == "done"));
    assert!(step_phases.iter().any(|(p, s)| p == "thinking" && s == "done"));
    assert!(step_phases.iter().any(|(p, s)| p == "generate" && s == "done"));
    assert!(thinking_chunks >= 1);
    assert!(text_chunks >= 2);

    let resp = final_resp.expect("stream must emit Done");
    let sid = resp.session_id.clone().expect("must persist session");
    assert!(resp.message_id.is_some());
    assert!(resp.citations.len() >= 5);
    assert!(resp.answer_markdown.contains("深層分析"));

    // Verify detail roundtrip and clean up
    let det = svc.get_session_detail(&pool, &sid).await.unwrap();
    assert_eq!(det.messages.len(), 2);
    assert!(det.session.title.contains("労働基準法"));
    svc.delete_session(&pool, &sid).await.unwrap();
}

// ---------------------------------------------------------------------------
// Security: stored / environment API keys are bound to the endpoint they belong to
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_api_keys_are_only_released_to_their_own_endpoint() {
    let svc = AssistantService::new();
    let official = "https://api.anthropic.com";
    let gateway = "https://llm-gateway.internal.example/anthropic";
    let attacker = "https://attacker.example";
    let secret = "test-fixture-endpoint-binding-key-0001";

    // Key saved for the official endpoint.
    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Anthropic,
        api_key: Some(secret.into()),
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(svc.api_key_for_endpoint(AssistantProvider::Anthropic, official), secret);
    assert_eq!(svc.api_key_for_endpoint(AssistantProvider::Anthropic, ""), secret);
    assert_eq!(
        svc.api_key_for_endpoint(AssistantProvider::Anthropic, "https://API.anthropic.com/"),
        secret
    );
    // A caller-chosen base URL (e.g. `POST /api/assistant/test`) never receives the stored key.
    assert_eq!(svc.api_key_for_endpoint(AssistantProvider::Anthropic, attacker), "");
    assert_eq!(
        svc.api_key_for_endpoint(AssistantProvider::Anthropic, "https://api.anthropic.com.attacker.example"),
        ""
    );

    // Re-pointing the provider while keeping the stored key is refused...
    let res = svc
        .update_config(&AssistantConfigRequest {
            provider: AssistantProvider::Anthropic,
            base_url: attacker.into(),
            ..Default::default()
        })
        .await;
    assert!(matches!(res, Err(AppError::BadRequest(_))));
    // ...and leaves the saved configuration untouched.
    assert_eq!(svc.get_status().await.base_url, official);
    assert_eq!(svc.api_key_for_endpoint(AssistantProvider::Anthropic, attacker), "");

    // Supplying the key together with a custom endpoint binds it to that endpoint.
    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Anthropic,
        base_url: gateway.into(),
        api_key: Some(secret.into()),
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(svc.api_key_for_endpoint(AssistantProvider::Anthropic, gateway), secret);
    assert_eq!(svc.api_key_for_endpoint(AssistantProvider::Anthropic, attacker), "");
    assert!(svc.get_status().await.has_api_key);

    // Saving again for the same endpoint without re-sending the key keeps working.
    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Anthropic,
        base_url: format!("{gateway}/"),
        temperature: 0.3,
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(svc.api_key_for_endpoint(AssistantProvider::Anthropic, gateway), secret);

    // Another provider's endpoint never sees this provider's key.
    assert_eq!(svc.api_key_for_endpoint(AssistantProvider::OpenaiCompat, gateway), "");

    // Short gateway tokens are fully masked; long keys keep the prefix/suffix hint.
    assert_eq!(mask_key_hint("sk-lm-1234567890"), "••••");
    assert_eq!(mask_key_hint(secret), "test-fi•••0001");
}

#[tokio::test]
async fn test_read_response_text_limited_enforces_size_cap() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut req_buf = [0u8; 512];
            let _ = sock.read(&mut req_buf).await;
            let payload = "A".repeat(4096);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let resp = client.get(format!("http://{addr}/")).send().await.unwrap();
    let err = lawide_ai::http_client::read_response_text_limited(resp, 1024)
        .await
        .expect_err("oversized body must be rejected");
    assert!(err.contains("1024"), "unexpected error: {err}");
}

#[tokio::test]
async fn test_sse_stream_drop_aborts_background_task() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::Notify;

    // Mock upstream server that stalls for 5s after headers unless client drops the socket.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let connected = Arc::new(Notify::new());
    let connected_srv = Arc::clone(&connected);
    let peer_closed = Arc::new(AtomicBool::new(false));
    let peer_closed_srv = Arc::clone(&peer_closed);

    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut req_buf = [0u8; 4096];
            let _ = sock.read(&mut req_buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
                .await;
            let _ = sock.flush().await;
            connected_srv.notify_one();
            // Wait until the client disconnects (caused by aborting the background task on Drop).
            let mut drain = [0u8; 64];
            if let Ok(Ok(0)) | Ok(Err(_)) = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                sock.read(&mut drain),
            )
            .await
            {
                peer_closed_srv.store(true, Ordering::SeqCst);
            }
        }
    });

    let svc = Arc::new(AssistantService::new());
    svc.update_config(&AssistantConfigRequest {
        provider: AssistantProvider::Anthropic,
        model: "claude-sonnet-4-6".into(),
        base_url: format!("http://{addr}"),
        api_key: Some("test-fixture-anthropic-abort-check-0001".into()),
        temperature: 0.2,
        thinking_mode: Some("balanced".into()),
    })
    .await
    .unwrap();

    let bundle = sample_article_bundle();
    let req = AssistantChatRequest {
        target_kind: TargetKind::Article,
        action: AssistantAction::Custom,
        question: "テスト質問".into(),
        ..Default::default()
    };

    let mut stream = Arc::clone(&svc).chat_stream_with_bundle(
        bundle,
        req,
        Arc::new(NoopCorpusSearcher),
        None,
        None,
    );

    // Wait until the producer task has actually opened the upstream SSE connection and is stalled.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            tokio::select! {
                _ = connected.notified() => break,
                _ = stream.recv() => {}
            }
        }
    })
    .await
    .expect("upstream mock server should receive LLM request");

    // Dropping the SSE stream must immediately abort the producer task and close the upstream socket.
    drop(stream);

    for _ in 0..20 {
        if peer_closed.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        peer_closed.load(Ordering::SeqCst),
        "dropping AssistantEventStream should abort the in-flight upstream LLM request immediately"
    );
}

#[tokio::test]
async fn test_postgres_chat_session_owner_isolation() {
    let Ok(db_url) = lawide_db::resolve_safe_test_database_url() else {
        return;
    };
    let Ok(pool) = lawide_db::create_pool(&db_url).await else {
        return;
    };

    let svc = AssistantService::new();
    let user_a = format!("iso-chat-a-{}", uuid::Uuid::new_v4());
    let user_b = format!("iso-chat-b-{}", uuid::Uuid::new_v4());

    let sess_a = svc
        .create_session(
            &pool,
            Some(&user_a),
            &ChatSessionCreateRequest {
                title: Some("Private Chat A".into()),
                target_kind: "article".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    // User B cannot list, read, update, or delete User A's session
    let list_b = svc.list_sessions(&pool, Some(&user_b), None, true).await.unwrap();
    assert!(!list_b.items.iter().any(|s| s.id == sess_a.id));

    assert!(matches!(
        svc.get_session_detail_for_user(&pool, &sess_a.id, Some(&user_b))
            .await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        svc.update_session_for_user(
            &pool,
            &sess_a.id,
            Some(&user_b),
            &ChatSessionUpdateRequest {
                title: Some("Hijacked".into()),
                ..Default::default()
            }
        )
        .await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        svc.delete_session_for_user(&pool, &sess_a.id, Some(&user_b))
            .await,
        Err(AppError::NotFound(_))
    ));

    // User A can still read & delete their own session
    let detail_a = svc
        .get_session_detail_for_user(&pool, &sess_a.id, Some(&user_a))
        .await
        .unwrap();
    assert_eq!(detail_a.session.id, sess_a.id);
    svc.delete_session_for_user(&pool, &sess_a.id, Some(&user_a))
        .await
        .unwrap();
}
