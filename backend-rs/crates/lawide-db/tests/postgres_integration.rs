//! Live PostgreSQL + PGroonga integration tests for all `lawide-db` modules.
//!
//! Runs against `DATABASE_URL` (default `postgres://lawide:lawide@127.0.0.1:5433/lawide`).
//! Non-destructive: cleans up any temporary test rows in `workspace_*` and `global_law_cache`.

use std::time::Instant;

use lawide_db::{
    build_article_graph, check_schema_ready, clear_activity, create_annotation,
    create_annotation_for_user, create_pool, create_project, create_project_for_user,
    delete_activity_for_user, delete_annotation, delete_annotation_for_user, delete_cached_json,
    delete_project, delete_project_for_user, duplicate_project, export_project,
    export_project_for_user, get_analytics_overview, get_article_cases, get_article_diagnostics,
    get_article_trend, get_cached_json, get_case_row, get_caselaw_stats, get_cross_law_incoming,
    get_health_stats, get_live_table_counts, get_preferences, get_project_for_user,
    get_related_cases, list_activity, list_annotations, list_cases, list_global_diagnostics,
    list_projects, list_projects_for_user, record_activity, resolve_safe_test_database_url,
    save_preferences, search, set_cached_json, update_annotation, update_annotation_for_user,
    update_project, update_project_for_user, AnnotationListFilter, ArticleGraphParams,
    CaseListQuery, GlobalDiagnosticsFilter,
};
use lawide_models::{
    ActivityLogCreateRequest, AnnotationCreateRequest, AnnotationUpdateRequest, AppError,
    ExportFormat, HighlightColor, ParagraphKind, ParsedArticleResult, ParsedParagraph,
    ProjectCreateRequest, ProjectUpdateRequest, RefKind, ReferenceSummary, TargetKind,
    UserPreferences,
};
use serde_json::json;

fn db_url() -> String {
    resolve_safe_test_database_url().expect(
        "Set LAWIDE_TEST_DATABASE_URL=postgres://lawide:lawide@127.0.0.1:5433/lawide_test to run integration tests safely",
    )
}

#[tokio::test]
async fn test_pool_health_and_exact_row_counts() {
    let pool = create_pool(&db_url()).await.expect("connect postgres");
    assert!(check_schema_ready(&pool).await.unwrap());

    let counts = get_live_table_counts(&pool).await.unwrap();
    assert_eq!(counts.laws, 8_999, "laws count");
    assert_eq!(counts.articles, 435_117, "articles count");
    assert_eq!(counts.cases, 59_447, "cases count");
    assert_eq!(counts.case_citations, 237_637, "case_citations count");
    assert_eq!(counts.statute_refs, 432_935, "statute_refs count");
    assert_eq!(counts.diagnostics, 17_940, "diagnostics count");
    assert_eq!(counts.diagnostics_reviewed, 358, "diagnostics reviewed");
    assert_eq!(
        counts.diagnostics_drafting_errors, 126,
        "diagnostics drafting errors"
    );
    assert!(
        counts.global_law_cache >= 11,
        "pre-warmed global_law_cache entries"
    );
    assert!(
        counts.workspace_projects >= 1,
        "default workspace project seeded"
    );

    let t0 = Instant::now();
    let health = get_health_stats(&pool).await.unwrap();
    let elapsed_ms = t0.elapsed().as_millis();
    assert!(health.db_connected);
    assert!(health.schema_ready);
    assert!(health.index_ready);
    assert!(health.caselaw_index_ready);
    assert!(health.crossref_index_ready);
    assert!(health.diagnostics_index_ready);
    assert_eq!(health.laws_count, 8_999);
    assert_eq!(health.articles_count, 435_117);
    assert_eq!(health.cases_count, 59_447);
    assert_eq!(health.statute_refs_count, 432_935);
    assert_eq!(health.diagnostics_count, 17_940);
    assert!(
        elapsed_ms < 200,
        "get_health_stats should be fast (<200ms even cold), got {elapsed_ms}ms"
    );
}

