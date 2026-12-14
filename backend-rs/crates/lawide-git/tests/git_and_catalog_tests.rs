use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use lawide_git::{
    article_key_from_file, compute_article_diff, compute_inline_segments,
    extract_leading_chapters, extract_quick_article_header, jiten_place, parse_commit_metadata,
    parse_day_laws_field, GitService, LawCatalog,
};
use lawide_models::{AppError, DiffOp, DiffRowType};

const REAL_REPO_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../data/japan-law");

fn real_repo_dir() -> Option<PathBuf> {
    let p = PathBuf::from(REAL_REPO_PATH);
    if p.join(".git").exists() && p.join("data").join("laws.json").is_file() {
        Some(p)
    } else {
        None
    }
}

// ===========================================================================
// Pure Unit Tests (zero external filesystem/repo dependencies)
// ===========================================================================

#[test]
fn test_jiten_place_official_ordering() {
    let mut files = vec![
        "appdx/style-1.md",
        "appdx/table-1.md",
        "suppl/r8-60.md",
        "suppl/h30-71.md",
        "suppl/s22-97.md",
        "suppl/original.md",
        "main-appdx/table-1.md",
        "art-1000.md",
        "art-032-3-2.md",
        "art-032-3.md",
        "art-032-2.md",
        "art-032.md",
        "art-001.md",
        "main.md",
        "preamble.md",
        "enact.md",
        "title.md",
    ];
    files.sort_by(|a, b| jiten_place(a).cmp(&jiten_place(b)).then_with(|| a.cmp(b)));

    assert_eq!(
        files,
        vec![
            "title.md",
            "enact.md",
            "preamble.md",
            "main.md",
            "art-001.md",
            "art-032.md",
            "art-032-2.md",
            "art-032-3.md",
            "art-032-3-2.md",
            "art-1000.md",
            "main-appdx/table-1.md",
            "suppl/original.md",
            "suppl/s22-97.md",
            "suppl/h30-71.md",
            "suppl/r8-60.md",
            "appdx/table-1.md",
            "appdx/style-1.md",
        ]
    );
}

#[test]
fn test_article_key_and_header_extractors() {
    assert_eq!(article_key_from_file("art-039.md"), "39");
    assert_eq!(article_key_from_file("art-032-3-2.md"), "32-3-2");
    assert_eq!(article_key_from_file("suppl/art-001.md"), "suppl-1");
    assert_eq!(article_key_from_file("main.md"), "main");

    let sample = "## 第一編　総則\n\n## 第一章　通則\n\n（基本原則）\n\n第一条　私権は、公共の福祉に適合しなければならない。\n";
    let chapters = extract_leading_chapters(sample);
    assert_eq!(chapters, vec!["第一編　総則", "第一章　通則"]);
    let (num, cap) = extract_quick_article_header(sample, "art-001.md");
    assert_eq!(num, "第一条");
    assert_eq!(cap, "基本原則");

    let appdx = "# 別表第一（第三十三条関係）\n\n| 項目 | 値 |\n";
    let (num2, cap2) = extract_quick_article_header(appdx, "appdx/table-1.md");
    assert_eq!(num2, "別表第一");
    assert_eq!(cap2, "第三十三条関係");
}

