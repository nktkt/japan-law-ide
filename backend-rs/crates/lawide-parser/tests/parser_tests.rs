//! Comprehensive synthetic & real-repository test suite for `lawide-parser`.
//!
//! Verifies 1:1 parity with Python reference implementations across all 5 modules:
//! - `numerals`
//! - `legal_parser` (incl. `extract_cross_law_refs_for_law`)
//! - `junyo`
//! - `caselaw_parser`
//! - `diff`
//!
//! Plus strict Unicode scalar char-index slicing invariants (`Array.from(text).slice(start, end)`)
//! and performance benchmarks against `data/japan-law/` and `data/japan-law-caselaw/`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use lawide_models::{
    ArticleSpan, CaseLine, CaseLineKind, DiffOp, DiffRowType, JunyoExpansion, ParagraphKind,
    ParsedArticleResult, RefKind,
};
use lawide_parser::{
    analyze_article_junyo, article_key_to_filename, article_key_to_kanji, classify_court_group,
    clear_caches, compute_article_diff, compute_inline_segments, extract_cross_law_refs_for_law,
    extract_decision_type_and_summary, extract_law_definitions_and_aliases,
    filename_to_article_key, find_incoming_references, find_parens, infer_case_type, int_to_kanji,
    kanji_to_int, load_target_from_catalog, normalize_law_num, parse_article,
    parse_article_num_to_key, parse_case_rel_path, sanitize_case_text, split_case_number_trailer,
    split_lines_exact, CaselawCitationResolver, CatalogEntry, CrossRefCatalogIndex,
    LawCatalogIndex, MAX_RANGE_ARTICLES,
};
use rayon::prelude::*;

const REAL_LAW_REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../data/japan-law");
const REAL_CASELAW_REPO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../data/japan-law-caselaw"
);

// ---------------------------------------------------------------------------
// Strict Invariant Checkers
// ---------------------------------------------------------------------------

fn char_slice(s: &str, start: usize, end: usize) -> String {
    s.chars().skip(start).take(end - start).collect()
}

fn assert_span_and_paren_invariants(result: &ParsedArticleResult, raw_markdown: &str) {
    let raw_lines = split_lines_exact(raw_markdown);
    assert_eq!(
        result.paragraphs.len(),
        raw_lines.len(),
        "Line count mismatch"
    );
    for (idx, (para, raw_line)) in result.paragraphs.iter().zip(raw_lines.iter()).enumerate() {
        let line_no = (idx + 1) as i32;
        assert_eq!(para.line_no, line_no);
        assert_eq!(para.text, *raw_line);
        let char_len = para.text.chars().count();

        let mut prev_end = 0usize;
        for sp in &para.spans {
            let (start, end, text) = match sp {
                ArticleSpan::Reference(r) => (r.start, r.end, r.text.as_str()),
                ArticleSpan::Definition(d) => (d.start, d.end, d.text.as_str()),
            };
            assert!(
                start < end && end <= char_len,
                "OOB span on L{}: [{}, {}) > char_len {}",
                line_no,
                start,
                end,
                char_len
            );
            assert_eq!(
                char_slice(&para.text, start, end),
                text,
                "Unicode scalar slice mismatch on L{}: {:?} != {:?}",
                line_no,
                char_slice(&para.text, start, end),
                text
            );
            assert!(
                start >= prev_end,
                "Overlapping spans on L{}: prev_end={} > start={}",
                line_no,
                prev_end,
                start
            );
            prev_end = end;
        }

        for pr in &para.parens {
            assert!(
                pr.start < pr.end && pr.end <= char_len,
                "OOB paren on L{}: {:?}",
                line_no,
                pr
            );
            let slice = char_slice(&para.text, pr.start, pr.end);
            assert!(slice.starts_with('（'), "Paren start != （ on L{}", line_no);
            assert!(slice.ends_with('）'), "Paren end != ） on L{}", line_no);
            assert!(pr.depth >= 1);
        }
    }
}

fn assert_case_line_span_invariants(lines: &[CaseLine]) {
    for ln in lines {
        let char_len = ln.text.chars().count();
        let mut prev_end = 0usize;
        for sp in &ln.spans {
            assert!(
                sp.start < sp.end && sp.end <= char_len,
                "Case line {} OOB span: {:?}",
                ln.line_no,
                sp
            );
            assert!(
                sp.start >= prev_end,
                "Case line {} overlapping span: prev_end={} > start={}",
                ln.line_no,
                prev_end,
                sp.start
            );
            assert_eq!(
                char_slice(&ln.text, sp.start, sp.end),
                sp.text,
                "Case line {} char slice mismatch",
                ln.line_no
            );
            prev_end = sp.end;
        }
    }
}

fn assert_expansion_invariants(exp: &JunyoExpansion) {
    assert!(!exp.id.is_empty());
    assert!(exp.source_line_no >= 1);
    assert!(!exp.source_clause.is_empty());
    assert!(!exp.target_law.is_empty());
    assert!(!exp.target_file.is_empty());
    assert!(!exp.expanded_paragraphs.is_empty());

    let mut rule_delete_counts = vec![0i32; exp.substitutions.len()];

    for ep in &exp.expanded_paragraphs {
        let recon_orig: String = ep
            .segments
            .iter()
            .filter(|s| s.op != DiffOp::Insert)
            .map(|s| s.text.as_str())
            .collect();
        let recon_exp: String = ep
            .segments
            .iter()
            .filter(|s| s.op != DiffOp::Delete)
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(recon_orig, ep.original_text, "Original recon failed");
        assert_eq!(recon_exp, ep.expanded_text, "Expanded recon failed");

        let mut i = 0usize;
        while i < ep.segments.len() {
            match ep.segments[i].op {
                DiffOp::Delete => {
                    assert!(i + 1 < ep.segments.len(), "Dangling delete segment");
                    assert_eq!(ep.segments[i + 1].op, DiffOp::Insert);
                    let ridx = ep.segments[i]
                        .rule_index
                        .expect("delete must have rule_index");
                    assert_eq!(ep.segments[i + 1].rule_index, Some(ridx));
                    rule_delete_counts[ridx as usize] += 1;
                    i += 2;
                }
                DiffOp::Insert => panic!("Unexpected orphan insert segment"),
                DiffOp::Equal => {
                    assert!(ep.segments[i].rule_index.is_none());
                    i += 1;
                }
            }
        }
    }

    for (idx, sub) in exp.substitutions.iter().enumerate() {
        assert_eq!(
            sub.applied_count, rule_delete_counts[idx],
            "Rule {} applied_count mismatch",
            idx
        );
    }

    let joined_orig = exp
        .expanded_paragraphs
        .iter()
        .map(|ep| ep.original_text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let joined_exp = exp
        .expanded_paragraphs
        .iter()
        .map(|ep| ep.expanded_text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(exp.original_text, joined_orig);
    assert_eq!(exp.expanded_text, joined_exp);
}

// ---------------------------------------------------------------------------
// Real Catalog Loader (Cached Once for Fast Real-Repo Tests)
// ---------------------------------------------------------------------------

fn real_catalog_arc() -> Option<Arc<LawCatalogIndex>> {
    static CAT: OnceLock<Option<Arc<LawCatalogIndex>>> = OnceLock::new();
    CAT.get_or_init(|| {
        let root = Path::new(REAL_LAW_REPO);
        let laws_path = root.join("data/laws.json");
        let paths_path = root.join("data/paths.json");
        if !laws_path.is_file() || !paths_path.is_file() {
            return None;
        }
        let laws_val: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&laws_path).ok()?).ok()?;
        let paths_val: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&paths_path).ok()?).ok()?;
        let path_map = paths_val.get("paths")?.as_object()?;
        let laws_arr = laws_val.as_array()?;

        let mut entries = Vec::with_capacity(laws_arr.len());
        for item in laws_arr {
            let slug = item.get("slug").and_then(|v| v.as_str()).unwrap_or("");
            let Some(lp) = path_map.get(slug).and_then(|v| v.as_str()) else {
                continue;
            };
            let law_dir = root.join(lp);
            if !law_dir.is_dir() {
                continue;
            }
            let kind = lp.split('/').next().unwrap_or("other").to_string();
            entries.push(CatalogEntry {
                law_path: lp.to_string(),
                title: item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                law_num: item
                    .get("num")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                kind,
                law_dir: Some(law_dir),
                files: None,
            });
        }
        Some(Arc::new(LawCatalogIndex::new(&entries)))
    })
    .clone()
}

fn write_articles(root: &Path, files: &[(&str, &str)]) {
    for (rel, content) in files {
        let fp = root.join(rel);
        std::fs::create_dir_all(fp.parent().unwrap()).unwrap();
        std::fs::write(fp, format!("{}\n", content.trim())).unwrap();
    }
}

