//! Comprehensive end-to-end route integration tests for all Wave 1-5 endpoints:
//! original 44-endpoint parity suite, Auth/Setup-Key/Cookie protection,
//! AI v2 persistent config + sessions + real-time SSE streaming,
//! Search & Activity History, User Preferences, and Upgraded Project Lifecycle.

use std::sync::Arc;

use lawide_server::{build_router, AppState, ServerConfig};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

static LIVE_DB_TEST_LOCK: Mutex<()> = Mutex::const_new(());

async fn spawn_live_server_with_auth(auth_enabled: bool) -> (String, reqwest::Client, Arc<AppState>) {
    let mut config = ServerConfig::from_env();
    config.database_url = lawide_db::resolve_safe_test_database_url().expect(
        "Refusing to run routes_integration against live DB. \
         Set LAWIDE_TEST_DATABASE_URL=postgres://lawide:lawide@127.0.0.1:5433/lawide_test",
    );
    config.auth_enabled = auth_enabled;
    let state: Arc<AppState> = AppState::initialize(config)
        .await
        .expect("Failed to initialize AppState against dedicated Postgres test DB & repos");
    let app = build_router(Arc::clone(&state));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    (format!("http://{addr}"), client, state)
}

#[tokio::test]
async fn test_all_44_endpoints_parity_edge_cases_and_security() {
    let _guard = LIVE_DB_TEST_LOCK.lock().await;
    let (base, client, _state) = spawn_live_server_with_auth(false).await;

    // -----------------------------------------------------------------------
    // 1. Health & CORS
    // -----------------------------------------------------------------------
    let r = client
        .get(format!("{base}/api/health"))
        .header("Origin", "http://localhost:5173")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(
        r.headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("http://localhost:5173")
    );
    let health: Value = r.json().await.unwrap();
    assert_eq!(health["status"], "ok");
    assert_eq!(health["repo_ready"], true);
    assert_eq!(health["index_ready"], true);
    assert_eq!(health["total_laws"], 8999);
    assert_eq!(health["mishiko_laws_count"], 707);
    assert_eq!(health["caselaw_ready"], true);
    assert_eq!(health["caselaw_index_ready"], true);
    assert_eq!(health["total_cases"], 59447);
    assert_eq!(health["crossref_index_ready"], true);
    assert_eq!(health["diagnostics_index_ready"], true);
    assert_eq!(health["workspace_ready"], true);
    assert_eq!(health["assistant_ready"], true);
    assert_eq!(health["comparative_ready"], true);
    assert_eq!(health["glossary_terms_count"], 307);

    // -----------------------------------------------------------------------
    // 2. Laws & TOC (including empty query params)
    // -----------------------------------------------------------------------
    let laws_empty: Value = client
        .get(format!(
            "{base}/api/laws?q=&kind=&has_mishiko=&featured=&limit=&offset="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(laws_empty["total"], 8999);

    let laws_feat: Value = client
        .get(format!("{base}/api/laws?featured=true"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(laws_feat["items"].as_array().unwrap().len(), 20);

    let toc: Value = client
        .get(format!("{base}/api/law/toc?law=act/1947/049"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(toc["law"]["title"], "労働基準法");
    assert!(toc["articles"].as_array().unwrap().len() > 100);
    assert!(toc["definitions_count"].as_i64().unwrap() > 0);

    // -----------------------------------------------------------------------
    // 3. Articles (all 9 endpoints + oldest diff + predates_history hover)
    // -----------------------------------------------------------------------
    let art: Value = client
        .get(format!(
            "{base}/api/article?law=act/1947/049&file=art-039.md&date=&branch="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(art["article_num"], "第三十九条");
    assert_eq!(art["outgoing_refs"].as_array().unwrap().len(), 21);

    // Hover Time-Travel Sync: amended_since = true on 2018-01-01
    let hover_2018: Value = client
        .get(format!(
            "{base}/api/hover?law=act/1947/049&file=art-039.md&date=2018-01-01&compare_current=true&para=&item="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(hover_2018["amended_since"], true);
    assert_eq!(hover_2018["predates_history"], false);

    // Hover predating e-Gov history: MUST return HTTP 200 with predates_history = true!
    let hover_1965_resp = client
        .get(format!(
            "{base}/api/hover?law=act/1896/089&file=art-709.md&date=1965-01-01&compare_current=true"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(hover_1965_resp.status(), 200);
    let hover_1965: Value = hover_1965_resp.json().await.unwrap();
    assert_eq!(hover_1965["predates_history"], true);

    // Blame & History
    let blame: Value = client
        .get(format!(
            "{base}/api/article/blame?law=act/1947/049&file=art-039.md"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!blame["lines"].as_array().unwrap().is_empty());

    let hist: Value = client
        .get(format!(
            "{base}/api/article/history?law=act/1947/049&file=art-039.md"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let revisions = hist["revisions"].as_array().unwrap();
    assert!(revisions.len() >= 2);
    let oldest_sha = revisions.last().unwrap()["commit_sha"].as_str().unwrap();

    // Diff oldest revision edge case -> from_label == "(初版以前)"
    let diff_oldest: Value = client
        .get(format!(
            "{base}/api/article/diff?law=act/1947/049&file=art-039.md&to_sha={oldest_sha}&from_sha=&from_date=&to_date="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(diff_oldest["from_label"], "(初版以前)");
    assert_eq!(diff_oldest["from_text"], "");

    // Mishiko article
    let art_mishiko: Value = client
        .get(format!(
            "{base}/api/article/mishiko?law=act/2003/057&file=art-042.md"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(art_mishiko["has_changes"], true);

    // Junyo (6 expansions on 個人情報保護法42条)
    let junyo: Value = client
        .get(format!(
            "{base}/api/article/junyo?law=act/2003/057&file=art-042.md&date="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(junyo["count"], 6);

    // References (same-law + cross-law incoming)
    let refs: Value = client
        .get(format!(
            "{base}/api/article/references?law=act/1947/049&file=art-039.md"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(refs["crossref_index_ready"], true);
    assert!(refs["cross_law_incoming_total"].as_i64().unwrap() > 0);
    assert!(!refs["incoming"].as_array().unwrap().is_empty());

    // Graph
    let graph: Value = client
        .get(format!(
            "{base}/api/article/graph?law=act/1947/049&file=art-039.md&max_incoming=&max_outgoing=&max_cases="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(graph["crossref_index_ready"], true);
    assert!(!graph["nodes"].as_array().unwrap().is_empty());

    // -----------------------------------------------------------------------
    // 4. Mishiko Upcoming & Calendar
    // -----------------------------------------------------------------------
    let upcoming: Value = client
        .get(format!("{base}/api/mishiko/upcoming?q=&limit="))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(upcoming["total_laws"], 707);

    let cal: Value = client
        .get(format!("{base}/api/mishiko/calendar?year=&month="))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cal["total_laws"], 707);
    assert!(!cal["months"].as_array().unwrap().is_empty());

    // -----------------------------------------------------------------------
    // 5. PGroonga Search
    // -----------------------------------------------------------------------
    let search: Value = client
        .get(format!(
            "{base}/api/search?q=%E6%9C%89%E7%B5%A6&scope=all&kind=&law=&limit="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!search["articles"].as_array().unwrap().is_empty());
    assert!(search["articles"][0]["snippet"]
        .as_str()
        .unwrap()
        .contains("<mark>"));

    // -----------------------------------------------------------------------
    // 6. Case Law (empty query params + live amended_since)
    // -----------------------------------------------------------------------
    let cstats: Value = client
        .get(format!("{base}/api/cases/stats"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cstats["total_cases"], 59447);

    let clist: Value = client
        .get(format!(
            "{base}/api/cases?q=&court=&court_group=&year=&year_from=&year_to=&case_type=&law=&file=&sort=&limit=&offset="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(clist["total"], 59447);

    let cdetail: Value = client
        .get(format!("{base}/api/case?id=87617"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cdetail["case"]["case_id"], "87617");
    let has_amended = cdetail["cited_statutes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["amended_since"] == true);
    assert!(has_amended, "Case 87617 should flag amended_since=true");

    let acases: Value = client
        .get(format!(
            "{base}/api/article/cases?law=act/1896/089&file=art-709.md&limit="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(acases["total_exact"].as_i64().unwrap() >= 2500);

    // -----------------------------------------------------------------------
    // 7. Workspace CRUD (all 9 endpoints + cleanup so DB stays clean!)
    // -----------------------------------------------------------------------
    let del_default = client
        .delete(format!("{base}/api/workspace/projects/default"))
        .send()
        .await
        .unwrap();
    assert_eq!(del_default.status(), 400);

    let create_proj = client
        .post(format!("{base}/api/workspace/projects"))
        .json(&json!({ "name": "__test_rust_server__", "description": "integration test", "color": "emerald" }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_proj.status(), 201);
    let proj: Value = create_proj.json().await.unwrap();
    let proj_id = proj["id"].as_str().unwrap().to_string();

    let upd_proj: Value = client
        .patch(format!("{base}/api/workspace/projects/{proj_id}"))
        .json(&json!({ "description": "updated" }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(upd_proj["description"], "updated");

    let create_ann = client
        .post(format!("{base}/api/workspace/annotations"))
        .json(&json!({
            "project_id": proj_id,
            "target_kind": "article",
            "law_path": "act/1947/049",
            "file": "art-039.md",
            "target_title": "労働基準法 第三十九条",
            "line_no": 3,
            "memo": "integration memo",
            "color": "amber",
            "tags": ["有給"]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_ann.status(), 201);
    let ann: Value = create_ann.json().await.unwrap();
    let ann_id = ann["id"].as_str().unwrap().to_string();

    let list_ann: Value = client
        .get(format!(
            "{base}/api/workspace/annotations?project_id={proj_id}&target_kind=&law=&file=&case_id=&tag=&color=&q="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list_ann["total"], 1);

    let upd_ann: Value = client
        .patch(format!("{base}/api/workspace/annotations/{ann_id}"))
        .json(&json!({ "memo": "updated memo" }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(upd_ann["memo"], "updated memo");

    let exp: Value = client
        .get(format!(
            "{base}/api/workspace/projects/{proj_id}/export?format=markdown"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(exp["content"].as_str().unwrap().contains("updated memo"));

    let del_ann: Value = client
        .delete(format!("{base}/api/workspace/annotations/{ann_id}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(del_ann["deleted"], true);

    let del_proj: Value = client
        .delete(format!("{base}/api/workspace/projects/{proj_id}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(del_proj["deleted"], true);

    // -----------------------------------------------------------------------
    // 8. Compliance, Diagnostics, Analytics
    // -----------------------------------------------------------------------
    let comp_presets: Value = client
        .get(format!("{base}/api/compliance/presets"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let first_preset_text = comp_presets["presets"][0]["text"].as_str().unwrap();
    let comp_check: Value = client
        .post(format!("{base}/api/compliance/check"))
        .json(&json!({ "text": first_preset_text, "title": "テスト" }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(comp_check["summary"]["total_findings"].as_i64().unwrap() > 0);

    let art_diag: Value = client
        .get(format!(
            "{base}/api/article/diagnostics?law=act/2003/057&file=art-002.md"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(art_diag["index_ready"], true);

    let diag_ov: Value = client
        .get(format!(
            "{base}/api/diagnostics/overview?reviewed_only=true&category=&severity=&q=&law=&limit=&offset="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(diag_ov["total_flags"], 17940);

    let an_ov: Value = client
        .get(format!("{base}/api/analytics/overview"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(an_ov["total_laws"], 8999);
    assert_eq!(an_ov["total_cases"], 59447);

    let an_trend: Value = client
        .get(format!(
            "{base}/api/analytics/article-trend?law=act/1896/089&file=art-709.md"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(an_trend["total_cases"].as_i64().unwrap() >= 2500);

    // -----------------------------------------------------------------------
    // 9. Assistant (5 endpoints + SSRF guard)
    // -----------------------------------------------------------------------
    let asst_status: Value = client
        .get(format!("{base}/api/assistant/status"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(asst_status["active_provider"], "local");

    let ssrf_meta = client
        .post(format!("{base}/api/assistant/config"))
        .json(&json!({ "provider": "openai_compat", "base_url": "http://169.254.169.254/latest/meta-data" }))
        .send()
        .await
        .unwrap();
    assert_eq!(ssrf_meta.status(), 400);

    let ssrf_file = client
        .post(format!("{base}/api/assistant/config"))
        .json(&json!({ "provider": "openai_compat", "base_url": "file:///etc/passwd" }))
        .send()
        .await
        .unwrap();
    assert_eq!(ssrf_file.status(), 400);

    let chat: Value = client
        .post(format!("{base}/api/assistant/chat"))
        .json(&json!({
            "target_kind": "article",
            "law_path": "act/1947/049",
            "file": "art-039.md",
            "action": "explain"
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(chat["provider_used"], "local");
    assert!(!chat["citations"].as_array().unwrap().is_empty());
    if let Some(sid) = chat["session_id"].as_str() {
        let _ = client
            .delete(format!("{base}/api/assistant/sessions/{sid}"))
            .send()
            .await;
    }

    let prompt: Value = client
        .post(format!("{base}/api/assistant/context-prompt"))
        .json(&json!({
            "target_kind": "article",
            "law_path": "act/1947/049",
            "file": "art-039.md"
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(prompt["char_count"].as_i64().unwrap() > 500);

    // -----------------------------------------------------------------------
    // 10. Bilingual & Comparative (5 endpoints)
    // -----------------------------------------------------------------------
    let biling: Value = client
        .get(format!(
            "{base}/api/bilingual/article?law=act/1947/049&file=art-039.md"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(biling["has_official_translation"], true);

    let biling_non_curated: Value = client
        .get(format!(
            "{base}/api/bilingual/article?law=act/1947/049&file=art-037.md"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(biling_non_curated["has_official_translation"], false);
    assert!(!biling_non_curated["glossary_terms"]
        .as_array()
        .unwrap()
        .is_empty());

    let cpresets: Value = client
        .get(format!("{base}/api/comparative/presets"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cpresets["presets"].as_array().unwrap().len(), 7);

    let cjur: Value = client
        .get(format!("{base}/api/comparative/jurisdictions"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!cjur["jurisdictions"].as_array().unwrap().is_empty());

    let cprov: Value = client
        .get(format!(
            "{base}/api/comparative/provision?path=united-states/federal/usc/title-17/107.md&date="
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(cprov["raw_text"].as_str().unwrap().len() > 100);

    // Assistant /test with invalid provider key -> clean HTTP 200 JSON { ok: false }
    let asst_test: Value = client
        .post(format!("{base}/api/assistant/test"))
        .json(&json!({ "provider": "local" }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(asst_test["ok"], true);

    // -----------------------------------------------------------------------
    // 11. Security, Error Handling, CORS Preflight & Static SPA
    // -----------------------------------------------------------------------
    // CORS preflight with credentials + custom headers
    let preflight = client
        .request(reqwest::Method::OPTIONS, format!("{base}/api/assistant/chat"))
        .header("Origin", "http://localhost:5173")
        .header("Access-Control-Request-Method", "POST")
        .header("Access-Control-Request-Headers", "content-type")
        .send()
        .await
        .unwrap();
    assert_eq!(preflight.status(), 200);
    assert_eq!(
        preflight
            .headers()
            .get("access-control-allow-credentials")
            .and_then(|v| v.to_str().ok()),
        Some("true")
    );

    // Unknown /api/* -> 404 JSON
    let nope = client.get(format!("{base}/api/nope")).send().await.unwrap();
    assert_eq!(nope.status(), 404);
    let nope_json: Value = nope.json().await.unwrap();
    assert_eq!(nope_json["detail"], "API endpoint not found");

    // Path traversal & invalid param probes -> ALL 400
    for bad_url in [
        format!("{base}/api/article?law=../../etc&file=passwd.md"),
        format!("{base}/api/article?law=act/1947/049&file=../../etc/passwd"),
        format!("{base}/api/article?law=act/1947/049&file=art-039.md&branch=develop"),
        format!("{base}/api/hover?law=act/1947/049&file=art-039.md&para=0"),
        format!("{base}/api/case"),
        format!("{base}/api/case?id=../../etc/passwd"),
        format!("{base}/api/cases?sort=invalid"),
        format!("{base}/api/search?q=test&scope=invalid"),
        format!("{base}/api/diagnostics/overview?severity=critical"),
        format!("{base}/api/laws?limit=999"),
        format!("{base}/api/comparative/provision?path=../../etc/passwd"),
        format!("{base}/api/cases?year=notanumber"),
        format!("{base}/api/article?law=act/1947/049&file=art-039.md&date=bad-date"),
        format!("{base}/api/article/diff?law=act/1947/049&file=art-039.md&from_sha=zzzz"),
        format!("{base}/..%2f..%2fetc%2fpasswd"),
    ] {
        let resp = client.get(&bad_url).send().await.unwrap();
        assert_eq!(
            resp.status(),
            400,
            "Expected HTTP 400 for probe: {bad_url}"
        );
        let body: Value = resp.json().await.unwrap();
        assert!(
            body.get("detail").and_then(Value::as_str).is_some(),
            "Expected JSON detail for probe: {bad_url}"
        );
    }

    // POST path traversal on assistant/chat -> 400
    let bad_chat = client
        .post(format!("{base}/api/assistant/chat"))
        .json(&json!({
            "target_kind": "article",
            "law_path": "../../etc",
            "file": "passwd.md",
            "action": "explain"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_chat.status(), 400);

    // Static SPA, root files & real /assets/* file
    let idx = client.get(format!("{base}/")).send().await.unwrap();
    assert_eq!(idx.status(), 200);
    assert!(idx.text().await.unwrap().contains("<!doctype html>"));

    let fav = client.get(format!("{base}/favicon.svg")).send().await.unwrap();
    assert_eq!(fav.status(), 200);

    let assets_dir = std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../frontend/dist/assets"
    ));
    if let Ok(mut entries) = std::fs::read_dir(assets_dir) {
        if let Some(Ok(entry)) = entries.next() {
            let fname = entry.file_name().to_string_lossy().to_string();
            let asset_resp = client
                .get(format!("{base}/assets/{fname}"))
                .send()
                .await
                .unwrap();
            assert_eq!(asset_resp.status(), 200);
        }
    }

    // Clean up auto-logged search activity created during parity test
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let _ = client.delete(format!("{base}/api/history")).send().await;
}

fn extract_cookie_pair(resp: &reqwest::Response, cookie_name: &str) -> Option<String> {
    for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(first) = s.split(';').next() {
                if first.starts_with(&format!("{cookie_name}=")) {
                    return Some(first.to_string());
                }
            }
        }
    }
    None
}

#[tokio::test]
async fn test_wave5_auth_ai_sse_history_prefs_and_projects() {
    let _guard = LIVE_DB_TEST_LOCK.lock().await;
    let (base, client, state) = spawn_live_server_with_auth(true).await;

    // -----------------------------------------------------------------------
    // 1. Unauthenticated access: protected /api/* -> 401, public -> 200
    // -----------------------------------------------------------------------
    for protected in [
        format!("{base}/api/laws"),
        format!("{base}/api/history"),
        format!("{base}/api/user/preferences"),
        format!("{base}/api/assistant/sessions"),
        format!("{base}/api/workspace/projects"),
    ] {
        let r = client.get(&protected).send().await.unwrap();
        assert_eq!(r.status(), 401, "Expected 401 for unauthenticated {protected}");
    }

    let health = client.get(format!("{base}/api/health")).send().await.unwrap();
    assert_eq!(health.status(), 200);

    let spa = client.get(format!("{base}/")).send().await.unwrap();
    assert_eq!(spa.status(), 200);

    let setup_status: Value = client
        .get(format!("{base}/api/auth/setup-status"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(setup_status["auth_enabled"], true);
    assert_eq!(setup_status["needs_setup"], true);
    assert_eq!(setup_status["authenticated"], false);

    // -----------------------------------------------------------------------
    // 2. First-Time Setup Key -> Session Cookie -> Authenticated API access
    // -----------------------------------------------------------------------
    let issued: Value = client
        .post(format!("{base}/api/auth/setup/issue-key"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let setup_key = issued["setup_key"].as_str().unwrap().to_string();
    assert!(setup_key.starts_with("LAWIDE-"));

    let login_resp = client
        .post(format!("{base}/api/auth/setup/login-with-key"))
        .json(&json!({ "setup_key": setup_key }))
        .send()
        .await
        .unwrap();
    assert_eq!(login_resp.status(), 200);
    let cookie = extract_cookie_pair(&login_resp, "lawide_session")
        .expect("Expected HttpOnly lawide_session Set-Cookie header");
    let login_body: Value = login_resp.json().await.unwrap();
    assert_eq!(login_body["authenticated"], true);
    let user_id = login_body["user"]["id"].as_str().unwrap().to_string();

    let authed_laws = client
        .get(format!("{base}/api/laws?featured=true"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(authed_laws.status(), 200);

    // -----------------------------------------------------------------------
    // 3. Persistent AI Config (Deep Thinking) + Reload + Live SSE Stream + Sessions
    // -----------------------------------------------------------------------
    let cfg_resp: Value = client
        .post(format!("{base}/api/assistant/config"))
        .header(reqwest::header::COOKIE, &cookie)
        .json(&json!({
            "provider": "local",
            "thinking_mode": "deep",
            "temperature": 0.2
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cfg_resp["thinking_mode"], "deep");
    assert_eq!(cfg_resp["persisted"], true);

    // Verify a brand-new AssistantService restores config cleanly from PostgreSQL
    let reloaded_asst = lawide_ai::AssistantService::new();
    assert!(reloaded_asst.load_from_db(&state.pool).await.unwrap());
    let reloaded_status = reloaded_asst.get_status().await;
    assert_eq!(reloaded_status.thinking_mode, "deep");
    assert!(reloaded_status.persisted);

    // Create a test project so we can link an AI session & test full project lifecycle
    let proj_resp: Value = client
        .post(format!("{base}/api/workspace/projects"))
        .header(reqwest::header::COOKIE, &cookie)
        .json(&json!({
            "name": "__wave5_server_proj__",
            "description": "Wave 5 test",
            "color": "emerald"
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let proj_id = proj_resp["id"].as_str().unwrap().to_string();

    // Real-time SSE Streaming (`POST /api/assistant/chat/stream`) with gzip requested
    let sse_resp = client
        .post(format!("{base}/api/assistant/chat/stream"))
        .header(reqwest::header::COOKIE, &cookie)
        .header(reqwest::header::ACCEPT, "text/event-stream")
        .header(reqwest::header::ACCEPT_ENCODING, "gzip")
        .json(&json!({
            "target_kind": "article",
            "law_path": "act/1947/049",
            "file": "art-039.md",
            "action": "explain",
            "project_id": proj_id,
            "thinking_mode": "deep"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(sse_resp.status(), 200);
    let ct = sse_resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        ct.contains("text/event-stream"),
        "Expected text/event-stream, got {ct}"
    );
    assert!(
        sse_resp.headers().get(reqwest::header::CONTENT_ENCODING).is_none(),
        "SSE must not be gzip-compressed"
    );

    let sse_body = sse_resp.text().await.unwrap();
    assert!(sse_body.contains("event: step"), "Missing SSE step event");
    assert!(
        sse_body.contains("event: thinking"),
        "Missing SSE thinking event"
    );
    assert!(sse_body.contains("event: delta"), "Missing SSE delta event");
    assert!(sse_body.contains("event: done"), "Missing SSE done event");

    // Extract persisted session_id from sessions list
    let sessions_list: Value = client
        .get(format!(
            "{base}/api/assistant/sessions?project_id={proj_id}&include_archived="
        ))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sessions_list["total"], 1);
    let stream_session_id = sessions_list["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // GET session detail
    let sess_detail: Value = client
        .get(format!("{base}/api/assistant/sessions/{stream_session_id}"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sess_detail["session"]["id"], stream_session_id);
    assert_eq!(sess_detail["messages"].as_array().unwrap().len(), 2);

    // PATCH session (rename, pin, archive)
    let sess_patched: Value = client
        .patch(format!("{base}/api/assistant/sessions/{stream_session_id}"))
        .header(reqwest::header::COOKIE, &cookie)
        .json(&json!({ "title": "有給休暇39条の深掘り", "pinned": true, "archived": true }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sess_patched["title"], "有給休暇39条の深掘り");
    assert_eq!(sess_patched["pinned"], true);
    assert_eq!(sess_patched["archived"], true);

    // POST explicit empty-body session & DELETE
    let created_sess: Value = client
        .post(format!("{base}/api/assistant/sessions"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let created_sess_id = created_sess["id"].as_str().unwrap().to_string();
    let del_sess: Value = client
        .delete(format!("{base}/api/assistant/sessions/{created_sess_id}"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(del_sess["deleted"], true);

    // -----------------------------------------------------------------------
    // 4. Upgraded Project Management (chat_count, export with chats, duplicate, archive, restore)
    // -----------------------------------------------------------------------
    let proj_export_md: Value = client
        .get(format!(
            "{base}/api/workspace/projects/{proj_id}/export?format=markdown"
        ))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(proj_export_md["content"]
        .as_str()
        .unwrap()
        .contains("有給休暇39条の深掘り"));

    let proj_dup: Value = client
        .post(format!("{base}/api/workspace/projects/{proj_id}/duplicate"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let dup_id = proj_dup["id"].as_str().unwrap().to_string();
    assert!(proj_dup["name"].as_str().unwrap().contains("(コピー)"));

    let proj_arch: Value = client
        .patch(format!("{base}/api/workspace/projects/{dup_id}"))
        .header(reqwest::header::COOKIE, &cookie)
        .json(&json!({ "archived": true, "pinned": true }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(proj_arch["archived"], true);
    assert!(proj_arch["archived_at"].as_str().is_some());

    let active_projects: Value = client
        .get(format!("{base}/api/workspace/projects?include_archived="))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!active_projects["projects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["id"] == dup_id));
    let main_proj = active_projects["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == proj_id)
        .unwrap();
    assert_eq!(main_proj["chat_count"], 1);

    let all_projects: Value = client
        .get(format!("{base}/api/workspace/projects?include_archived=true"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(all_projects["projects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["id"] == dup_id));

    // Archiving default project -> 400
    let arch_default = client
        .patch(format!("{base}/api/workspace/projects/default"))
        .header(reqwest::header::COOKIE, &cookie)
        .json(&json!({ "archived": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(arch_default.status(), 400);

    // -----------------------------------------------------------------------
    // 5. Activity History (auto-logged from GET /api/search + CRUD)
    // -----------------------------------------------------------------------
    let _search_resp: Value = client
        .get(format!("{base}/api/search?q=%E6%9C%89%E7%B5%A6&scope=all"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();

    // Give fire-and-forget tokio::spawn a brief moment to commit
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;

    let hist_search: Value = client
        .get(format!(
            "{base}/api/history?kind=search&q=%E6%9C%89%E7%B5%A6&limit=&offset="
        ))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(hist_search["total"], 1);
    assert_eq!(hist_search["items"][0]["query_text"], "有給");

    let hist_post: Value = client
        .post(format!("{base}/api/history"))
        .header(reqwest::header::COOKIE, &cookie)
        .json(&json!({
            "kind": "article",
            "action": "open_article",
            "title": "労働基準法 第三十九条",
            "target_kind": "article",
            "law_path": "act/1947/049",
            "file": "art-039.md"
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let hist_id = hist_post["id"].as_i64().unwrap();

    let hist_del_one: Value = client
        .delete(format!("{base}/api/history/{hist_id}"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(hist_del_one["deleted"], true);

    let hist_clear: Value = client
        .delete(format!("{base}/api/history?kind=search"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(hist_clear["deleted_count"], 1);

    // -----------------------------------------------------------------------
    // 6. User Reading / UX Preferences roundtrip
    // -----------------------------------------------------------------------
    let prefs_default: Value = client
        .get(format!("{base}/api/user/preferences"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(prefs_default["font_size"], 15);

    let prefs_saved: Value = client
        .put(format!("{base}/api/user/preferences"))
        .header(reqwest::header::COOKIE, &cookie)
        .json(&json!({
            "layout_preset": "research",
            "font_family": "serif",
            "font_size": 19,
            "line_height": "relaxed",
            "max_width": "wide",
            "okurigana_mode": "both",
            "legal_terms_guide": true,
            "ruby_guide": true,
            "default_thinking_mode": "deep",
            "zen_mode": false,
            "active_project_id": proj_id
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(prefs_saved["font_size"], 19);
    assert_eq!(prefs_saved["ruby_guide"], true);

    let prefs_reloaded: Value = client
        .get(format!("{base}/api/user/preferences"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(prefs_reloaded["font_size"], 19);
    assert_eq!(prefs_reloaded["okurigana_mode"], "both");

    // -----------------------------------------------------------------------
    // 7. Clean Teardown (leave PostgreSQL pristine for First-Time Setup!)
    // -----------------------------------------------------------------------
    let _ = client
        .delete(format!("{base}/api/assistant/sessions/{stream_session_id}"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await;
    let _ = client
        .delete(format!("{base}/api/workspace/projects/{dup_id}"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await;
    let _ = client
        .delete(format!("{base}/api/workspace/projects/{proj_id}"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await;

    sqlx::query("DELETE FROM user_preferences WHERE user_id = $1")
        .bind(&user_id)
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_activity_logs WHERE user_id = $1")
        .bind(&user_id)
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM ai_provider_configs")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM auth_setup_keys")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(&user_id)
        .execute(&state.pool)
        .await
        .unwrap();
}