#[test]
fn test_parse_commit_metadata_and_day_laws() {
    let body = "\
Promulgated: 2018-07-06 (平成三十年法律第七十一号)
In-force: 2019-04-01
Kind: correction
Stage: 2 of 3
Corrects: 322AC0000000049 2019-04-01..2020-03-31
Revision: 322AC0000000049_20190401_430AC0000000071
";
    let meta = parse_commit_metadata(
        "e321b4f6c7f3165d772a2f054138f1dd3f664b8b",
        "平成三十年法律第七十一号 (Act No. 71 of 2018)",
        "2019-04-01T12:00:00+09:00",
        "労働基準法: 2019-04-01 施行の版（改正履歴から補完）",
        body,
    );
    assert_eq!(meta.in_force.as_deref(), Some("2019-04-01"));
    assert_eq!(meta.promulgated.as_deref(), Some("2018-07-06"));
    assert_eq!(meta.kind.as_deref(), Some("correction"));
    assert_eq!(meta.stage.as_deref(), Some("2 of 3"));
    assert_eq!(meta.amending_laws, vec!["平成三十年法律第七十一号"]);
    assert!(!meta.is_documentation());
    assert!(!meta.is_initial_egov());

    let doc_meta = parse_commit_metadata(
        "963015d858d81f5c3392abe651f434d77f99b703",
        "Repo Bot",
        "2026-11-10T00:00:00+09:00",
        "Layout move",
        "Kind: documentation\n",
    );
    assert!(doc_meta.is_documentation());

    let baseline_meta = parse_commit_metadata(
        "69260c076f50d6298b447be6e5381ef210b85079",
        "e-Gov 法令検索 (デジタル庁)",
        "2026-07-17T12:00:00+09:00",
        "Baseline import",
        "Kind: baseline\nIn-force: 2026-07-17\nLabel: oldest version available\n",
    );
    assert!(baseline_meta.is_initial_egov());
    assert!(baseline_meta.amending_laws.is_empty());

    let parsed_dl = parse_day_laws_field(
        "505M60000100107 令和五年厚生労働省令第百七号; 105DF0000000337 (enacted); 505M60000100159 令和五年厚生労働省令第百五十九号",
    );
    assert_eq!(
        parsed_dl,
        vec![
            "令和五年厚生労働省令第百七号",
            "令和五年厚生労働省令第百五十九号"
        ]
    );
}

#[test]
fn test_diff_engine_japanese_inline_and_initial_revision() {
    let (old_segs, new_segs) = compute_inline_segments(
        "使用者は、十労働日の有給休暇を与えなければならない。",
        "使用者は、十日の有給休暇を与えなければならない。",
        0.35,
    );
    let old_reconstructed: String = old_segs.iter().map(|s| s.text.as_str()).collect();
    let new_reconstructed: String = new_segs.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(
        old_reconstructed,
        "使用者は、十労働日の有給休暇を与えなければならない。"
    );
    assert_eq!(
        new_reconstructed,
        "使用者は、十日の有給休暇を与えなければならない。"
    );
    assert!(old_segs.iter().any(|s| s.op == DiffOp::Delete && s.text == "労働"));

    let diff = compute_article_diff(
        "act/1947/049",
        "art-039.md",
        "",
        "（年次有給休暇）\n\n第三十九条　使用者は...\n",
        "(初版以前)",
        "2016-04-01",
        None,
        Some("abc12345".into()),
    );
    assert_eq!(diff.from_label, "(初版以前)");
    assert_eq!(diff.stats.added, 3);
    assert_eq!(diff.stats.deleted, 0);
    assert!(diff.rows.iter().all(|r| r.row_type == DiffRowType::Insert));
}

// ===========================================================================
// Synthetic Git Repo Test (fallback paths without data/day-laws.csv)
// ===========================================================================