#[tokio::test]
async fn test_pgroonga_unified_search_and_fallback() {
    let pool = create_pool(&db_url()).await.unwrap();

    // 1. Multi-char Japanese query
    let resp = search(&pool, "年次有給休暇", "all", "", "", 20)
        .await
        .unwrap();
    assert_eq!(resp.query, "年次有給休暇");
    assert!(!resp.articles.is_empty());
    assert!(
        resp.articles
            .iter()
            .any(|a| a.law_path == "act/1947/049" && a.file == "art-039.md"),
        "Labor Standards Act Art. 39 must appear in 年次有給休暇 results"
    );
    assert!(
        resp.articles.iter().any(|a| a.snippet.contains("<mark>")),
        "PGroonga snippet must contain <mark> tags"
    );

    // 2. 2-char Japanese query (PGroonga natively indexes 2-char CJK!)
    let resp_2char = search(&pool, "有給", "all", "", "", 20).await.unwrap();
    assert!(!resp_2char.articles.is_empty());
    assert!(!resp_2char.cases.is_empty());

    // 3. Arabic article-number normalization (`9条` -> `第九条`)
    let resp_art9 = search(&pool, "9条", "articles", "constitution", "", 10)
        .await
        .unwrap();
    assert!(
        resp_art9
            .articles
            .iter()
            .any(|a| a.law_path == "constitution/1946" && a.file == "art-009.md"),
        "9条 must normalize to 第九条 and match Constitution Art. 9"
    );

    // 4. Tort law across articles & cases
    let resp_tort = search(&pool, "不法行為", "all", "", "", 20).await.unwrap();
    assert!(!resp_tort.articles.is_empty());
    assert!(!resp_tort.cases.is_empty());

    // 5. Special unbalanced query syntax chars must cleanly fall back to `&@` without failing
    let resp_syntax = search(&pool, "(\"不法行為", "articles", "", "", 5)
        .await
        .unwrap();
    assert_eq!(resp_syntax.query, "(\"不法行為");

    // 6. Invalid scope -> BadRequest (HTTP 400)
    let err = search(&pool, "民法", "bogus", "", "", 10)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::BadRequest(_)));
}