fn build_synthetic_laws(tmp: &Path) -> LawCatalogIndex {
    clear_caches();
    let labor_dir = tmp.join("act/1947/049");
    std::fs::create_dir_all(labor_dir.join("suppl")).unwrap();
    for fn_name in [
        "art-001.md",
        "art-009.md",
        "art-010.md",
        "art-031.md",
        "art-032.md",
        "art-032-2.md",
        "art-032-3.md",
        "art-033.md",
        "art-034.md",
        "art-035.md",
        "art-039.md",
    ] {
        std::fs::write(labor_dir.join(fn_name), "dummy").unwrap();
    }
    std::fs::write(labor_dir.join("suppl/art-003.md"), "附則第三条　テスト").unwrap();

    let civil_dir = tmp.join("act/1896/089");
    std::fs::create_dir_all(&civil_dir).unwrap();
    for fn_name in ["art-001.md", "art-709.md", "art-710.md"] {
        std::fs::write(civil_dir.join(fn_name), "dummy").unwrap();
    }

    let civpro_dir = tmp.join("act/1996/109");
    std::fs::create_dir_all(&civpro_dir).unwrap();
    std::fs::write(civpro_dir.join("art-002.md"), "dummy").unwrap();

    let ppi_dir = tmp.join("act/2003/057");
    std::fs::create_dir_all(&ppi_dir).unwrap();
    std::fs::write(ppi_dir.join("art-002.md"), "dummy").unwrap();

    let const_dir = tmp.join("constitution/1946");
    std::fs::create_dir_all(&const_dir).unwrap();
    std::fs::write(const_dir.join("art-009.md"), "dummy").unwrap();

    LawCatalogIndex::new(&[
        CatalogEntry {
            law_path: "act/1947/049".into(),
            title: "労働基準法".into(),
            law_num: "昭和二十二年法律第四十九号".into(),
            kind: "act".into(),
            law_dir: Some(labor_dir),
            files: None,
        },
        CatalogEntry {
            law_path: "act/1896/089".into(),
            title: "民法".into(),
            law_num: "明治二十九年法律第八十九号".into(),
            kind: "act".into(),
            law_dir: Some(civil_dir),
            files: None,
        },
        CatalogEntry {
            law_path: "act/1996/109".into(),
            title: "民事訴訟法".into(),
            law_num: "平成八年法律第百九号".into(),
            kind: "act".into(),
            law_dir: Some(civpro_dir),
            files: None,
        },
        CatalogEntry {
            law_path: "act/2003/057".into(),
            title: "個人情報の保護に関する法律".into(),
            law_num: "平成十五年法律第五十七号".into(),
            kind: "act".into(),
            law_dir: Some(ppi_dir),
            files: None,
        },
        CatalogEntry {
            law_path: "constitution/1946".into(),
            title: "日本国憲法".into(),
            law_num: "昭和二十一年憲法".into(),
            kind: "constitution".into(),
            law_dir: Some(const_dir),
            files: None,
        },
    ])
}

// ---------------------------------------------------------------------------
// 1. Numerals & Article Key Tests
// ---------------------------------------------------------------------------

#[test]
fn test_numerals_and_article_keys() {
    let cases = [
        ("〇", 0),
        ("一", 1),
        ("九", 9),
        ("十", 10),
        ("十一", 11),
        ("二十", 20),
        ("三十九", 39),
        ("三九", 39),
        ("九十九", 99),
        ("百", 100),
        ("百一", 101),
        ("百十", 110),
        ("百二十三", 123),
        ("七百九", 709),
        ("千", 1000),
        ("千五", 1005),
        ("千二十四", 1024),
        ("七〇九", 709),
        ("二〇", 20),
        ("元", 1),
        ("３９", 39),
        ("709", 709),
    ];
    for (k, expected) in cases {
        assert_eq!(kanji_to_int(k), Some(expected), "kanji_to_int({:?})", k);
    }
    assert_eq!(kanji_to_int(""), None);
    assert_eq!(kanji_to_int("あいう"), None);

    for n in [
        0, 1, 2, 9, 10, 11, 19, 20, 39, 99, 100, 101, 110, 325, 709, 999, 1000, 1050, 1499,
    ] {
        let k = int_to_kanji(n);
        assert_eq!(kanji_to_int(&k), Some(n), "roundtrip {}", n);
    }

    let art_cases = [
        ("第一条", "1", false),
        ("第三十九条", "39", false),
        ("第三十九条の二", "39-2", false),
        ("第三十二条の三の二", "32-3-2", false),
        ("第七百九条", "709", false),
        ("第千条", "1000", false),
        ("附則第三条", "3", true),
        ("附則第三条の二", "3-2", true),
    ];
    for (art_str, key, is_suppl) in art_cases {
        assert_eq!(
            parse_article_num_to_key(art_str),
            Some((key.to_string(), is_suppl))
        );
        assert_eq!(article_key_to_kanji(key, is_suppl), art_str);
    }

    assert_eq!(filename_to_article_key("art-001.md"), Some(("1".into(), false)));
    assert_eq!(filename_to_article_key("art-039.md"), Some(("39".into(), false)));
    assert_eq!(filename_to_article_key("art-016-2.md"), Some(("16-2".into(), false)));
    assert_eq!(
        filename_to_article_key("art-032-3-2.md"),
        Some(("32-3-2".into(), false))
    );
    assert_eq!(filename_to_article_key("art-1000.md"), Some(("1000".into(), false)));
    assert_eq!(
        filename_to_article_key("art-029-to-031.md"),
        Some(("29".into(), false))
    );
    assert_eq!(
        filename_to_article_key("suppl/art-003.md"),
        Some(("3".into(), true))
    );

    assert_eq!(article_key_to_filename("1", None, None, false), "art-001.md");
    assert_eq!(
        article_key_to_filename("39-2", None, None, false),
        "art-039-2.md"
    );
    assert_eq!(
        article_key_to_filename("1000", None, None, false),
        "art-1000.md"
    );

    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("art-001-2-3.md"), "第一条の二の三　テスト").unwrap();
    std::fs::write(
        tmp.path().join("art-029-to-031.md"),
        "第二十九条から第三十一条まで　削除",
    )
    .unwrap();
    std::fs::write(tmp.path().join("art-1000.md"), "第千条　テスト").unwrap();
    std::fs::create_dir_all(tmp.path().join("suppl")).unwrap();
    std::fs::write(tmp.path().join("suppl/original.md"), "# 附則\n\n第三条　テスト").unwrap();

    assert_eq!(
        article_key_to_filename("1-2-3", Some(tmp.path()), None, false),
        "art-001-2-3.md"
    );
    assert_eq!(
        article_key_to_filename("30", Some(tmp.path()), None, false),
        "art-029-to-031.md"
    );
    assert_eq!(
        article_key_to_filename("1000", Some(tmp.path()), None, false),
        "art-1000.md"
    );
    assert_eq!(
        article_key_to_filename("3", Some(tmp.path()), None, true),
        "suppl/original.md"
    );

    assert_eq!(normalize_law_num("昭和二十二年法律第四十九号"), "昭和22年法律第49号");
    assert_eq!(normalize_law_num("昭和22年法律第49号"), "昭和22年法律第49号");
    assert_eq!(normalize_law_num("令和元年法律第一号"), "令和1年法律第1号");
    assert_eq!(normalize_law_num("明治二十九年法律第八十九号"), "明治29年法律第89号");
}

// ---------------------------------------------------------------------------
// 2. Legal Parser Synthetic Tests (Structure, Parens, Refs, Defs, Incoming, CrossRef)
// ---------------------------------------------------------------------------

#[test]
fn test_parens_structure_and_refs_synthetic() {
    let text = "記述等（文書（電磁的方式（電子的方式をいう。）で作られる記録をいう。）（例外を除く。）をいう。）";
    let parens = find_parens(text);
    let mut depths: Vec<usize> = parens.iter().map(|p| p.depth).collect();
    depths.sort();
    assert_eq!(depths, vec![1, 2, 2, 3]);
    for p in &parens {
        let sl = char_slice(text, p.start, p.end);
        assert!(sl.starts_with('（') && sl.ends_with('）'));
    }

    let unmatched = find_parens("テスト）あ（い（う）え");
    assert_eq!(unmatched.len(), 1);
    assert_eq!(char_slice("テスト）あ（い（う）え", unmatched[0].start, unmatched[0].end), "（う）");
    assert_eq!(unmatched[0].depth, 2);

    let md = [
        "## 第五章　テスト",
        "",
        "（見出しタイトル）",
        "",
        "第十条　第一項の本文。",
        "",
        "| 区分 | 日数 |",
        "",
        "| 一年 | 十日 |",
        "",
        "第二項の無番号本文。",
        "",
        "- 一　第一号の内容",
        "",
        "  - イ　イの内容",
        "",
        "    - （１）　括弧一の内容",
        "",
        "３　明示的な第三項。",
    ]
    .join("\n");
    let empty_cat = LawCatalogIndex::default();
    let res = parse_article(&md, "act/2000/001", "art-010.md", &empty_cat, &[], &HashMap::new());
    assert_span_and_paren_invariants(&res, &md);
    assert_eq!(res.article_num, "第十条");
    assert_eq!(res.caption, "見出しタイトル");
    let by_line: HashMap<i32, _> = res.paragraphs.iter().map(|p| (p.line_no, p)).collect();
    assert_eq!(by_line[&1].kind, ParagraphKind::Heading);
    assert_eq!(by_line[&3].kind, ParagraphKind::Heading);
    assert_eq!(by_line[&5].para_num, Some(1));
    assert_eq!(by_line[&7].para_num, None);
    assert_eq!(by_line[&11].para_num, Some(2));
    assert_eq!(by_line[&13].kind, ParagraphKind::Item);
    assert_eq!(by_line[&13].indent_level, 1);
    assert_eq!(by_line[&15].kind, ParagraphKind::Subitem);
    assert_eq!(by_line[&15].indent_level, 2);
    assert_eq!(by_line[&17].kind, ParagraphKind::Subitem);
    assert_eq!(by_line[&17].indent_level, 3);
    assert_eq!(by_line[&19].para_num, Some(3));
    assert!(!by_line[&5].spans.iter().any(|s| matches!(s, ArticleSpan::Reference(r) if r.text == "第十条")));
}