fn run_git_ok(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git command failed to spawn");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn test_synthetic_git_repo_fallback_history_blame_timetravel_and_mishiko() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();

    run_git_ok(repo, &["init", "-b", "main"]);
    run_git_ok(repo, &["config", "user.email", "test@example.com"]);
    run_git_ok(repo, &["config", "user.name", "e-Gov 法令検索"]);

    let law_dir = repo.join("act/2020/001");
    std::fs::create_dir_all(&law_dir).unwrap();
    std::fs::write(
        law_dir.join("README.md"),
        "# テスト法\n\n## 第一章　総則\n\n- [第一条](art-001.md)\n",
    )
    .unwrap();
    std::fs::write(
        law_dir.join("art-001.md"),
        "## 第一章　総則\n\n（目的）\n\n第一条　この法律はテストを目的とする。\n",
    )
    .unwrap();

    run_git_ok(repo, &["add", "."]);
    run_git_ok(
        repo,
        &[
            "commit",
            "-m",
            "テスト法: 初版\n\nKind: baseline\nIn-force: 2020-04-01\nPromulgated: 2020-01-10 (令和二年法律第一号)\n",
        ],
    );

    // Second revision (amendment)
    std::fs::write(
        law_dir.join("art-001.md"),
        "## 第一章　総則\n\n（目的）\n\n第一条　この法律はテストを目的とする。\n\n２　改正により追加された第二項。\n",
    )
    .unwrap();
    run_git_ok(repo, &["add", "."]);
    run_git_ok(
        repo,
        &[
            "-c",
            "user.name=令和五年法律第十号 (Act No. 10 of 2023)",
            "commit",
            "-m",
            "テスト法: 改正\n\nIn-force: 2023-06-01\nPromulgated: 2023-03-01 (令和五年法律第十号)\nAmending-law: 505AC0000000010 令和五年法律第十号\n",
        ],
    );

    // Documentation commit (must be skipped!)
    std::fs::write(law_dir.join("README.md"), "# テスト法\n\n## 第一章　総則\n\n- [第一条](art-001.md)\n\nUpdated README\n").unwrap();
    run_git_ok(repo, &["add", "."]);
    run_git_ok(
        repo,
        &["commit", "-m", "Docs update\n\nKind: documentation\n"],
    );

    // Create mishiko branch with upcoming amendment
    run_git_ok(repo, &["checkout", "-b", "mishiko"]);
    std::fs::write(
        law_dir.join("art-001.md"),
        "## 第一章　総則\n\n（目的）\n\n第一条　この法律は高度なテストを目的とする。\n\n２　改正により追加された第二項。\n",
    )
    .unwrap();
    std::fs::write(
        law_dir.join("art-002.md"),
        "（新設条文）\n\n第二条　未施行で新設される条文。\n",
    )
    .unwrap();
    run_git_ok(repo, &["add", "."]);
    run_git_ok(
        repo,
        &[
            "-c",
            "user.name=令和十年法律第五号 (Act No. 5 of 2028)",
            "commit",
            "-m",
            "テスト法: 未施行改正\n\nIn-force: 2028-10-01\nPromulgated: 2026-07-01 (令和十年法律第五号)\nAmending-law: 510AC0000000005 令和十年法律第五号\nDate-note: scheduled\n",
        ],
    );
    run_git_ok(repo, &["checkout", "main"]);

    let git = Arc::new(GitService::new(repo));
    let catalog = LawCatalog::load(repo, Arc::clone(&git));

    assert_eq!(catalog.total_laws(), 1);
    let law = catalog.get_law("act/2020/001").unwrap();
    assert_eq!(law.title, "テスト法");
    assert!(law.has_mishiko);
    assert_eq!(law.mishiko_article_count, 2);

    // History excludes documentation commit and is newest first
    let hist = git.get_article_history("act/2020/001", "art-001.md", &[]);
    assert_eq!(hist.revisions.len(), 2);
    assert_eq!(hist.revisions[0].in_force.as_deref(), Some("2023-06-01"));
    assert_eq!(hist.revisions[1].in_force.as_deref(), Some("2020-04-01"));

    // Blame fallback via git blame --line-porcelain
    let blame = git.get_article_blame("act/2020/001", "art-001.md", &[]);
    assert_eq!(blame.lines.len(), 7);
    assert_eq!(blame.lines[4].in_force.as_deref(), Some("2020-04-01"));
    assert!(blame.lines[4].is_initial_egov);
    assert_eq!(blame.lines[6].in_force.as_deref(), Some("2023-06-01"));
    assert_eq!(blame.lines[6].amending_laws, vec!["令和五年法律第十号"]);

    // Time-travel to 2021-01-01 (before 2023 amendment)
    let resolved = git
        .resolve_file_at_date("act/2020/001", "art-001.md", "2021-01-01", &[])
        .unwrap();
    assert_eq!(resolved.in_force_date.as_deref(), Some("2020-04-01"));
    assert!(!resolved.content.contains("第二項"));

    // Fallback when target_date predates history
    let predates = git
        .resolve_file_at_date_with_fallback(
            "act/2020/001",
            "art-001.md",
            "1990-01-01",
            &[],
            true,
            Some(&law_dir.join("art-001.md")),
        )
        .unwrap();
    assert!(predates.status.predates_history);
    assert!(predates.status.amended_since);

    // Mishiko upcoming + calendar + article diff + newly added branch read
    let upcoming = catalog.get_mishiko_upcoming("", 50);
    assert_eq!(upcoming.total_laws, 1);
    assert_eq!(upcoming.total_articles, 2);

    let cal = catalog.get_mishiko_calendar(Some(2028), Some(10));
    assert_eq!(cal.total_laws, 1);
    assert_eq!(cal.months.len(), 1);
    assert_eq!(cal.months[0].ym, "2028-10");
    assert_eq!(cal.months[0].days[0].date, "2028-10-01");

    let m_art2 = catalog
        .get_article_mishiko("act/2020/001", "art-002.md")
        .unwrap();
    assert!(m_art2.has_changes);
    assert_eq!(m_art2.status.as_deref(), Some("A"));
    assert!(m_art2.diff.unwrap().to_text.contains("新設される条文"));

    let branch_text = git
        .read_file_on_branch("mishiko", "act/2020/001", "art-002.md")
        .unwrap();
    assert!(branch_text.contains("第二条"));
}

