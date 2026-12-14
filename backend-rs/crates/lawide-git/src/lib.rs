//! Law Catalog, TOC, Git History, Chronological Blame, Time-Travel (Jiten),
//! Line/Char Diff, and Mishiko Upcoming + Calendar Engine for Japan Law IDE Viewer.

pub mod catalog;
pub mod constants;
pub mod diff;
pub mod git_exec;
pub mod git_service;

pub use catalog::{CatalogEntry, LawCatalog, MishikoBranchSummary};
pub use constants::{
    article_key_from_file, extract_leading_chapters, extract_quick_article_header, is_known_kind,
    is_skip_toc_name, jiten_place, kind_from_path, kind_label, kind_rank, safe_parse_int,
    year_and_number_from_path, JitenPlace, FEATURED_LAW_SPECS, KIND_ORDER,
};
pub use diff::{compute_article_diff, compute_inline_segments};
pub use git_exec::{run_guarded, LITERAL_PATHSPECS};
pub use git_service::{
    parse_commit_metadata, parse_day_laws_field, read_repo_head_sha, ArticleAmendmentStatus,
    ArticleTimelineEntry, CommitMetadata, DayLawRow, GitService, HistoryRecord, MishikoFileChange,
    MishikoIndex, MishikoLawEntry, ResolvedFileAtDate, ResolvedFileWithFallback,
};