#[test]
fn test_relative_same_law_and_cross_law_refs_synthetic() {
    let tmp = tempfile::tempdir().unwrap();
    let cat = build_synthetic_laws(tmp.path());

    // Relative refs
    let md_rel = [
        "第三十二条の二　前条第一項及び次条第二項第一号の規定並びに前項の規定にかかわらず、次項に定める。",
        "",
        "２　前項の規定は、前条及び同条第二項に準用する。前二条並びに前各号も同様とする。",
        "",
        "３　前二項及び第一項の規定により同項の例による。次項は存在しない。",
    ]
    .join("\n");
    let res = parse_article(&md_rel, "act/1947/049", "art-032-2.md", &cat, &[], &HashMap::new());
    assert_span_and_paren_invariants(&res, &md_rel);

    let find_ref = |line: i32, text: &str| {
        res.paragraphs
            .iter()
            .find(|p| p.line_no == line)
            .unwrap()
            .spans
            .iter()
            .find_map(|s| match s {
                ArticleSpan::Reference(r) if r.text == text => Some(r),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing ref {} on L{}", text, line))
    };

    let r1 = find_ref(1, "前条第一項");
    assert_eq!(r1.target_file.as_deref(), Some("art-032.md"));
    assert_eq!(r1.target_para, Some(1));
    assert!(r1.resolved);
    assert_eq!(r1.ref_kind, RefKind::Relative);

    let r2 = find_ref(1, "次条第二項第一号");
    assert_eq!(r2.target_file.as_deref(), Some("art-032-3.md"));
    assert_eq!(r2.target_para, Some(2));
    assert_eq!(r2.target_item.as_deref(), Some("一"));
    assert!(r2.resolved);

    assert!(!find_ref(1, "前項").resolved);
    assert_eq!(find_ref(1, "次項").target_para, Some(2));
    assert!(find_ref(1, "次項").resolved);
    assert_eq!(find_ref(3, "同条第二項").target_file.as_deref(), Some("art-032.md"));
    assert_eq!(find_ref(3, "前二条").target_file.as_deref(), Some("art-031.md"));
    assert_eq!(find_ref(5, "同項").target_para, Some(1));
    assert!(!find_ref(5, "次項").resolved);

    // Cross-law, aliases, boundary safety
    let md_cross = [
        "第一条　民法（明治二十九年法律第八十九号）第七百九条及び第七百十条、",
        "２　民事訴訟法第二条、憲法第九条、民法（明治二十九年法律第八十九号）の規定、",
        "３　法第三十九条第一項、個人情報保護法第二条、同法第二条及び市民法第一条は誤爆しない。",
    ]
    .join("\n");
    let mut aliases = HashMap::new();
    aliases.insert("法".to_string(), "act/1947/049".to_string());
    aliases.insert("個人情報保護法".to_string(), "act/2003/057".to_string());
    let res_c = parse_article(&md_cross, "act/1947/049", "art-001.md", &cat, &[], &aliases);
    assert_span_and_paren_invariants(&res_c, &md_cross);

    let all_refs: Vec<_> = res_c
        .paragraphs
        .iter()
        .flat_map(|p| p.spans.iter())
        .filter_map(|s| match s {
            ArticleSpan::Reference(r) => Some(r),
            _ => None,
        })
        .collect();
    let has = |txt: &str, lp: &str, f: &str, rk: RefKind| {
        all_refs.iter().any(|r| {
            r.text == txt
                && r.target_law.as_deref() == Some(lp)
                && r.target_file.as_deref() == Some(f)
                && r.ref_kind == rk
                && r.resolved
        })
    };
    assert!(has(
        "民法（明治二十九年法律第八十九号）第七百九条",
        "act/1896/089",
        "art-709.md",
        RefKind::CrossLaw
    ));
    assert!(has("第七百十条", "act/1896/089", "art-710.md", RefKind::CrossLaw));
    assert!(has("民事訴訟法第二条", "act/1996/109", "art-002.md", RefKind::CrossLaw));
    assert!(has("憲法第九条", "constitution/1946", "art-009.md", RefKind::CrossLaw));
    assert!(has("法第三十九条第一項", "act/1947/049", "art-039.md", RefKind::SameLaw));
    assert!(has("同法第二条", "act/2003/057", "art-002.md", RefKind::CrossLaw));
    assert!(!all_refs.iter().any(|r| r.text.contains("民法第一条")));
    assert!(!all_refs.iter().any(|r| r.text == "第八十九号"));
}

#[test]
fn test_definitions_aliases_and_incoming_refs_synthetic() {
    let tmp = tempfile::tempdir().unwrap();
    let cat = build_synthetic_laws(tmp.path());
    let law_dir = tmp.path().join("custom_law");
    std::fs::create_dir_all(&law_dir).unwrap();

    std::fs::write(
        law_dir.join("art-001.md"),
        "第一条　労働基準法（昭和二十二年法律第四十九号。以下「基準法」という。）第三十九条を適用する。",
    )
    .unwrap();
    std::fs::write(
        law_dir.join("art-002.md"),
        [
            "（定義）",
            "",
            "第二条　この法律で「労働者」とは、事業又は事務所（以下「事業」という。）に使用される者をいう。",
            "",
            "２　この法律で使用者とは、事業主のために行為をする者をいう。",
            "",
            "３　この法律において「要配慮個人情報」とは、特別な個人情報をいい、「個人情報」とは、生存する個人に関する情報をいう。",
            "",
            "４　「特別休暇」（特別の理由による休暇をいう。）については、基準日（毎年四月一日をいう。以下この条において同じ。）から起算する。",
        ]
        .join("\n"),
    )
    .unwrap();
    std::fs::write(
        law_dir.join("art-003.md"),
        "第三条　使用者は、基準法第三十九条に基づき、労働者に対して要配慮個人情報及び個人情報を保護し、基準日と特別休暇を確認する。",
    )
    .unwrap();

    let (defs, aliases) = extract_law_definitions_and_aliases(&law_dir, "act/2020/001", Some(&cat));
    assert_eq!(aliases.get("基準法").map(|s| s.as_str()), Some("act/1947/049"));

    let raw3 = std::fs::read_to_string(law_dir.join("art-003.md")).unwrap();
    let res3 = parse_article(&raw3, "act/2020/001", "art-003.md", &cat, &defs, &aliases);
    assert_span_and_paren_invariants(&res3, &raw3);
    let def_terms: Vec<&str> = res3.paragraphs[0]
        .spans
        .iter()
        .filter_map(|s| match s {
            ArticleSpan::Definition(d) => Some(d.term.as_str()),
            _ => None,
        })
        .collect();
    assert!(def_terms.contains(&"使用者"));
    assert!(def_terms.contains(&"労働者"));
    assert!(def_terms.contains(&"要配慮個人情報"));
    assert!(def_terms.contains(&"個人情報"));
    assert!(!def_terms.contains(&"基準日"));
    assert!(!def_terms.contains(&"特別休暇"));

    // Declaration-site exclusion check
    let raw2 = std::fs::read_to_string(law_dir.join("art-002.md")).unwrap();
    let res2 = parse_article(&raw2, "act/2020/001", "art-002.md", &cat, &defs, &aliases);
    assert_span_and_paren_invariants(&res2, &raw2);
    let p1_defs: Vec<&str> = res2.paragraphs[2]
        .spans
        .iter()
        .filter_map(|s| match s {
            ArticleSpan::Definition(d) => Some(d.term.as_str()),
            _ => None,
        })
        .collect();
    assert!(!p1_defs.contains(&"労働者"));
    assert!(!p1_defs.contains(&"事業"));

    // Incoming references check
    let inc_dir = tmp.path().join("act/2021/010");
    write_articles(
        &inc_dir,
        &[
            ("art-001.md", "第一条　次条の規定を準用する。"),
            ("art-002.md", "第二条　第二条自体は自己参照しない。"),
            ("art-003.md", "第三条　前条の規定にかかわらず適用する。"),
            ("art-010.md", "（雑則）\n\n第十条　第二条第一項の例による。"),
            ("art-011.md", "第十一条　無関係な規定。"),
        ],
    );
    let inc_cat = LawCatalogIndex::new(&[CatalogEntry {
        law_path: "act/2021/010".into(),
        title: "テスト法".into(),
        law_num: "令和三年法律第十号".into(),
        kind: "act".into(),
        law_dir: Some(inc_dir.clone()),
        files: None,
    }]);
    let inc = find_incoming_references(
        &inc_dir,
        "act/2021/010",
        "テスト法",
        "art-002.md",
        "第二条",
        &inc_cat,
        &HashMap::new(),
    );
    let src_files: Vec<&str> = inc.iter().map(|r| r.source_file.as_str()).collect();
    assert_eq!(src_files, vec!["art-001.md", "art-003.md", "art-010.md"]);
    assert_eq!(inc[2].source_caption, "雑則");
    assert_eq!(inc[2].line_no, 3);
}

// ---------------------------------------------------------------------------
// 3. Junyo Synthetic Tests
// ---------------------------------------------------------------------------

#[test]
fn test_junyo_synthetic_tables_nonrecursive_closure_and_nested() {
    let tmp = tempfile::tempdir().unwrap();
    write_articles(
        tmp.path(),
        &[
            (
                "act/2020/005/art-010.md",
                "（基本条文）\n\n第十条　甲は、委員会に報告しなければならない。\n\n２　乙は、甲の求めに応じて資料を提出する。",
            ),
            (
                "act/2020/005/art-011.md",
                "（追加条文）\n\n第十一条　委員会は、甲に助言する。",
            ),
            (
                "act/2020/005/art-012.md",
                "（表による読替え準用）\n\n第十二条　第十条及び第十一条の規定は、特例の場合について準用する。この場合において、次の表の上欄に掲げる規定中同表の中欄に掲げる字句は、それぞれ同表の下欄に掲げる字句に読み替えるものとする。\n\n| 読み替える規定 | 読み替えられる字句 | 読み替える字句 |\n\n| 第十条第一項 | 甲 | 丙 |\n\n|  | 委員会 | 審議会 |\n\n| 第十条第二項 | 乙 | 丁 |\n\n| 甲 | 丙 |\n\n| 第十一条 | 委員会 | 長官 |",
            ),
            (
                "act/2020/030/art-001.md",
                "第一条　甲は乙に対して前条の労働時間を超えない範囲で労働時間を定める。",
            ),
            (
                "act/2020/030/art-002.md",
                "第二条　前条の規定は、準用する。この場合において、「甲」とあるのは「乙」と、「乙」とあるのは「丙」と、「前条」とあるのは「前条第二項」と、「労働時間」とあるのは「所定時間」と、「労働時間を超えない」とあるのは「上限を超えない」と読み替えるものとする。",
            ),
            (
                "act/2020/040/art-001.md",
                "第一条　次条の規定は、甲について準用する。",
            ),
            (
                "act/2020/040/art-002.md",
                "第二条　前条の規定は、乙について準用する。",
            ),
        ],
    );

    let cat = LawCatalogIndex::new(&[
        CatalogEntry {
            law_path: "act/2020/005".into(),
            title: "表テスト法".into(),
            law_num: "令和二年法律第五号".into(),
            kind: "act".into(),
            law_dir: Some(tmp.path().join("act/2020/005")),
            files: None,
        },
        CatalogEntry {
            law_path: "act/2020/030".into(),
            title: "非再帰テスト法".into(),
            law_num: "令和二年法律第三十号".into(),
            kind: "act".into(),
            law_dir: Some(tmp.path().join("act/2020/030")),
            files: None,
        },
        CatalogEntry {
            law_path: "act/2020/040".into(),
            title: "相互準用法".into(),
            law_num: "令和二年法律第四十号".into(),
            kind: "act".into(),
            law_dir: Some(tmp.path().join("act/2020/040")),
            files: None,
        },
    ]);

    // 3-column table with empty col-0 AND omitted col-0 rowspans
    let raw12 = std::fs::read_to_string(tmp.path().join("act/2020/005/art-012.md")).unwrap();
    let res12 = analyze_article_junyo(
        &raw12,
        "act/2020/005",
        "art-012.md",
        &cat,
        None,
        None,
        |lp, f| load_target_from_catalog(&cat, lp, f),
    );
    assert_eq!(res12.count, 2);
    for exp in &res12.expansions {
        assert_expansion_invariants(exp);
    }
    assert_eq!(
        res12.expansions[0].expanded_paragraphs[0].expanded_text,
        "第十条　丙は、審議会に報告しなければならない。"
    );
    assert_eq!(
        res12.expansions[0].expanded_paragraphs[1].expanded_text,
        "２　丁は、丙の求めに応じて資料を提出する。"
    );
    assert_eq!(
        res12.expansions[1].expanded_text,
        "第十一条　長官は、甲に助言する。"
    );

    // Non-recursive longest-first replacement
    let raw30 = std::fs::read_to_string(tmp.path().join("act/2020/030/art-002.md")).unwrap();
    let res30 = analyze_article_junyo(
        &raw30,
        "act/2020/030",
        "art-002.md",
        &cat,
        None,
        None,
        |lp, f| load_target_from_catalog(&cat, lp, f),
    );
    assert_eq!(res30.count, 1);
    assert_expansion_invariants(&res30.expansions[0]);
    assert_eq!(
        res30.expansions[0].expanded_text,
        "第一条　乙は丙に対して前条第二項の上限を超えない範囲で所定時間を定める。"
    );

    // Nested junyo detection + custom time-travel closure
    let raw40 = std::fs::read_to_string(tmp.path().join("act/2020/040/art-002.md")).unwrap();
    let res40 = analyze_article_junyo(
        &raw40,
        "act/2020/040",
        "art-002.md",
        &cat,
        None,
        Some("2018-01-01"),
        |_lp, _f| {
            Some((
                "第一条　次条の規定は、旧甲について準用する。".to_string(),
                "相互準用法".to_string(),
            ))
        },
    );
    assert_eq!(res40.count, 1);
    assert_eq!(res40.as_of_date.as_deref(), Some("2018-01-01"));
    assert_expansion_invariants(&res40.expansions[0]);
    assert!(res40.expansions[0]
        .nested_junyo_note
        .as_deref()
        .unwrap_or("")
        .contains("準用"));

    // Cross-law range cap (MAX_RANGE_ARTICLES = 5) prioritizing substituted art-007.md
    let mut range_files: Vec<(String, String)> = Vec::new();
    for i in 1..=8 {
        let k = int_to_kanji(i);
        range_files.push((
            format!("act/2020/010/art-00{}.md", i),
            format!("第{}条　原法の第{}条の規定により甲が行う。", k, k),
        ));
    }
    range_files.push((
        "act/2020/020/art-001.md".to_string(),
        "（他法準用）\n\n第一条　原法（令和二年法律第十号）第一条から第八条までの規定は、別件について準用する。この場合において、同法第七条中「甲」とあるのは、「乙」と読み替えるものとする。".to_string(),
    ));
    let refs: Vec<(&str, &str)> = range_files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    write_articles(tmp.path(), &refs);
    let rcat = LawCatalogIndex::new(&[
        CatalogEntry {
            law_path: "act/2020/010".into(),
            title: "原法".into(),
            law_num: "令和二年法律第十号".into(),
            kind: "act".into(),
            law_dir: Some(tmp.path().join("act/2020/010")),
            files: None,
        },
        CatalogEntry {
            law_path: "act/2020/020".into(),
            title: "準用側法".into(),
            law_num: "令和二年法律第二十号".into(),
            kind: "act".into(),
            law_dir: Some(tmp.path().join("act/2020/020")),
            files: None,
        },
    ]);
    let raw_r = std::fs::read_to_string(tmp.path().join("act/2020/020/art-001.md")).unwrap();
    let res_r = analyze_article_junyo(
        &raw_r,
        "act/2020/020",
        "art-001.md",
        &rcat,
        None,
        None,
        |lp, f| load_target_from_catalog(&rcat, lp, f),
    );
    assert_eq!(res_r.count as usize, MAX_RANGE_ARTICLES);
    assert!(res_r.expansions.iter().any(|e| e.target_file == "art-007.md"));
    for exp in &res_r.expansions {
        assert_expansion_invariants(exp);
        if exp.target_file == "art-007.md" {
            assert!(exp.expanded_text.contains("乙が行う。"));
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Case Law Parser Synthetic Tests
// ---------------------------------------------------------------------------

#[test]
fn test_caselaw_metadata_vertical_headings_and_citations() {
    assert_eq!(classify_court_group("最高裁判所大法廷"), ("supreme", "最高裁"));
    assert_eq!(classify_court_group("知的財産高等裁判所"), ("ip_high", "知財高裁"));
    assert_eq!(classify_court_group("東京高等裁判所"), ("high", "高裁"));
    assert_eq!(classify_court_group("さいたま地方裁判所"), ("district", "地裁"));
    assert_eq!(classify_court_group("東京簡易裁判所"), ("summary", "簡裁"));
    assert_eq!(classify_court_group("未知機関"), ("other", "その他"));

    let p1 = parse_case_rel_path(
        "裁判例/最高裁判所第一小法廷/2024/07/2024-07-08_令和4(受)1780_退職慰労金等請求事件_93176.txt",
    );
    assert_eq!(p1.case_id, "93176");
    assert_eq!(p1.court_group, "supreme");
    assert_eq!(p1.year, Some(2024));
    assert_eq!(p1.month, Some(7));
    assert_eq!(p1.case_no, "令和4(受)1780");
    assert_eq!(
        p1.source_url.as_deref(),
        Some("https://www.courts.go.jp/assets/hanrei/hanrei-pdf-93176.pdf")
    );

    let p4 = parse_case_rel_path(
        "裁判例/東京高等裁判所/2005/06/2005-06-20_新株予約権発行差止仮処分決定認可決定に対する保全抗告(付更正決定)_9.txt",
    );
    assert_eq!(p4.case_id, "9");
    assert_eq!(p4.case_no, "");
    assert_eq!(p4.case_type, "民事");

    assert_eq!(
        split_case_number_trailer("令和7(行ケ)10013 審決取消請求事件"),
        ("令和7(行ケ)10013".into(), "審決取消請求事件".into())
    );
    assert_eq!(infer_case_type("令和5(分)1", "裁判官に対する懲戒申立て事件", "supreme"), "その他");
    assert_eq!(infer_case_type("令和6(あ)264", "窃盗、詐欺被告事件", "supreme"), "刑事");
    assert_eq!(infer_case_type("令和7(行ケ)10013", "審決取消請求事件", "ip_high"), "知財");
    assert_eq!(infer_case_type("昭和57(行ツ)166", "懲戒処分取消", "supreme"), "労働");
    assert_eq!(infer_case_type("令和8(行ツ)36", "選挙無効請求事件", "supreme"), "行政");
    assert_eq!(infer_case_type("令和4(受)648", "損害賠償請求事件", "supreme"), "民事");

    assert_eq!(sanitize_case_text("主文\x00\x0c理由\r\n本文"), "主文\n理由\n本文");

    let vertical = [
        "1", "判", "決", "主", "文", "本件控訴を棄却する。", "事", "実", "及", "び", "理", "由",
        "第１ 事案の概要", "本件は損害賠償請求事件である。",
    ]
    .join("\n");
    let (dt, _, summary) = extract_decision_type_and_summary(&vertical, "", "", 180);
    assert_eq!(dt, "判決");
    assert!(summary.contains("本件控訴を棄却する"));

    let empty_resolver = CaselawCitationResolver::from_entries(&[]);
    let (secs, vlines, _) = empty_resolver.parse_case_detail(&vertical);
    let titles: Vec<(&str, i32)> = secs.iter().map(|s| (s.title.as_str(), s.level)).collect();
    assert!(titles.contains(&("主文", 1)));
    assert!(titles.contains(&("事実及び理由", 1)));
    assert!(titles.contains(&("第１ 事案の概要", 2)));
    assert_eq!(vlines[0].kind, CaseLineKind::Meta);

    // Citation extraction formats, aliases, and boundaries
    let resolver = CaselawCitationResolver::from_entries(&[
        CatalogEntry {
            law_path: "constitution/1946".into(),
            title: "日本国憲法".into(),
            law_num: "昭和二十一年憲法".into(),
            kind: "constitution".into(),
            law_dir: None,
            files: Some(vec!["art-009.md".into(), "art-014.md".into(), "art-021.md".into()]),
        },
        CatalogEntry {
            law_path: "act/1896/089".into(),
            title: "民法".into(),
            law_num: "明治二十九年法律第八十九号".into(),
            kind: "act".into(),
            law_dir: None,
            files: Some(vec![
                "art-415.md".into(),
                "art-709.md".into(),
                "art-710.md".into(),
                "art-715.md".into(),
            ]),
        },
        CatalogEntry {
            law_path: "act/1947/049".into(),
            title: "労働基準法".into(),
            law_num: "昭和二十二年法律第四十九号".into(),
            kind: "act".into(),
            law_dir: None,
            files: Some(vec!["art-032-2.md".into(), "art-039.md".into()]),
        },
        CatalogEntry {
            law_path: "act/2003/057".into(),
            title: "個人情報の保護に関する法律".into(),
            law_num: "平成十五年法律第五十七号".into(),
            kind: "act".into(),
            law_dir: None,
            files: Some(vec!["art-002.md".into(), "art-017.md".into()]),
        },
        CatalogEntry {
            law_path: "act/2008/056".into(),
            title: "保険法".into(),
            law_num: "平成二十年法律第五十六号".into(),
            kind: "act".into(),
            law_dir: None,
            files: Some(vec!["art-001.md".into()]),
        },
        CatalogEntry {
            law_path: "act/1922/070".into(),
            title: "健康保険法".into(),
            law_num: "大正十一年法律第七十号".into(),
            kind: "act".into(),
            law_dir: None,
            files: Some(vec!["art-001.md".into()]),
        },
    ]);

    let sample = [
        "主　　文",
        "本件上告を棄却する。",
        "理　　由",
        "１　民法709条、710条及び同法715条1項、同条2項に基づく請求である。",
        "２　民法７０９条、民法第七百九条、民法七〇九条、憲法21条1項も問題となる。",
        "３　労働基準法（昭和22年法律第49号。以下「法」という。）39条1項、2項及び労働基準法三九条三項を参照。",
        "４　さらに法32条の2並びに労基法39条を適用する。ただし方法1条や一条件、三条市は無関係である。",
        "５　民法（平成29年法律第44号による改正前のもの）415条は民法を指す。",
        "６　行政機関個人情報保護法17条や健康保険法1条は別法令である。",
        "７　民法9999条は現行法に存在しない。",
    ]
    .join("\n");

    let (sections, lines, cited) = resolver.parse_case_detail(&sample);
    assert_case_line_span_invariants(&lines);
    assert_eq!(
        sections.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(),
        vec!["主文", "理由"]
    );

    let l4: Vec<_> = lines[3]
        .spans
        .iter()
        .map(|s| {
            (
                s.text.as_str(),
                s.target_law.as_deref(),
                s.target_file.as_deref(),
                s.target_para,
                s.resolved,
            )
        })
        .collect();
    assert_eq!(
        l4,
        vec![
            ("民法709条", Some("act/1896/089"), Some("art-709.md"), None, true),
            ("710条", Some("act/1896/089"), Some("art-710.md"), None, true),
            ("同法715条1項", Some("act/1896/089"), Some("art-715.md"), Some(1), true),
            ("同条2項", Some("act/1896/089"), Some("art-715.md"), Some(2), true),
        ]
    );

    let l7: Vec<_> = lines[6]
        .spans
        .iter()
        .map(|s| (s.text.as_str(), s.target_law.as_deref(), s.target_file.as_deref()))
        .collect();
    assert_eq!(
        l7,
        vec![
            ("法32条の2", Some("act/1947/049"), Some("art-032-2.md")),
            ("労基法39条", Some("act/1947/049"), Some("art-039.md")),
        ]
    );

    // Anti-false-positive boundary guard
    assert!(!lines[8]
        .spans
        .iter()
        .any(|s| s.target_law.as_deref() == Some("act/2003/057")));
    assert!(!lines[8]
        .spans
        .iter()
        .any(|s| s.target_law.as_deref() == Some("act/2008/056")));
    assert!(lines[8]
        .spans
        .iter()
        .any(|s| s.target_law.as_deref() == Some("act/1922/070")));

    let minpo_709 = cited
        .iter()
        .find(|c| {
            c.target_law.as_deref() == Some("act/1896/089")
                && c.target_file.as_deref() == Some("art-709.md")
        })
        .unwrap();
    assert_eq!(minpo_709.occurrences, 4);
    assert_eq!(minpo_709.first_line_no, 4);
    assert_eq!(minpo_709.target_article_num.as_deref(), Some("第七百九条"));

    let idx_counts = resolver.extract_citations_for_index(&sample);
    assert_eq!(
        idx_counts.get(&("act/1896/089".into(), "art-709.md".into())),
        Some(&4)
    );
}

// ---------------------------------------------------------------------------
// 5. Diff Engine Tests
// ---------------------------------------------------------------------------

#[test]
fn test_diff_engine_japanese_surgical_and_mixed() {
    let old = "使用者は、十労働日の有給休暇を与えなければならない。";
    let new = "使用者は、十日の有給休暇を与えなければならない。";
    let (old_segs, new_segs) = compute_inline_segments(old, new, 0.35);
    assert_eq!(
        old_segs.iter().map(|s| s.text.as_str()).collect::<String>(),
        old
    );
    assert_eq!(
        new_segs.iter().map(|s| s.text.as_str()).collect::<String>(),
        new
    );
    assert!(old_segs.iter().any(|s| s.op == DiffOp::Delete && s.text == "労働"));
    assert!(new_segs.iter().all(|s| s.op == DiffOp::Equal));

    let (u_old, u_new) = compute_inline_segments(
        "第一条　これは全く別の条文です。",
        "附則　施行期日は政令で定める。",
        0.35,
    );
    assert_eq!(u_old.len(), 1);
    assert_eq!(u_old[0].op, DiffOp::Delete);
    assert_eq!(u_new[0].op, DiffOp::Insert);

    let from_text = "# 第三十九条（年次有給休暇）\n\n使用者は、十労働日の有給休暇を与える。\n２　前項の規定は適用する。\n旧段落";
    let to_text = "# 第三十九条（年次有給休暇）\n\n使用者は、十日の有給休暇を与える。\n２　前項の規定は適用する。\n３　新設段落";
    let diff = compute_article_diff(
        "act/1947/049",
        "art-039.md",
        from_text,
        to_text,
        "2018-01-01",
        "2019-04-01",
        Some("aaaa1111".into()),
        Some("bbbb2222".into()),
    );
    assert!(diff.stats.added >= 2 && diff.stats.deleted >= 2);
    let first_rep = diff
        .rows
        .iter()
        .find(|r| r.row_type == DiffRowType::Replace)
        .unwrap();
    assert_eq!(first_rep.old_line_no, Some(3));
    assert!(first_rep
        .old_segments
        .iter()
        .any(|s| s.op == DiffOp::Delete && s.text.contains("労働")));

    let added = compute_article_diff("act/1947/049", "art-100.md", "", "# 第百条\n新設条文", "旧", "新", None, None);
    assert_eq!(added.stats.added, 2);
    assert_eq!(added.stats.deleted, 0);
    assert!(added.rows.iter().all(|r| r.row_type == DiffRowType::Insert));

    let deleted = compute_article_diff("act/1947/049", "art-100.md", "# 第百条\n削除条文", "", "旧", "新", None, None);
    assert_eq!(deleted.stats.deleted, 2);
    assert_eq!(deleted.stats.added, 0);
    assert!(deleted.rows.iter().all(|r| r.row_type == DiffRowType::Delete));
}

// ---------------------------------------------------------------------------
// 6. Real Repository Integration Tests & Benchmarks
// ---------------------------------------------------------------------------

#[test]
fn test_real_labor_standards_art_039_21_refs_and_incoming() {
    let Some(cat) = real_catalog_arc() else {
        eprintln!("Skipping real repo test (data/japan-law not present)");
        return;
    };
    let lp = "act/1947/049";
    let law_dir = Path::new(REAL_LAW_REPO).join(lp);
    let (defs, aliases) = extract_law_definitions_and_aliases(&law_dir, lp, Some(&cat));
    let def_terms: HashSet<&str> = defs.iter().map(|d| d.term.as_str()).collect();
    for expected in ["労働者", "事業", "使用者", "賃金", "平均賃金"] {
        assert!(def_terms.contains(expected), "Missing def {}", expected);
    }

    let raw39 = std::fs::read_to_string(law_dir.join("art-039.md")).unwrap();
    // Warm up & benchmark
    let _ = parse_article(&raw39, lp, "art-039.md", &cat, &defs, &aliases);
    let t0 = Instant::now();
    let res39 = parse_article(&raw39, lp, "art-039.md", &cat, &defs, &aliases);
    let elapsed_us = t0.elapsed().as_micros();
    eprintln!(
        "[bench] parse_article(act/1947/049/art-039.md): {}us ({:.2}ms), refs={}/{}, defs_in_art={}",
        elapsed_us,
        elapsed_us as f64 / 1000.0,
        res39.outgoing_refs.iter().filter(|r| r.resolved).count(),
        res39.outgoing_refs.len(),
        res39.definitions_in_article.len()
    );

    assert_span_and_paren_invariants(&res39, &raw39);
    assert_eq!(res39.article_num, "第三十九条");
    assert_eq!(res39.caption, "年次有給休暇");

    let para_nums: Vec<i32> = res39.paragraphs.iter().filter_map(|p| p.para_num).collect();
    assert_eq!(para_nums, (1..=10).collect::<Vec<_>>());

    // Exact 21/21 refs resolved & exact 68 total spans (refs + defs) matching Python 1:1!
    assert_eq!(res39.outgoing_refs.len(), 21);
    assert_eq!(res39.definitions_in_article.len(), 8);
    let total_spans_39: usize = res39.paragraphs.iter().map(|p| p.spans.len()).sum();
    assert_eq!(total_spans_39, 68);
    assert!(
        res39.outgoing_refs.iter().all(|r| r.resolved),
        "Unresolved refs in art-039.md: {:?}",
        res39
            .outgoing_refs
            .iter()
            .filter(|r| !r.resolved)
            .collect::<Vec<_>>()
    );
    assert!(res39.outgoing_refs.iter().any(|r| {
        r.target_law.as_deref() == Some("act/1922/070")
            && r.target_file.as_deref() == Some("art-040.md")
            && r.target_para == Some(1)
    }));
    assert!(res39.outgoing_refs.iter().any(|r| {
        r.text == "同条第二号"
            && r.target_law.as_deref() == Some("act/1991/076")
            && r.target_file.as_deref() == Some("art-002.md")
    }));
    assert!(res39.outgoing_refs.iter().any(|r| {
        r.text == "第六十五条"
            && r.target_law.as_deref() == Some(lp)
            && r.target_file.as_deref() == Some("art-065.md")
    }));

    // Incoming references
    let inc = find_incoming_references(
        &law_dir,
        lp,
        "労働基準法",
        "art-039.md",
        "第三十九条",
        &cat,
        &aliases,
    );
    let inc_files: HashSet<&str> = inc.iter().map(|i| i.source_file.as_str()).collect();
    assert!(inc_files.contains("art-038-4.md"));
    assert!(inc_files.contains("art-072.md"));
    assert!(!inc_files.contains("art-039.md"));
}

#[test]
fn test_real_ppi_art_002_and_companies_act_art_002_defs() {
    let Some(cat) = real_catalog_arc() else {
        return;
    };

    // act/2003/057/art-002.md -> 14 defs & depth 3 parens
    let lp_ppi = "act/2003/057";
    let dir_ppi = Path::new(REAL_LAW_REPO).join(lp_ppi);
    let (defs_ppi, aliases_ppi) = extract_law_definitions_and_aliases(&dir_ppi, lp_ppi, Some(&cat));
    let raw_ppi = std::fs::read_to_string(dir_ppi.join("art-002.md")).unwrap();
    let res_ppi = parse_article(&raw_ppi, lp_ppi, "art-002.md", &cat, &defs_ppi, &aliases_ppi);
    assert_span_and_paren_invariants(&res_ppi, &raw_ppi);
    assert_eq!(res_ppi.article_num, "第二条");
    assert_eq!(res_ppi.caption, "定義");
    let max_depth = res_ppi
        .paragraphs
        .iter()
        .flat_map(|p| p.parens.iter())
        .map(|pr| pr.depth)
        .max()
        .unwrap_or(0);
    assert!(max_depth >= 3, "Expected depth >= 3, got {}", max_depth);

    let art_defs_ppi: Vec<_> = res_ppi
        .definitions_in_article
        .iter()
        .filter(|d| d.def_file == "art-002.md")
        .collect();
    eprintln!(
        "[bench] act/2003/057/art-002.md: art_defs={}, total_defs_in_article={}, max_paren_depth={}",
        art_defs_ppi.len(),
        res_ppi.definitions_in_article.len(),
        max_depth
    );
    assert_eq!(art_defs_ppi.len(), 14);
    assert_eq!(res_ppi.outgoing_refs.len(), 35);
    assert!(res_ppi.outgoing_refs.iter().any(|r| {
        r.text == "同法第八条の三"
            && r.target_law.as_deref() == Some("act/1948/120")
            && r.target_file.as_deref() == Some("art-008-3.md")
            && r.resolved
    }));

    // act/2005/086/art-002.md (会社法2条) -> 45 defs!
    let lp_co = "act/2005/086";
    let dir_co = Path::new(REAL_LAW_REPO).join(lp_co);
    let raw_co = std::fs::read_to_string(dir_co.join("art-002.md")).unwrap();
    let res_co = parse_article(&raw_co, lp_co, "art-002.md", &cat, &[], &HashMap::new());
    assert_span_and_paren_invariants(&res_co, &raw_co);
    let co_local_defs: Vec<_> = res_co
        .definitions_in_article
        .iter()
        .filter(|d| d.def_file == "art-002.md")
        .collect();
    eprintln!(
        "[bench] act/2005/086/art-002.md: local_defs={}",
        co_local_defs.len()
    );
    assert_eq!(co_local_defs.len(), 45);

    // cabinet-order/1953/242/art-001.md + appdx/table-1.md + suppl/original.md
    let lp_ord = "cabinet-order/1953/242";
    let dir_ord = Path::new(REAL_LAW_REPO).join(lp_ord);
    let (d_ord, a_ord) = extract_law_definitions_and_aliases(&dir_ord, lp_ord, Some(&cat));
    assert_eq!(a_ord.get("法").map(|s| s.as_str()), Some("act/1947/141"));
    assert_eq!(
        a_ord.get("労働者派遣法").map(|s| s.as_str()),
        Some("act/1985/088")
    );
    let raw_ord = std::fs::read_to_string(dir_ord.join("art-001.md")).unwrap();
    let res_ord = parse_article(&raw_ord, lp_ord, "art-001.md", &cat, &d_ord, &a_ord);
    assert_span_and_paren_invariants(&res_ord, &raw_ord);
    let ratio = res_ord.outgoing_refs.iter().filter(|r| r.resolved).count() as f64
        / res_ord.outgoing_refs.len().max(1) as f64;
    assert!(ratio > 0.95, "Expected >95% resolved, got {:.2}", ratio);

    for sub in ["appdx/table-1.md", "suppl/original.md"] {
        let raw = std::fs::read_to_string(Path::new(REAL_LAW_REPO).join("act/1947/049").join(sub))
            .unwrap();
        let res = parse_article(&raw, "act/1947/049", sub, &cat, &[], &HashMap::new());
        assert_span_and_paren_invariants(&res, &raw);
        assert!(!res.outgoing_refs.is_empty());
    }
}

#[test]
fn test_real_junyo_flagship_articles() {
    let Some(cat) = real_catalog_arc() else {
        return;
    };
    let root = Path::new(REAL_LAW_REPO);
    let loader = |lp: &str, f: &str| load_target_from_catalog(&cat, lp, f);

    // 1. act/2003/057/art-042.md -> 6 expansions
    let t0 = Instant::now();
    let raw42 = std::fs::read_to_string(root.join("act/2003/057/art-042.md")).unwrap();
    let res42 = analyze_article_junyo(&raw42, "act/2003/057", "art-042.md", &cat, None, None, loader);
    let t42_us = t0.elapsed().as_micros();
    assert_eq!(res42.count, 6);
    for exp in &res42.expansions {
        assert_expansion_invariants(exp);
    }
    let e27 = res42.expansions.iter().find(|e| e.target_file == "art-027.md").unwrap();
    assert_eq!(e27.target_paras, vec![5, 6]);
    assert_eq!(e27.substitutions.len(), 5);
    assert_eq!(e27.substitutions.iter().map(|s| s.applied_count).sum::<i32>(), 5);

    // 2. act/2023/067/art-035.md -> 3-col 読替え表 (3 expansions, 13 rules, 17 applied)
    let t1 = Instant::now();
    let raw35 = std::fs::read_to_string(root.join("act/2023/067/art-035.md")).unwrap();
    let res35 = analyze_article_junyo(&raw35, "act/2023/067", "art-035.md", &cat, None, None, loader);
    let t35_us = t1.elapsed().as_micros();
    assert_eq!(res35.count, 3);
    for exp in &res35.expansions {
        assert_expansion_invariants(exp);
        assert_eq!(exp.target_law, "act/1996/109");
        assert_eq!(exp.target_law_title, "民事訴訟法");
    }
    let total_rules_35: usize = res35.expansions.iter().map(|e| e.substitutions.len()).sum();
    let total_applied_35: i32 = res35
        .expansions
        .iter()
        .flat_map(|e| e.substitutions.iter())
        .map(|s| s.applied_count)
        .sum();
    assert_eq!(total_rules_35, 13);
    assert_eq!(total_applied_35, 17);

    // 3. act/1896/089/art-512.md -> 3 expansions + nested_junyo_note on art-489.md
    let raw512 = std::fs::read_to_string(root.join("act/1896/089/art-512.md")).unwrap();
    let res512 = analyze_article_junyo(&raw512, "act/1896/089", "art-512.md", &cat, None, None, loader);
    assert_eq!(res512.count, 3);
    for exp in &res512.expansions {
        assert_expansion_invariants(exp);
    }
    let e489 = res512.expansions.iter().find(|e| e.target_file == "art-489.md").unwrap();
    assert!(e489.nested_junyo_note.as_deref().unwrap_or("").contains("準用"));

    // 4. act/1896/089/art-808.md -> 4 expansions
    let raw808 = std::fs::read_to_string(root.join("act/1896/089/art-808.md")).unwrap();
    let res808 = analyze_article_junyo(&raw808, "act/1896/089", "art-808.md", &cat, None, None, loader);
    assert_eq!(res808.count, 4);
    for exp in &res808.expansions {
        assert_expansion_invariants(exp);
    }
    let e747 = res808.expansions.iter().find(|e| e.target_file == "art-747.md").unwrap();
    assert!(e747.expanded_text.contains("六箇月") && !e747.expanded_text.contains("三箇月"));

    // 5. act/1896/089/art-724-2.md -> 読替え適用 (1 expansion, 三年間->五年間)
    let raw724 = std::fs::read_to_string(root.join("act/1896/089/art-724-2.md")).unwrap();
    let res724 = analyze_article_junyo(&raw724, "act/1896/089", "art-724-2.md", &cat, None, None, loader);
    assert_eq!(res724.count, 1);
    assert_expansion_invariants(&res724.expansions[0]);
    assert!(res724.expansions[0].expanded_text.contains("五年間"));

    // 6. act/2005/086/art-325-7.md -> 4 expansions, 12 rules, 12 applied
    let raw325 = std::fs::read_to_string(root.join("act/2005/086/art-325-7.md")).unwrap();
    let res325 = analyze_article_junyo(&raw325, "act/2005/086", "art-325-7.md", &cat, None, None, loader);
    assert_eq!(res325.count, 4);
    for exp in &res325.expansions {
        assert_expansion_invariants(exp);
    }
    assert_eq!(
        res325.expansions.iter().map(|e| e.substitutions.len()).sum::<usize>(),
        12
    );
    assert_eq!(
        res325
            .expansions
            .iter()
            .flat_map(|e| e.substitutions.iter())
            .map(|s| s.applied_count)
            .sum::<i32>(),
        12
    );

    // 7. act/1996/109/art-132-3.md -> 1 expansion, paras [1,2,4,5,6], 2 rules, 3 applied
    let raw132 = std::fs::read_to_string(root.join("act/1996/109/art-132-3.md")).unwrap();
    let res132 = analyze_article_junyo(&raw132, "act/1996/109", "art-132-3.md", &cat, None, None, loader);
    assert_eq!(res132.count, 1);
    assert_expansion_invariants(&res132.expansions[0]);
    assert_eq!(res132.expansions[0].target_paras, vec![1, 2, 4, 5, 6]);
    assert_eq!(
        res132.expansions[0]
            .substitutions
            .iter()
            .map(|s| s.applied_count)
            .sum::<i32>(),
        3
    );

    // 8. Control: act/1947/049/art-039.md -> 0 expansions
    let raw39 = std::fs::read_to_string(root.join("act/1947/049/art-039.md")).unwrap();
    let res39 = analyze_article_junyo(&raw39, "act/1947/049", "art-039.md", &cat, None, None, loader);
    assert_eq!(res39.count, 0);

    eprintln!(
        "[bench] junyo art-042.md={}us ({:.2}ms), art-035.md(3col)={}us ({:.2}ms)",
        t42_us,
        t42_us as f64 / 1000.0,
        t35_us,
        t35_us as f64 / 1000.0
    );
}

#[test]
fn test_real_caselaw_87617_and_97313() {
    let Some(cat) = real_catalog_arc() else {
        return;
    };
    let cl_root = Path::new(REAL_CASELAW_REPO);
    let path_87617 = cl_root.join(
        "裁判例/岐阜地方裁判所/2018/01/2018-01-26_平成28(ワ)137_損害賠償等請求事件_87617.txt",
    );
    let path_97313 = cl_root.join(
        "裁判例/最高裁判所大法廷/2026/11/2026-11-18_令和6(行ツ)193_受刑者選挙権確認等請求事件_97313.txt",
    );
    if !path_87617.is_file() || !path_97313.is_file() {
        return;
    }

    let t_build = Instant::now();
    let resolver = CaselawCitationResolver::new(cat);
    let build_ms = t_build.elapsed().as_secs_f64() * 1000.0;

    for (cid, path, exp_sec, exp_cited, exp_res, exp_idx, exp_spans) in [
        ("87617", path_87617, 6usize, 5usize, 5usize, 6usize, 6usize),
        ("97313", path_97313, 6usize, 49usize, 45usize, 40usize, 81usize),
    ] {
        let raw = std::fs::read_to_string(&path).unwrap();
        let t0 = Instant::now();
        let (sections, lines, cited) = resolver.parse_case_detail(&raw);
        let parse_ms = t0.elapsed().as_secs_f64() * 1000.0;

        assert_case_line_span_invariants(&lines);
        assert_eq!(sections.len(), exp_sec, "Case {} section count", cid);
        assert_eq!(cited.len(), exp_cited, "Case {} cited count", cid);
        let resolved_count = cited.iter().filter(|c| c.resolved).count();
        assert_eq!(resolved_count, exp_res, "Case {} resolved count", cid);
        let total_spans: usize = lines.iter().map(|l| l.spans.len()).sum();
        assert_eq!(total_spans, exp_spans, "Case {} total spans", cid);

        let idx_counts = resolver.extract_citations_for_index(&raw);
        assert_eq!(idx_counts.len(), exp_idx, "Case {} idx pairs", cid);

        eprintln!(
            "[bench] caselaw {}: resolver_init={:.2}ms, parse={:.2}ms, sections={}, cited={}(resolved={}), spans={}, idx_pairs={}",
            cid,
            build_ms,
            parse_ms,
            sections.len(),
            cited.len(),
            resolved_count,
            total_spans,
            idx_counts.len()
        );
    }
}

#[test]
fn test_real_corpus_stress_2300_articles_zero_panics_and_invariants() {
    let Some(cat) = real_catalog_arc() else {
        return;
    };
    let root = Path::new(REAL_LAW_REPO);

    // Also verify 民法709条, 憲法9条, 労基法32条の3
    let raw709 = std::fs::read_to_string(root.join("act/1896/089/art-709.md")).unwrap();
    let res709 = parse_article(&raw709, "act/1896/089", "art-709.md", &cat, &[], &HashMap::new());
    assert_span_and_paren_invariants(&res709, &raw709);
    assert_eq!(res709.article_num, "第七百九条");
    assert_eq!(res709.caption, "不法行為による損害賠償");
    assert_eq!(res709.paragraphs[0].kind, ParagraphKind::Heading);

    let raw_c9 = std::fs::read_to_string(root.join("constitution/1946/art-009.md")).unwrap();
    let res_c9 = parse_article(&raw_c9, "constitution/1946", "art-009.md", &cat, &[], &HashMap::new());
    assert_span_and_paren_invariants(&res_c9, &raw_c9);
    assert_eq!(res_c9.article_num, "第九条");
    assert!(res_c9
        .outgoing_refs
        .iter()
        .any(|r| r.text == "前項" && r.target_para == Some(1) && r.resolved));

    let raw_32_3 = std::fs::read_to_string(root.join("act/1947/049/art-032-3.md")).unwrap();
    let res_32_3 = analyze_article_junyo(
        &raw_32_3,
        "act/1947/049",
        "art-032-3.md",
        &cat,
        None,
        None,
        |lp, f| load_target_from_catalog(&cat, lp, f),
    );
    assert_eq!(res_32_3.count, 3);
    for exp in &res_32_3.expansions {
        assert_expansion_invariants(exp);
    }

    // Stress-test ALL articles across 4 major codes (~2,300+ real statutory files) in parallel!
    let stress_laws = [
        "act/1947/049", // 労働基準法
        "act/2003/057", // 個人情報保護法
        "act/1896/089", // 民法 (~1,050 articles)
        "act/2005/086", // 会社法 (~980 articles)
    ];

    type StressWorkItem = (
        String,
        String,
        String,
        Vec<lawide_models::DefinitionInfo>,
        HashMap<String, String>,
    );
    let mut work: Vec<StressWorkItem> = Vec::new();
    for lp in stress_laws {
        let dir = root.join(lp);
        let (defs, aliases) = extract_law_definitions_and_aliases(&dir, lp, Some(&cat));
        let dir_idx = cat.get_dir_index(lp).unwrap();
        for f in &dir_idx.ordered_main_files {
            if let Ok(md) = std::fs::read_to_string(dir.join(f)) {
                work.push((lp.to_string(), f.clone(), md, defs.clone(), aliases.clone()));
            }
        }
    }

    let total_files = work.len();
    let t0 = Instant::now();
    let (total_refs, total_defs, total_junyo): (usize, usize, usize) = work
        .par_iter()
        .map(|(lp, f, md, defs, aliases)| {
            let parsed = parse_article(md, lp, f, &cat, defs, aliases);
            assert_span_and_paren_invariants(&parsed, md);
            let junyo = analyze_article_junyo(md, lp, f, &cat, Some(aliases), None, |tlp, tf| {
                load_target_from_catalog(&cat, tlp, tf)
            });
            for exp in &junyo.expansions {
                assert_expansion_invariants(exp);
            }
            let d_cnt: usize = parsed
                .paragraphs
                .iter()
                .flat_map(|p| p.spans.iter())
                .filter(|s| matches!(s, ArticleSpan::Definition(_)))
                .count();
            (parsed.outgoing_refs.len(), d_cnt, junyo.expansions.len())
        })
        .reduce(|| (0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2));
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    eprintln!(
        "[bench] stress parse+junyo {} real articles (4 major codes): {:.1}ms ({:.3}ms/art), refs={}, def_spans={}, junyo_expansions={}",
        total_files,
        elapsed_ms,
        elapsed_ms / total_files.max(1) as f64,
        total_refs,
        total_defs,
        total_junyo
    );
    assert!(total_files > 2000);
    assert!(total_refs > 5000);
    assert!(total_junyo > 100);
}

#[test]
fn test_real_cross_law_refs_parallel_rayon() {
    let Some(cat) = real_catalog_arc() else {
        return;
    };
    let root = Path::new(REAL_LAW_REPO);
    let target_laws = [
        "act/1947/049",
        "act/2003/057",
        "act/2023/067",
        "cabinet-order/1953/242",
        "act/1896/089",
        "act/1996/109",
        "act/1947/141",
        "act/1985/088",
        "act/1922/070",
        "act/1991/076",
        "act/1948/120",
    ];

    let mut files_by_law: HashMap<String, Vec<String>> = HashMap::new();
    for &lp in &target_laws {
        if let Some(dir_idx) = cat.get_dir_index(lp) {
            files_by_law.insert(lp.to_string(), dir_idx.all_files.iter().cloned().collect());
        }
    }
    let cross_idx = CrossRefCatalogIndex::build(&cat, files_by_law);

    type LawBatchItem = (String, String, String, Vec<(String, String, String, String)>);
    let batch: Vec<LawBatchItem> = [
        "act/1947/049",
        "act/2023/067",
        "cabinet-order/1953/242",
    ]
    .iter()
    .map(|&lp| {
        let entry = cat.get_entry(lp).unwrap();
        let dir = root.join(lp);
        let dir_idx = cat.get_dir_index(lp).unwrap();
        let mut arts = Vec::new();
        for f in &dir_idx.all_files {
            if f == "main.md" || f == "enact.md" || f.starts_with("art-") || f.starts_with("suppl/")
            {
                if let Ok(body) = std::fs::read_to_string(dir.join(f)) {
                    arts.push((f.clone(), String::new(), String::new(), body));
                }
            }
        }
        (lp.to_string(), entry.title.clone(), entry.kind.clone(), arts)
    })
    .collect();

    let t0 = Instant::now();
    let all_refs: Vec<_> = batch
        .par_iter()
        .flat_map(|(lp, title, kind, arts)| {
            extract_cross_law_refs_for_law(lp, title, kind, arts, &cross_idx)
        })
        .collect();
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    eprintln!(
        "[bench] parallel cross-law extraction (3 laws): {:.2}ms, extracted={} cross-refs",
        elapsed_ms,
        all_refs.len()
    );

    // 労働基準法 art-039.md cites 健康保険法 art-040.md & 育児介護休業法 art-002.md
    assert!(all_refs.iter().any(|r| {
        r.source_law == "act/1947/049"
            && r.source_file == "art-039.md"
            && r.target_law == "act/1922/070"
            && r.target_file == "art-040.md"
    }));
    // 性的な姿態撮影処罰法 art-035.md junyo-cites 民事訴訟法 art-133.md!
    assert!(all_refs.iter().any(|r| {
        r.source_law == "act/2023/067"
            && r.source_file == "art-035.md"
            && r.target_law == "act/1996/109"
            && r.target_file == "art-133.md"
            && r.is_junyo
    }));
    // 職業安定法施行令 art-001.md cites 職業安定法 via `法` alias
    assert!(all_refs.iter().any(|r| {
        r.source_law == "cabinet-order/1953/242"
            && r.source_file == "art-001.md"
            && r.target_law == "act/1947/141"
    }));
}