// ===========================================================================
// Real Repository Integration Tests (`data/japan-law`)
// ===========================================================================

#[test]
fn test_real_repo_catalog_toc_security_and_edge_cases() {
    let Some(repo) = real_repo_dir() else {
        eprintln!("Skipping real-repo test: {REAL_REPO_PATH} not found");
        return;
    };

    let t0 = Instant::now();
    let git = Arc::new(GitService::new(&repo));
    let catalog = LawCatalog::load(&repo, Arc::clone(&git));
    let cold_load_ms = t0.elapsed().as_millis();
    eprintln!("[BENCH] LawCatalog::load (incl. day-laws + mishiko index): {cold_load_ms}ms");

    // 1. Exact 8,999 active laws across all 10 categories
    assert_eq!(catalog.total_laws(), 8999);
    assert!(git.repo_head().is_some());
    assert!(git.mishiko_head().is_some());

    let all_resp = catalog.list_laws("", "", false, false, 10, 0);
    assert_eq!(all_resp.total, 8999);
    assert_eq!(all_resp.kinds.len(), 10);
    assert_eq!(all_resp.items.len(), 10);

    // Preserved category counts when filtering by kind="act"
    let act_resp = catalog.list_laws("", "act", false, false, 20, 0);
    assert_eq!(act_resp.total, 2080);
    assert_eq!(act_resp.kinds.len(), 10);
    assert!(act_resp.items.iter().all(|l| l.kind == "act"));

    // 2. Exact 20 curated featured laws
    let featured_resp = catalog.list_laws("", "", false, true, 100, 0);
    assert_eq!(featured_resp.total, 20);
    assert_eq!(featured_resp.items.len(), 20);
    assert_eq!(featured_resp.items[0].law_path, "constitution/1946");
    assert_eq!(featured_resp.items[1].law_path, "act/1896/089");
    assert!(featured_resp
        .items
        .iter()
        .any(|l| l.law_path == "act/1947/054"));

    // 3. Search relevance ranking
    let q_resp = catalog.list_laws("労働基準", "", false, false, 20, 0);
    assert!(q_resp.total > 0);
    assert_eq!(q_resp.items[0].law_path, "act/1947/049");

    // 4. Depth-5 joint ministerial ordinances & rules
    let joint_mo = catalog
        .all_laws()
        .into_iter()
        .find(|l| l.law_path.starts_with("ministerial-ordinance/joint/"))
        .expect("expected depth-5 joint ministerial ordinance");
    assert_eq!(joint_mo.law_path.split('/').count(), 5);
    assert!(joint_mo.year.is_some());
    assert!(joint_mo.number.is_some());
    let joint_toc = catalog
        .get_law_toc(&joint_mo.law_path, 0, None, None)
        .unwrap();
    assert!(!joint_toc.articles.is_empty());

    // 5. Article-less `main.md` law
    let main_md_law = "cabinet-order/2003/370";
    assert!(catalog.get_law(main_md_law).is_some());
    let main_toc = catalog.get_law_toc(main_md_law, 0, None, None).unwrap();
    assert!(main_toc
        .articles
        .iter()
        .any(|a| a.file == "main.md" && a.section_type == "main"));

    // 6. TOC ordering, chapter propagation, suppl/, appdx/, and LRU caching on 労働基準法
    let t_toc = Instant::now();
    let lsa_toc = catalog.get_law_toc("act/1947/049", 12, None, None).unwrap();
    let toc_cold_ms = t_toc.elapsed().as_millis();
    let t_toc_warm = Instant::now();
    let lsa_toc_warm = catalog.get_law_toc("act/1947/049", 12, None, None).unwrap();
    let toc_warm_us = t_toc_warm.elapsed().as_micros();
    eprintln!("[BENCH] get_law_toc(act/1947/049): cold={toc_cold_ms}ms, warm={toc_warm_us}us");
    assert_eq!(lsa_toc.articles.len(), lsa_toc_warm.articles.len());
    assert_eq!(lsa_toc.definitions_count, 12);

    let pos_32 = lsa_toc
        .articles
        .iter()
        .position(|a| a.file == "art-032.md")
        .unwrap();
    let pos_32_2 = lsa_toc
        .articles
        .iter()
        .position(|a| a.file == "art-032-2.md")
        .unwrap();
    let pos_32_3 = lsa_toc
        .articles
        .iter()
        .position(|a| a.file == "art-032-3.md")
        .unwrap();
    let pos_32_3_2 = lsa_toc
        .articles
        .iter()
        .position(|a| a.file == "art-032-3-2.md")
        .unwrap();
    assert!(pos_32 < pos_32_2 && pos_32_2 < pos_32_3 && pos_32_3 < pos_32_3_2);

    let art39_toc = lsa_toc
        .articles
        .iter()
        .find(|a| a.file == "art-039.md")
        .unwrap();
    assert!(
        art39_toc.chapter.contains("第四章"),
        "expected chapter propagation on art-039.md, got: {}",
        art39_toc.chapter
    );
    assert!(lsa_toc.articles.iter().any(|a| a.section_type == "suppl"));
    assert!(lsa_toc.articles.iter().any(|a| a.section_type == "appdx"));

    // 7. Historical path reverse lookup & catalog_entries_map
    let lsa_hist = catalog.get_historical_paths("act/1947/049");
    assert!(lsa_hist.contains(&"322AC0000000049".to_string()));
    let appi_hist = catalog.get_historical_paths("act/2003/057");
    assert!(appi_hist.contains(&"kojin-joho".to_string()));
    assert!(appi_hist.contains(&"415AC0000000057".to_string()));

    let entries_map = catalog.catalog_entries_map();
    assert_eq!(entries_map.len(), 8999);
    assert_eq!(entries_map["act/1947/049"].title, "労働基準法");

    // 8. Validated read_article_file & security traversal rejections
    let art39_text = catalog
        .read_article_file("act/1947/049", "art-039.md")
        .unwrap();
    assert_eq!(art39_text.lines().count(), 45);
    assert!(matches!(
        catalog.read_article_file("../etc", "passwd.md"),
        Err(AppError::BadRequest(_))
    ));
    assert!(matches!(
        catalog.read_article_file("act/1947/049", "../../etc/passwd"),
        Err(AppError::BadRequest(_))
    ));
    assert!(matches!(
        catalog.read_article_file("act/1947/049", "order.txt"),
        Err(AppError::BadRequest(_))
    ));
}

