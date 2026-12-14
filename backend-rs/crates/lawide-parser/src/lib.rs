//! Japanese Legal NLP, Statutory Static Analysis, Mutatis Mutandis (`準用`),
//! Case Law Citation Extraction, and Character-Level Diff Engine.
//!
//! # Critical Frontend Invariant
//! Every `start` and `end` offset in `RefSpan`, `DefSpan`, and `ParenRange` is a
//! **Unicode scalar `char` index** (matching JavaScript `Array.from(text).slice(start, end)`),
//! with strict zero-overlap guarantees (references take priority over definitions).

pub mod caselaw_parser;
pub mod diff;
pub mod junyo;
pub mod legal_parser;
pub mod numerals;

// Re-export key types & entrypoints at crate root for ergonomic use across workspace crates.
pub use caselaw_parser::{
    build_source_url, classify_court_group, court_group_label, court_group_order,
    extract_decision_type_and_summary, infer_case_type, parse_case_rel_path, sanitize_case_text,
    split_case_number_trailer, CaselawCitationResolver, ParsedCasePath,
};
pub use diff::{compute_article_diff, compute_inline_segments};
pub use junyo::{
    analyze_article_junyo, load_target_from_catalog, MAX_RANGE_ARTICLES, MAX_TARGETS_PER_CLAUSE,
};
pub use legal_parser::{
    clear_caches, extract_cross_law_refs_for_law, extract_law_definitions_and_aliases,
    extract_leading_chapters, extract_quick_article_header, find_incoming_references, find_parens,
    parse_article, parse_article_with_options, CrossRefCatalogIndex, ExtractedCrossRef,
    FastLawFiles,
};
pub use numerals::{
    article_key_sort_tuple, article_key_to_default_filename, article_key_to_filename,
    article_key_to_kanji, byte_to_char_idx, filename_to_article_key, fullwidth_to_ascii,
    get_law_dir_index, int_to_kanji, kanji_to_int, normalize_law_num, parse_article_num_to_key,
    split_lines_exact, CatalogEntry, CharMap, LawCatalogIndex, LawDirIndex, ReverseTrie,
};