#[tokio::test]
async fn test_caselaw_queries_facets_related_and_article_cases() {
    let pool = create_pool(&db_url()).await.unwrap();

    // Stats
    let stats = get_caselaw_stats(&pool).await.unwrap();
    assert!(stats.caselaw_ready);
    assert!(stats.index_ready);
    assert_eq!(stats.total_cases, 59_447);
    assert!(!stats.courts.is_empty());
    assert!(!stats.court_groups.is_empty());
    assert!(!stats.top_cited_laws.is_empty());

    // Listing + PGroonga query + court_group filter
    let listed = list_cases(
        &pool,
        &CaseListQuery {
            q: "不法行為",
            court_group: "supreme",
            sort: "date_desc",
            limit: 10,
            offset: 0,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(listed.total > 0);
    assert!(!listed.items.is_empty());
    assert!(listed.items.iter().all(|c| c.court_group == "supreme"));
    assert!(!listed.court_groups.is_empty());

    // Lookup specific flagship cases (`87617` and `97313`)
    let c87617 = get_case_row(&pool, "87617")
        .await
        .unwrap()
        .expect("case 87617 exists");
    assert_eq!(c87617.case_id, "87617");
    let c97313 = get_case_row(&pool, "97313")
        .await
        .unwrap()
        .expect("case 97313 exists");
    assert_eq!(c97313.case_id, "97313");

    // Related cases
    let related = get_related_cases(
        &pool,
        "87617",
        &[("act/1896/089".to_string(), "art-709.md".to_string())],
        &c87617.cited_laws,
        5,
    )
    .await
    .unwrap();
    assert!(!related.is_empty());
    assert!(related.iter().all(|c| c.case_id != "87617"));

    // Article cases: Civil Code Art. 709 (~2,590 cases, Supreme prioritized)
    let art709 = get_article_cases(&pool, "act/1896/089", "art-709.md", None, 20)
        .await
        .unwrap();
    assert!(
        art709.total_exact > 2_000,
        "Expected >2000 exact cases for Civil Code 709, got {}",
        art709.total_exact
    );
    assert_eq!(art709.exact_article_cases[0].court_group, "supreme");

    // Article cases: Labor Standards Act Art. 39 (~105 cases)
    let art39 = get_article_cases(&pool, "act/1947/049", "art-039.md", None, 20)
        .await
        .unwrap();
    assert!(
        art39.total_exact >= 50,
        "Expected >=50 exact cases for LSA 39, got {}",
        art39.total_exact
    );
}

#[tokio::test]
async fn test_crossref_and_article_graph() {
    let pool = create_pool(&db_url()).await.unwrap();

    let (items, exact_total, law_total) =
        get_cross_law_incoming(&pool, "act/1947/049", "art-039.md", 50)
            .await
            .unwrap();
    assert!(exact_total > 0);
    assert!(law_total >= exact_total);
    assert!(!items.is_empty());

    let outgoing = vec![ReferenceSummary {
        text: "民法第七百九条".to_string(),
        target_law: Some("act/1896/089".to_string()),
        target_law_title: Some("民法".to_string()),
        target_file: Some("art-709.md".to_string()),
        resolved: true,
        ref_kind: RefKind::CrossLaw,
        line_no: 1,
        ..Default::default()
    }];
    let graph = build_article_graph(
        &pool,
        &ArticleGraphParams {
            law_path: "act/1947/049",
            file: "art-039.md",
            same_law_incoming: &[],
            outgoing_refs: &outgoing,
            center_raw_markdown: None,
            max_incoming: 18,
            max_outgoing: 18,
            max_cases: 10,
        },
    )
    .await
    .unwrap();

    assert!(graph.crossref_index_ready);
    assert_eq!(graph.center.law_path.as_deref(), Some("act/1947/049"));
    assert!(graph.stats.incoming_cross_count > 0);
    assert!(graph.stats.case_count > 0);
    assert_eq!(graph.stats.outgoing_count, 1);
    assert!(!graph.nodes.is_empty());
    assert_eq!(graph.nodes.len(), graph.edges.len());
}

#[tokio::test]
async fn test_diagnostics_article_and_global_pgroonga() {
    let pool = create_pool(&db_url()).await.unwrap();

    // Global diagnostics overview (reviewed_only=true)
    let global = list_global_diagnostics(
        &pool,
        &GlobalDiagnosticsFilter {
            reviewed_only: true,
            limit: 20,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(global.index_ready);
    assert_eq!(global.total_flags, 17_940);
    assert_eq!(global.total_reviewed, 358);
    assert_eq!(global.drafting_error_count, 126);
    assert_eq!(global.filtered_total, 358);
    assert_eq!(global.categories.len(), 9);
    assert!(global.items.iter().all(|it| it.reviewed));

    // PGroonga search on global diagnostics
    let searched = list_global_diagnostics(
        &pool,
        &GlobalDiagnosticsFilter {
            q: Some("国民年金"),
            limit: 10,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(searched.filtered_total > 0);

    // Article diagnostics on verified real drafting-error article: 国民年金法施行規則 art-069.md
    let parsed = ParsedArticleResult {
        article_num: "第六十九条".to_string(),
        caption: String::new(),
        paragraphs: vec![ParsedParagraph {
            line_no: 3,
            para_num: Some(1),
            text: "法附則第七条の二の規定による特例".to_string(),
            kind: ParagraphKind::Paragraph,
            ..Default::default()
        }],
        ..Default::default()
    };
    let art_diag = get_article_diagnostics(
        &pool,
        "ministerial-ordinance/health-welfare/1960/012",
        "art-069.md",
        &parsed,
    )
    .await
    .unwrap();
    assert!(art_diag.index_ready);
    assert!(art_diag.vulnerability_count >= 1);
    assert!(art_diag.error_count >= 1);

    // Invalid severity -> BadRequest
    let bad = list_global_diagnostics(
        &pool,
        &GlobalDiagnosticsFilter {
            severity: Some("critical"),
            limit: 10,
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(bad, AppError::BadRequest(_)));
}

#[tokio::test]
async fn test_workspace_crud_and_export_clean_teardown() {
    let pool = create_pool(&db_url()).await.unwrap();

    // Default project must exist and cannot be deleted or archived (HTTP 400)
    let initial = list_projects(&pool, false).await.unwrap();
    assert!(initial.projects.iter().any(|p| p.id == "default"));
    let del_default = delete_project(&pool, "default").await.unwrap_err();
    assert!(matches!(del_default, AppError::BadRequest(_)));
    let arch_default = update_project(
        &pool,
        "default",
        &ProjectUpdateRequest {
            archived: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(arch_default, AppError::BadRequest(_)));

    // Create temporary test project
    let proj = create_project(
        &pool,
        &ProjectCreateRequest {
            name: "テスト案件_rust_db".to_string(),
            description: "統合テスト用".to_string(),
            color: "emerald".to_string(),
        },
    )
    .await
    .unwrap();
    assert!(proj.id.starts_with("prj_"));
    assert!(!proj.archived);
    assert!(!proj.pinned);
    assert_eq!(proj.archived_at, None);

    // Update project (rename, color, pin)
    let updated_proj = update_project(
        &pool,
        &proj.id,
        &ProjectUpdateRequest {
            name: Some("テスト案件_更新済".to_string()),
            description: None,
            color: Some("violet".to_string()),
            archived: None,
            pinned: Some(true),
        },
    )
    .await
    .unwrap();
    assert_eq!(updated_proj.name, "テスト案件_更新済");
    assert_eq!(updated_proj.color, "violet");
    assert!(updated_proj.pinned);

    // Pinned project must sort first ahead of default
    let pinned_list = list_projects(&pool, false).await.unwrap();
    assert_eq!(pinned_list.projects[0].id, proj.id);

    // Create article + case annotations
    let ann_art = create_annotation(
        &pool,
        &AnnotationCreateRequest {
            project_id: proj.id.clone(),
            target_kind: TargetKind::Article,
            law_path: Some("act/1947/049".to_string()),
            file: Some("art-039.md".to_string()),
            case_id: None,
            target_title: "労働基準法 第三十九条".to_string(),
            line_no: 5,
            para_num: Some(1),
            quote_text: "年次有給休暇を与えなければならない。".to_string(),
            memo: "年5日取得義務の確認".to_string(),
            color: HighlightColor::Amber,
            tags: vec!["#労働法, 有給".to_string()],
        },
    )
    .await
    .unwrap();
    assert_eq!(ann_art.tags, vec!["労働法", "有給"]);

    let ann_case = create_annotation(
        &pool,
        &AnnotationCreateRequest {
            project_id: proj.id.clone(),
            target_kind: TargetKind::Case,
            law_path: None,
            file: None,
            case_id: Some("87617".to_string()),
            target_title: "最高裁 87617".to_string(),
            line_no: 12,
            para_num: None,
            quote_text: "主文".to_string(),
            memo: "判例チェック".to_string(),
            color: HighlightColor::Rose,
            tags: vec!["判例".to_string()],
        },
    )
    .await
    .unwrap();

    // Filter annotations
    let filtered = list_annotations(
        &pool,
        &AnnotationListFilter {
            project_id: Some(&proj.id),
            tag: Some("有給"),
            q: Some("取得義務"),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.items[0].id, ann_art.id);

    // Update annotation
    let patched = update_annotation(
        &pool,
        &ann_art.id,
        &AnnotationUpdateRequest {
            memo: Some("更新後メモ".to_string()),
            color: Some(HighlightColor::Sky),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(patched.memo, "更新後メモ");
    assert_eq!(patched.color, HighlightColor::Sky);

    // Export Markdown & JSON
    let md = export_project(&pool, &proj.id, "markdown").await.unwrap();
    assert_eq!(md.format, ExportFormat::Markdown);
    assert!(md.content.contains("## 条文メモ・ハイライト"));
    assert!(md.content.contains("## 判例メモ・ハイライト"));
    assert!(md.content.contains("更新後メモ"));

    let js = export_project(&pool, &proj.id, "json").await.unwrap();
    assert_eq!(js.format, ExportFormat::Json);
    assert!(js.content.contains("\"article_count\": 1"));
    assert!(js.content.contains("\"case_count\": 1"));

    // Duplicate project (clones project + annotations)
    let dup = duplicate_project(&pool, &proj.id, Some("複製テスト案件"), None)
        .await
        .unwrap();
    assert_ne!(dup.id, proj.id);
    assert_eq!(dup.name, "複製テスト案件");
    assert_eq!(dup.note_count, 2);
    assert!(!dup.pinned);
    assert!(!dup.archived);

    // Archive and restore project
    let archived = update_project(
        &pool,
        &dup.id,
        &ProjectUpdateRequest {
            archived: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(archived.archived);
    assert!(archived.archived_at.is_some());

    let active_only = list_projects(&pool, false).await.unwrap();
    assert!(!active_only.projects.iter().any(|p| p.id == dup.id));

    let with_archived = list_projects(&pool, true).await.unwrap();
    assert!(with_archived.projects.iter().any(|p| p.id == dup.id && p.archived));

    let restored = update_project(
        &pool,
        &dup.id,
        &ProjectUpdateRequest {
            archived: Some(false),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(!restored.archived);
    assert_eq!(restored.archived_at, None);

    // Clean up so live Postgres stays spotless
    delete_project(&pool, &dup.id).await.unwrap();
    delete_annotation(&pool, &ann_case.id).await.unwrap();
    let deleted_id = delete_project(&pool, &proj.id).await.unwrap();
    assert_eq!(deleted_id, proj.id);
}

#[tokio::test]
async fn test_wave5_activity_history_and_preferences() {
    let pool = create_pool(&db_url()).await.unwrap();
    let test_user = "__test_rust_db_user__";

    // Clean slate for test user
    let _ = clear_activity(&pool, Some(test_user), None).await;
    let _ = sqlx::query("DELETE FROM user_preferences WHERE user_id = $1")
        .bind(test_user)
        .execute(&pool)
        .await;

    // 1. Preferences default -> save -> reload roundtrip
    let def_prefs = get_preferences(&pool, test_user).await.unwrap();
    assert_eq!(def_prefs.font_size, 15);
    assert_eq!(def_prefs.layout_preset, "standard");
    assert!(def_prefs.legal_terms_guide);

    let custom_prefs = UserPreferences {
        layout_preset: "research".to_string(),
        font_family: "serif".to_string(),
        font_size: 18,
        line_height: "relaxed".to_string(),
        max_width: "wide".to_string(),
        okurigana_mode: "both".to_string(),
        legal_terms_guide: true,
        ruby_guide: true,
        default_thinking_mode: "deep".to_string(),
        zen_mode: false,
        active_project_id: "default".to_string(),
    };
    let saved = save_preferences(&pool, test_user, &custom_prefs)
        .await
        .unwrap();
    assert_eq!(saved, custom_prefs);
    let loaded = get_preferences(&pool, test_user).await.unwrap();
    assert_eq!(loaded, custom_prefs);

    // 2. Activity history: record + 15s dedup + filter by kind & keyword + delete + clear
    let first = record_activity(
        &pool,
        Some(test_user),
        &ActivityLogCreateRequest {
            kind: "search".to_string(),
            action: "search_query".to_string(),
            title: "有給休暇".to_string(),
            query_text: Some("有給休暇".to_string()),
            metadata: json!({"scope": "all"}),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // Identical consecutive call within 15s must deduplicate to same row id
    let dup = record_activity(
        &pool,
        Some(test_user),
        &ActivityLogCreateRequest {
            kind: "search".to_string(),
            action: "search_query".to_string(),
            title: "有給休暇".to_string(),
            query_text: Some("有給休暇".to_string()),
            metadata: json!({"scope": "all"}),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(dup.id, first.id);

    let second = record_activity(
        &pool,
        Some(test_user),
        &ActivityLogCreateRequest {
            kind: "article".to_string(),
            action: "open_article".to_string(),
            title: "労働基準法 第三十九条".to_string(),
            target_kind: Some("article".to_string()),
            law_path: Some("act/1947/049".to_string()),
            file: Some("art-039.md".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_ne!(second.id, first.id);

    let all_hist = list_activity(&pool, Some(test_user), None, None, 50, 0)
        .await
        .unwrap();
    assert_eq!(all_hist.total, 2);
    assert_eq!(all_hist.items[0].id, second.id); // newest first

    let search_only = list_activity(&pool, Some(test_user), Some("search"), Some("有給"), 50, 0)
        .await
        .unwrap();
    assert_eq!(search_only.total, 1);
    assert_eq!(search_only.items[0].id, first.id);

    let del_one = delete_activity_for_user(&pool, Some(test_user), second.id)
        .await
        .unwrap();
    assert_eq!(del_one, second.id);

    let cleared = clear_activity(&pool, Some(test_user), None).await.unwrap();
    assert_eq!(cleared, 1);

    // Clean up test preference row
    sqlx::query("DELETE FROM user_preferences WHERE user_id = $1")
        .bind(test_user)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn test_analytics_and_global_cache() {
    let pool = create_pool(&db_url()).await.unwrap();

    let overview = get_analytics_overview(&pool, vec![], vec![], 0, 0, 0, 0)
        .await
        .unwrap();
    assert_eq!(overview.total_laws, 8_999);
    assert_eq!(overview.total_articles, 435_117);
    assert_eq!(overview.total_cases, 59_447);
    assert_eq!(overview.total_cross_refs, 432_935);
    assert_eq!(overview.total_diagnostics, 17_940);
    assert!(!overview.cases_by_year.is_empty());
    assert!(!overview.top_cited_laws.is_empty());
    assert!(!overview.top_cited_articles.is_empty());
    assert!(!overview.top_crossref_laws.is_empty());
    assert!(!overview.top_amended_laws.is_empty());

    let trend = get_article_trend(&pool, "act/1896/089", "art-709.md", None)
        .await
        .unwrap();
    assert!(trend.total_cases > 2_000);
    assert!(trend.peak_year.is_some());
    assert!(trend.peak_count > 0);

    // Pre-warmed global_law_cache entry must exist
    let prewarmed = get_cached_json(&pool, "list_jurisdictions").await.unwrap();
    assert!(prewarmed.is_some(), "list_jurisdictions should be migrated");

    // Roundtrip + cleanup
    let test_key = "__rust_db_test_cache_key__";
    set_cached_json(&pool, test_key, "test", &json!({"ok": true}), 3600)
        .await
        .unwrap();
    let (val, is_fresh) = get_cached_json(&pool, test_key)
        .await
        .unwrap()
        .expect("cached key exists");
    assert_eq!(val["ok"], true);
    assert!(is_fresh);
    delete_cached_json(&pool, test_key).await.unwrap();
}

#[tokio::test]
async fn test_workspace_owner_isolation() {
    let pool = create_pool(&db_url()).await.unwrap();
    let user_a = "owner-iso-user-a";
    let user_b = "owner-iso-user-b";

    let proj_a = create_project_for_user(
        &pool,
        Some(user_a),
        &ProjectCreateRequest {
            name: "User A Private Case".into(),
            description: "Confidential".into(),
            color: "rose".into(),
        },
    )
    .await
    .unwrap();

    // User A sees own project; User B does NOT
    let list_a = list_projects_for_user(&pool, Some(user_a), true)
        .await
        .unwrap();
    assert!(list_a.projects.iter().any(|p| p.id == proj_a.id));
    let list_b = list_projects_for_user(&pool, Some(user_b), true)
        .await
        .unwrap();
    assert!(!list_b.projects.iter().any(|p| p.id == proj_a.id));

    assert!(matches!(
        get_project_for_user(&pool, Some(user_b), &proj_a.id).await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        update_project_for_user(
            &pool,
            Some(user_b),
            &proj_a.id,
            &ProjectUpdateRequest {
                name: Some("Hijacked".into()),
                ..Default::default()
            }
        )
        .await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        export_project_for_user(&pool, Some(user_b), &proj_a.id, "json").await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        delete_project_for_user(&pool, Some(user_b), &proj_a.id).await,
        Err(AppError::NotFound(_))
    ));

    // Annotations created by User A are invisible & unmodifiable by User B
    let ann_a = create_annotation_for_user(
        &pool,
        Some(user_a),
        &AnnotationCreateRequest {
            project_id: proj_a.id.clone(),
            target_kind: TargetKind::Article,
            law_path: Some("act/1947/049".into()),
            file: Some("art-039.md".into()),
            case_id: None,
            target_title: "労働基準法 第三十九条".into(),
            line_no: 3,
            para_num: Some(1),
            quote_text: "使用者".into(),
            memo: "Secret note A".into(),
            color: HighlightColor::Amber,
            tags: vec!["private".into()],
        },
    )
    .await
    .unwrap();

    // User B cannot attach an annotation to User A's project
    assert!(matches!(
        create_annotation_for_user(
            &pool,
            Some(user_b),
            &AnnotationCreateRequest {
                project_id: proj_a.id.clone(),
                target_kind: TargetKind::Article,
                law_path: Some("act/1947/049".into()),
                file: Some("art-039.md".into()),
                case_id: None,
                target_title: "test".into(),
                line_no: 3,
                para_num: Some(1),
                quote_text: "q".into(),
                memo: "m".into(),
                color: HighlightColor::Sky,
                tags: vec![],
            },
        )
        .await,
        Err(AppError::NotFound(_))
    ));

    let anns_b = list_annotations(
        &pool,
        &AnnotationListFilter {
            user_id: Some(user_b),
            project_id: Some(&proj_a.id),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(anns_b.total, 0);

    assert!(matches!(
        update_annotation_for_user(
            &pool,
            Some(user_b),
            &ann_a.id,
            &AnnotationUpdateRequest {
                memo: Some("hijack".into()),
                ..Default::default()
            }
        )
        .await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        delete_annotation_for_user(&pool, Some(user_b), &ann_a.id).await,
        Err(AppError::NotFound(_))
    ));

    // User A can clean up their own annotation & project
    delete_annotation_for_user(&pool, Some(user_a), &ann_a.id)
        .await
        .unwrap();
    delete_project_for_user(&pool, Some(user_a), &proj_a.id)
        .await
        .unwrap();
}