#[test]
fn test_real_repo_history_blame_and_timetravel() {
    let Some(repo) = real_repo_dir() else {
        eprintln!("Skipping real-repo test: {REAL_REPO_PATH} not found");
        return;
    };

    let git = Arc::new(GitService::new(&repo));
    let catalog = LawCatalog::load(&repo, Arc::clone(&git));
    let lsa_hist = catalog.get_historical_paths("act/1947/049");
    let minpo_hist = catalog.get_historical_paths("act/1896/089");

    // 1. act/1947/049/art-039.md history
    let t_hist = Instant::now();
    let history = git.get_article_history("act/1947/049", "art-039.md", &lsa_hist);
    let hist_ms = t_hist.elapsed().as_millis();
    eprintln!("[BENCH] get_article_history(act/1947/049/art-039.md): {hist_ms}ms");

    assert!(history.revisions.len() >= 2);
    let dates: Vec<Option<&str>> = history
        .revisions
        .iter()
        .map(|r| r.in_force.as_deref())
        .collect();
    assert!(
        dates.contains(&Some("2019-04-01")),
        "expected 2019-04-01 in {:?}",
        dates
    );
    assert!(
        dates.contains(&Some("2016-04-01")),
        "expected 2016-04-01 in {:?}",
        dates
    );
    // Must be newest-first!
    assert_eq!(history.revisions[0].in_force.as_deref(), Some("2019-04-01"));
    assert!(history
        .revisions
        .iter()
        .all(|r| r.kind.as_deref() != Some("documentation")));

    // 2. act/1947/049/art-039.md chronological blame
    let t_blame = Instant::now();
    let blame = git.get_article_blame("act/1947/049", "art-039.md", &lsa_hist);
    let blame_cold_ms = t_blame.elapsed().as_millis();
    let t_blame_warm = Instant::now();
    let _ = git.get_article_blame("act/1947/049", "art-039.md", &lsa_hist);
    let blame_warm_us = t_blame_warm.elapsed().as_micros();
    eprintln!(
        "[BENCH] get_article_blame(act/1947/049/art-039.md): cold={blame_cold_ms}ms, warm={blame_warm_us}us"
    );

    assert_eq!(blame.lines.len(), 45);
    for (idx, bl) in blame.lines.iter().enumerate() {
        assert_eq!(bl.line_no, (idx + 1) as i32);
    }
    // Lines 39..=42 (1-indexed -> indices 38..=41): 2019 働き方改革 5-day paid leave mandate
    for line_idx in 38..=41 {
        let bl = &blame.lines[line_idx];
        assert_eq!(
            bl.in_force.as_deref(),
            Some("2019-04-01"),
            "line {} expected 2019-04-01, got {:?}",
            bl.line_no,
            bl
        );
        assert!(
            bl.amending_laws
                .iter()
                .any(|al| al.contains("平成三十年法律第七十一号")),
            "line {} expected 平成三十年法律第七十一号, got {:?}",
            bl.line_no,
            bl.amending_laws
        );
        assert!(!bl.is_initial_egov);
    }
    // Baseline lines (lines 1..=3) -> 2016-04-01 e-Gov baseline
    assert_eq!(blame.lines[0].in_force.as_deref(), Some("2016-04-01"));
    assert!(blame.lines[0].is_initial_egov);

    // 3. Time-Travel: act/1947/049/art-039.md as of 2018-01-01 -> 41 lines (vs 45 current)
    let t_jiten = Instant::now();
    let resolved_2018 = git
        .resolve_file_at_date("act/1947/049", "art-039.md", "2018-01-01", &lsa_hist)
        .expect("expected 2018-01-01 version of art-039.md");
    let jiten_ms = t_jiten.elapsed().as_millis();
    eprintln!("[BENCH] resolve_file_at_date(2018-01-01): {jiten_ms}ms");
    assert_eq!(resolved_2018.content.lines().count(), 41);

    // Time-Travel Sync with compare_current = true
    let disk_39 = repo.join("act/1947/049/art-039.md");
    let sync_2018 = git
        .resolve_file_at_date_with_fallback(
            "act/1947/049",
            "art-039.md",
            "2018-01-01",
            &lsa_hist,
            true,
            Some(&disk_39),
        )
        .unwrap();
    assert_eq!(sync_2018.content.lines().count(), 41);
    assert!(!sync_2018.status.predates_history);
    assert!(sync_2018.status.amended_since);
    assert!(sync_2018.status.amendment_count_since >= 1);
    assert_eq!(
        sync_2018.status.latest_in_force_date.as_deref(),
        Some("2019-04-01")
    );

    // 4. Time-Travel predating e-Gov history: act/1896/089/art-709.md on 1965-01-01 -> predates_history = true
    let disk_709 = repo.join("act/1896/089/art-709.md");
    let predates_709 = git
        .resolve_file_at_date_with_fallback(
            "act/1896/089",
            "art-709.md",
            "1965-01-01",
            &minpo_hist,
            true,
            Some(&disk_709),
        )
        .expect("expected fallback earliest recorded version for 1965-01-01");
    assert!(predates_709.status.predates_history);
    assert!(predates_709.content.contains("第七百九条"));

    // 5. Batch amendment status check
    let batch_map = git.get_articles_amendment_status_batch(
        &[
            ("act/1947/049".into(), "art-039.md".into(), lsa_hist.clone()),
            (
                "act/1896/089".into(),
                "art-709.md".into(),
                minpo_hist.clone(),
            ),
        ],
        "2018-01-01",
    );
    assert!(
        batch_map
            .get(&("act/1947/049".into(), "art-039.md".into()))
            .unwrap()
            .amended_since
    );

    // 6. read_file_at_sha across historical folder rename
    let oldest_sha = &history.revisions.last().unwrap().commit_sha;
    let (sha_text, sha_meta) =
        git.read_file_at_sha(oldest_sha, "act/1947/049", "art-039.md", &lsa_hist);
    assert!(sha_text.unwrap().lines().count() == 41);
    assert!(sha_meta.is_some());
}

