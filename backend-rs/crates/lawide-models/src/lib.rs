//! Shared DTOs, error handling, and security validators for Japan Law IDE Viewer.

pub mod auth_models;
pub mod error;
pub mod models;
pub mod security;

pub use auth_models::*;
pub use error::{AppError, AppResult, ErrorDetail};
pub use models::*;
pub use security::{
    is_blocked_outbound_ip, is_loopback_url, safe_http_url, validate_article_file, validate_branch, validate_case_id, validate_case_path,
    validate_git_sha, validate_global_law_path, validate_iso_date, validate_jurisdiction_id,
    validate_law_path, validate_optional_date, validate_provider_base_url, validate_rel_segments,
};

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use serde_json::json;

    #[test]
    fn test_app_error_status_and_json() {
        let err = AppError::BadRequest("bad input".into());
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);
        assert_eq!(err.detail(), "bad input");
        let resp = err.into_response();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        let nf = AppError::NotFound("missing".into());
        assert_eq!(nf.status_code(), StatusCode::NOT_FOUND);

        let internal = AppError::Internal("boom".into());
        assert_eq!(internal.status_code(), StatusCode::INTERNAL_SERVER_ERROR);

        let unauth = AppError::unauthorized("Authentication required");
        assert_eq!(unauth.status_code(), StatusCode::UNAUTHORIZED);
        assert_eq!(unauth.detail(), "Authentication required");

        let forb = AppError::forbidden("Setup already completed");
        assert_eq!(forb.status_code(), StatusCode::FORBIDDEN);
        assert_eq!(forb.detail(), "Setup already completed");
    }

    #[test]
    fn test_wave5_dtos_roundtrip_and_defaults() {
        // UserPreferences defaults
        let prefs: UserPreferences = serde_json::from_value(json!({})).unwrap();
        assert_eq!(prefs, UserPreferences::default());
        assert_eq!(prefs.layout_preset, "standard");
        assert_eq!(prefs.font_family, "sans");
        assert_eq!(prefs.font_size, 15);
        assert_eq!(prefs.line_height, "normal");
        assert_eq!(prefs.max_width, "comfortable");
        assert_eq!(prefs.okurigana_mode, "original");
        assert!(prefs.legal_terms_guide);
        assert!(!prefs.ruby_guide);
        assert_eq!(prefs.default_thinking_mode, "balanced");
        assert!(!prefs.zen_mode);
        assert_eq!(prefs.active_project_id, "default");

        // ProjectSummary backwards-compatible defaults
        let proj: ProjectSummary = serde_json::from_value(json!({
            "id": "default",
            "name": "一般リサーチ",
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z"
        }))
        .unwrap();
        assert!(!proj.archived);
        assert!(!proj.pinned);
        assert_eq!(proj.archived_at, None);
        assert_eq!(proj.chat_count, 0);

        // AI v2 DTOs & ThinkingMode
        assert_eq!(ThinkingMode::from_str_lossy("deep"), ThinkingMode::Deep);
        assert_eq!(ThinkingMode::from_str_lossy("unknown"), ThinkingMode::Balanced);
        let status: AssistantStatusResponse = serde_json::from_value(json!({
            "active_provider": "local",
            "active_model": "grounded-rag-v1",
            "base_url": "",
            "has_api_key": false,
            "ollama_available": false
        }))
        .unwrap();
        assert_eq!(status.thinking_mode, "balanced");
        assert!(!status.persisted);

        let chat_req: AssistantChatRequest = serde_json::from_value(json!({
            "question": "第39条の要件は？",
            "thinking_mode": "deep",
            "session_id": "sess-1",
            "project_id": "default"
        }))
        .unwrap();
        assert_eq!(chat_req.thinking_mode.as_deref(), Some("deep"));
        assert_eq!(chat_req.session_id.as_deref(), Some("sess-1"));

        // Auth DTOs roundtrip
        let auth_status = AuthSetupStatusResponse {
            needs_setup: true,
            has_issued_key: false,
            auth_enabled: true,
            authenticated: false,
            user: None,
        };
        let auth_val = serde_json::to_value(&auth_status).unwrap();
        let auth_rt: AuthSetupStatusResponse = serde_json::from_value(auth_val).unwrap();
        assert_eq!(auth_rt, auth_status);

        // Activity log defaults
        let act: ActivityLogCreateRequest = serde_json::from_value(json!({
            "kind": "search",
            "action": "query",
            "query_text": "有給休暇"
        }))
        .unwrap();
        assert_eq!(act.metadata, json!({}));
    }

    #[test]
    fn test_article_span_and_diff_row_serde_parity() {
        let ref_span = RefSpan {
            span_type: RefSpanType::Reference,
            start: 0,
            end: 5,
            text: "第七百九条".into(),
            target_law: Some("acts/meiji/29/89".into()),
            target_law_title: Some("民法".into()),
            target_file: Some("art709.md".into()),
            target_para: Some(1),
            target_item: None,
            resolved: true,
            ref_kind: RefKind::SameLaw,
        };

        // Standalone RefSpan (as used in CaseLine.spans) MUST include `"type": "reference"`
        let ref_val = serde_json::to_value(&ref_span).unwrap();
        assert_eq!(ref_val["type"], "reference");
        assert_eq!(ref_val["ref_kind"], "same_law");
        assert_eq!(ref_val["target_item"], Value::Null);

        let def_span = DefSpan {
            span_type: DefSpanType::Definition,
            start: 6,
            end: 10,
            text: "個人情報".into(),
            term: "個人情報".into(),
            def_kind: "statutory".into(),
            def_law: "acts/heisei/15/57".into(),
            def_file: "art2.md".into(),
            def_article_num: "第二条".into(),
            def_para: Some(1),
            def_text: "生存する個人に関する情報".into(),
        };

        // ArticleSpan enum MUST emit `"type"` exactly once and round-trip cleanly
        let spans = vec![
            ArticleSpan::Reference(ref_span.clone()),
            ArticleSpan::Definition(def_span.clone()),
        ];
        let json_str = serde_json::to_string(&spans).unwrap();
        let parsed_val: Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(parsed_val[0]["type"], "reference");
        assert_eq!(parsed_val[1]["type"], "definition");
        assert_eq!(json_str.matches("\"type\"").count(), 2);

        let roundtrip: Vec<ArticleSpan> = serde_json::from_str(&json_str).unwrap();
        assert_eq!(roundtrip, spans);

        // DiffRow MUST serialize `row_type` as `"type"`
        let row = DiffRow {
            row_type: DiffRowType::Replace,
            old_line_no: Some(1),
            new_line_no: Some(1),
            old_segments: vec![DiffSegment {
                op: DiffOp::Delete,
                text: "旧".into(),
            }],
            new_segments: vec![DiffSegment {
                op: DiffOp::Insert,
                text: "新".into(),
            }],
        };
        let row_val = serde_json::to_value(&row).unwrap();
        assert_eq!(row_val["type"], "replace");
        assert_eq!(row_val["old_segments"][0]["op"], "delete");
        assert_eq!(row_val["new_segments"][0]["op"], "insert");
        let row_rt: DiffRow = serde_json::from_value(row_val).unwrap();
        assert_eq!(row_rt, row);
    }

    #[test]
    fn test_request_defaults_parity() {
        let req: AnnotationCreateRequest =
            serde_json::from_value(json!({ "target_kind": "article" })).unwrap();
        assert_eq!(req.project_id, "default");
        assert_eq!(req.line_no, 1);
        assert_eq!(req.color, HighlightColor::Amber);

        let comp: ComplianceCheckRequest =
            serde_json::from_value(json!({ "text": "民法709条" })).unwrap();
        assert_eq!(comp.title, "入力文書");
        assert_eq!(comp.max_laws, 20);

        let cfg: AssistantConfigRequest = serde_json::from_value(json!({})).unwrap();
        assert_eq!(cfg.provider, AssistantProvider::Local);
        assert!((cfg.temperature - 0.2).abs() < f64::EPSILON);

        let chat: AssistantChatRequest = serde_json::from_value(json!({})).unwrap();
        assert_eq!(chat.target_kind, TargetKind::Article);
        assert_eq!(chat.action, AssistantAction::Custom);
    }

    #[test]
    fn test_security_validators() {
        let dir = tempfile::tempdir().unwrap();
        let law_dir = dir.path().join("acts/meiji/29/89");
        std::fs::create_dir_all(&law_dir).unwrap();
        let art_file = law_dir.join("art709.md");
        std::fs::write(&art_file, "# 第七百九条\n").unwrap();

        let (norm_law, resolved_law) = validate_law_path("acts/meiji/29/89", dir.path(), true).unwrap();
        assert_eq!(norm_law, "acts/meiji/29/89");
        assert!(resolved_law.is_dir());

        let (norm_file, resolved_file) = validate_article_file(&resolved_law, "art709.md", true).unwrap();
        assert_eq!(norm_file, "art709.md");
        assert!(resolved_file.is_file());

        // Non-existent path allowed when require_exists = false
        assert!(validate_law_path("acts/reiwa/99/1", dir.path(), false).is_ok());
        assert!(matches!(
            validate_law_path("acts/reiwa/99/1", dir.path(), true),
            Err(AppError::NotFound(_))
        ));

        // Traversal & injection rejection
        assert!(validate_law_path("../etc/passwd", dir.path(), false).is_err());
        assert!(validate_law_path("acts/.git/config", dir.path(), false).is_err());
        assert!(validate_law_path("-flag", dir.path(), false).is_err());
        assert!(validate_law_path("/abs/path", dir.path(), false).is_err());
        assert!(validate_law_path("a\\b", dir.path(), false).is_err());
        assert!(validate_law_path("a\0b", dir.path(), false).is_err());

        // Only absolute http(s) URLs may become link targets
        assert_eq!(
            safe_http_url(" https://www.courts.go.jp/x?id=1 ").as_deref(),
            Some("https://www.courts.go.jp/x?id=1")
        );
        assert!(safe_http_url("javascript:alert(1)").is_none());
        assert!(safe_http_url("data:text/html,<script>1</script>").is_none());
        assert!(safe_http_url("/relative/path").is_none());
        assert!(safe_http_url("file:///etc/passwd").is_none());

        // Git pathspec globs / magic must never reach `git log -- <path>`
        assert!(validate_law_path("*", dir.path(), false).is_err());
        assert!(validate_law_path("acts/*/29", dir.path(), false).is_err());
        assert!(validate_law_path("acts/[a-z]", dir.path(), false).is_err());
        assert!(validate_law_path(":(glob)**", dir.path(), false).is_err());
        assert!(validate_law_path("acts/:!x", dir.path(), false).is_err());
        assert!(validate_law_path(&"a/".repeat(400), dir.path(), false).is_err());
        assert!(validate_article_file(&resolved_law, "*.md", false).is_err());
        assert!(validate_article_file(&resolved_law, "art-00?.md", false).is_err());
        assert!(validate_article_file(&resolved_law, ":(top)art709.md", false).is_err());

        // Article file extension check
        assert!(validate_article_file(&resolved_law, "art709.txt", false).is_err());

        // Git SHA, ISO date, branch
        assert_eq!(validate_git_sha("a1b2c3d4", "sha").unwrap(), "a1b2c3d4");
        assert!(validate_git_sha("not-a-sha", "sha").is_err());
        assert!(validate_git_sha("abc", "sha").is_err());
        assert_eq!(validate_iso_date("2025-04-01", "date").unwrap(), "2025-04-01");
        assert!(validate_iso_date("2025/04/01", "date").is_err());
        assert_eq!(validate_branch("main").unwrap(), "main");
        assert_eq!(validate_branch("mishiko").unwrap(), "mishiko");
        assert!(validate_branch("develop").is_err());

        // Case ID & Case path
        assert_eq!(validate_case_id("2024_001-abc").unwrap(), "2024_001-abc");
        assert!(validate_case_id("../bad").is_err());
        assert!(validate_case_id("-bad").is_err());
        assert!(validate_case_path("supreme/2024/01/case1.txt", dir.path(), false).is_ok());
        assert!(validate_case_path("supreme/2024/01/case1.md", dir.path(), false).is_err());

        // Comparative global law validators
        assert_eq!(
            validate_global_law_path("european-union/gdpr/art6.md").unwrap(),
            "european-union/gdpr/art6.md"
        );
        assert!(validate_global_law_path("single").is_err());
        assert!(validate_global_law_path("eu/../us/file.md").is_err());
        assert!(validate_global_law_path("eu/a?b=1").is_err());
        assert_eq!(
            validate_jurisdiction_id("European-Union").unwrap(),
            "european-union"
        );
        assert!(validate_jurisdiction_id("../bad").is_err());
        assert!(validate_jurisdiction_id("us?x=1").is_err());

        // Provider base URL SSRF checks
        assert_eq!(
            validate_provider_base_url("https://api.openai.com/v1/").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(validate_provider_base_url("").unwrap(), "");
        assert!(validate_provider_base_url("file:///etc/passwd").is_err());
        assert!(validate_provider_base_url("http://169.254.169.254/latest/meta-data").is_err());
        assert!(validate_provider_base_url("http://metadata.google.internal/computeMetadata").is_err());
        assert!(validate_provider_base_url("https://user:pass@example.com").is_err());
        // Metadata / link-local bypass forms.
        for blocked in [
            "http://metadata.google.internal./computeMetadata",
            "http://METADATA.GOOGLE.INTERNAL/",
            "http://169.254.170.2/v2/credentials",
            "http://2852039166/latest/meta-data",
            "http://0xa9fea9fe/",
            "http://[::ffff:169.254.169.254]/",
            "http://[::ffff:a9fe:a9fe]/",
            "http://[fd00:ec2::254]/latest",
            "http://[fe80::1]/",
            "http://100.100.100.200/latest",
        ] {
            assert!(
                validate_provider_base_url(blocked).is_err(),
                "{blocked} must be rejected"
            );
        }
        // Query / fragment would let the caller rewrite the request path.
        assert!(validate_provider_base_url("http://127.0.0.1:9200/_cluster/settings#").is_err());
        assert!(validate_provider_base_url("http://127.0.0.1:5433/#").is_err());
        assert!(validate_provider_base_url("https://example.com/v1?x=1").is_err());
        // Local model servers and LAN gateways stay usable.
        assert_eq!(
            validate_provider_base_url("http://127.0.0.1:11434").unwrap(),
            "http://127.0.0.1:11434"
        );
        assert!(validate_provider_base_url("http://192.168.1.20:11434").is_ok());
        assert!(validate_provider_base_url("http://[::1]:11434").is_ok());
        assert!(crate::security::is_blocked_outbound_ip("169.254.169.254".parse().unwrap()));
        assert!(!crate::security::is_blocked_outbound_ip("10.0.0.5".parse().unwrap()));
        assert!(!crate::security::is_blocked_outbound_ip("127.0.0.1".parse().unwrap()));
        assert!(is_loopback_url("http://127.0.0.1:11434"));
        assert!(is_loopback_url("http://localhost:11434"));
        assert!(!is_loopback_url("https://api.openai.com/v1"));
    }

    use serde_json::Value;
}