#[test]
fn test_real_repo_mishiko_summary_upcoming_calendar_and_diffs() {
    let Some(repo) = real_repo_dir() else {
        eprintln!("Skipping real-repo test: {REAL_REPO_PATH} not found");
        return;
    };

    let git = Arc::new(GitService::new(&repo));
    let catalog = LawCatalog::load(&repo, Arc::clone(&git));

    // 1. Summary counts: 707 laws / ~9,548 articles
    let summary = catalog.get_mishiko_summary();
    eprintln!(
        "[MISHIKO] total_laws={}, total_articles={}",
        summary.total_laws, summary.total_articles
    );
    assert_eq!(summary.total_laws, 707);
    assert!(
        (9400..=9700).contains(&summary.total_articles),
        "expected ~9,548 mishiko articles, got {}",
        summary.total_articles
    );

    // 2. Upcoming (cold & warm latency)
    let t_up = Instant::now();
    let upcoming = catalog.get_mishiko_upcoming("", 100);
    let up_cold_ms = t_up.elapsed().as_millis();
    let t_up_warm = Instant::now();
    let upcoming_warm = catalog.get_mishiko_upcoming("", 100);
    let up_warm_us = t_up_warm.elapsed().as_micros();
    eprintln!("[BENCH] get_mishiko_upcoming: cold={up_cold_ms}ms, warm={up_warm_us}us");

    assert_eq!(upcoming.total_laws, 707);
    assert_eq!(upcoming.total_articles as usize, summary.total_articles);
    assert_eq!(upcoming.items.len(), 100);
    assert_eq!(upcoming_warm.total_laws, 707);

    let appi_up = catalog.get_mishiko_upcoming("個人情報", 50);
    assert!(appi_up.items.iter().any(|i| i.law_path == "act/2003/057"));

    // 3. Modified mishiko article: act/2003/057/art-002.md
    let appi_m = catalog
        .get_article_mishiko("act/2003/057", "art-002.md")
        .unwrap();
    assert!(appi_m.has_changes);
    assert_eq!(appi_m.status.as_deref(), Some("M"));
    assert_eq!(appi_m.in_force_date.as_deref(), Some("2028-07-16"));
    assert_eq!(
        appi_m.amending_law.as_deref(),
        Some("令和八年法律第五十六号")
    );
    let appi_diff = appi_m.diff.expect("expected diff for modified mishiko article");
    assert!(!appi_diff.rows.is_empty());
    assert!(appi_diff.stats.added > 0 || appi_diff.stats.deleted > 0);

    // 4. Newly-added mishiko article (status == "A") & branch=mishiko read
    let idx = catalog.get_mishiko_index();
    let added_sample = idx
        .by_law
        .values()
        .flat_map(|e| e.files.values())
        .find(|ch| ch.status == "A")
        .expect("expected at least one newly-added mishiko article");
    let added_m = catalog
        .get_article_mishiko(&added_sample.law_path, &added_sample.file)
        .unwrap();
    assert!(added_m.has_changes);
    assert_eq!(added_m.status.as_deref(), Some("A"));
    let added_diff = added_m.diff.expect("expected diff for added mishiko article");
    assert!(added_diff.from_text.is_empty());
    assert!(!added_diff.to_text.is_empty());

    let branch_content = git
        .read_file_on_branch("mishiko", &added_sample.law_path, &added_sample.file)
        .unwrap();
    assert_eq!(branch_content, added_diff.to_text);

    // 5. Calendar grouping (all, year-filtered, year+month-filtered)
    let t_cal = Instant::now();
    let cal_all = catalog.get_mishiko_calendar(None, None);
    let cal_us = t_cal.elapsed().as_micros();
    eprintln!(
        "[BENCH] get_mishiko_calendar (warm): {cal_us}us, months={}, undated={}",
        cal_all.months.len(),
        cal_all.undated_count
    );
    assert_eq!(cal_all.total_laws, 707);
    assert_eq!(cal_all.total_articles as usize, summary.total_articles);
    assert!(!cal_all.months.is_empty());
    let dated_laws: i64 = cal_all.months.iter().map(|m| m.law_count).sum();
    assert_eq!(dated_laws + cal_all.undated_count, cal_all.total_laws);
    // Months strictly ascending
    for w in cal_all.months.windows(2) {
        assert!(w[0].ym < w[1].ym);
    }

    // act/2003/057 has earliest upcoming enforcement on 2027-01-17 (Stage 1 of 令和八年法律第五十六号)
    let appi_entry = appi_up
        .items
        .iter()
        .find(|i| i.law_path == "act/2003/057")
        .unwrap();
    let appi_earliest = appi_entry.in_force_date.as_deref().unwrap();
    let appi_year: i32 = appi_earliest[..4].parse().unwrap();
    let appi_month: i32 = appi_earliest[5..7].parse().unwrap();

    let cal_appi = catalog.get_mishiko_calendar(Some(appi_year), Some(appi_month));
    assert_eq!(cal_appi.undated_count, 0);
    assert_eq!(cal_appi.months.len(), 1);
    assert_eq!(cal_appi.months[0].ym, format!("{appi_year:04}-{appi_month:02}"));
    assert!(cal_appi.months[0].days.iter().any(|d| {
        d.date == appi_earliest && d.laws.iter().any(|l| l.law_path == "act/2003/057")
    }));

    let cal_2028 = catalog.get_mishiko_calendar(Some(2028), None);
    assert_eq!(cal_2028.undated_count, 0);
    assert!(!cal_2028.months.is_empty());
    assert!(cal_2028.months.iter().all(|m| m.year == 2028));

    // Analytics helpers
    let monthly = catalog.mishiko_monthly_metrics();
    assert_eq!(monthly.len(), cal_all.months.len());
    let top_amended = catalog.top_amended_laws(15);
    assert_eq!(top_amended.len(), 15);
    assert!(top_amended[0].count >= top_amended[14].count);
}

#[tokio::test]
async fn test_async_spawn_blocking_wrappers() {
    let Some(repo) = real_repo_dir() else {
        return;
    };
    let git = Arc::new(GitService::new(&repo));
    let catalog = Arc::new(LawCatalog::load(&repo, Arc::clone(&git)));
    let lsa_hist = catalog.get_historical_paths("act/1947/049");

    let toc = catalog
        .get_law_toc_async("act/1947/049".into(), 5, None, None)
        .await
        .unwrap();
    assert!(!toc.articles.is_empty());

    let blame = git
        .get_article_blame_async("act/1947/049".into(), "art-039.md".into(), lsa_hist.clone())
        .await
        .unwrap();
    assert_eq!(blame.lines.len(), 45);

    let history = git
        .get_article_history_async("act/1947/049".into(), "art-039.md".into(), lsa_hist)
        .await
        .unwrap();
    assert!(history.revisions.len() >= 2);
}
