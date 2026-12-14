//! Line-level and surgical Japanese character-level diff engine powered by `similar`.
//!
//! Matches `backend/app/services/diff_service.py` 1:1.

use lawide_models::{ArticleDiffResponse, DiffOp, DiffRow, DiffRowType, DiffSegment, DiffStats};
use similar::{DiffOp as SimOp, TextDiff};

use crate::numerals::split_lines_exact;

fn merge_segments(segments: Vec<DiffSegment>) -> Vec<DiffSegment> {
    let mut merged: Vec<DiffSegment> = Vec::with_capacity(segments.len());
    for seg in segments {
        if seg.text.is_empty() {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if last.op == seg.op {
                last.text.push_str(&seg.text);
                continue;
            }
        }
        merged.push(seg);
    }
    merged
}

/// Compute crisp character-level diff segments between two modified lines.
///
/// For Japanese legal prose, character-level diffing gives surgical highlighting
/// (e.g. `十労働日` -> `十日`, `第五項` -> `第六項`) while falling back to
/// whole-line delete/insert when two lines are below `similarity_threshold`.
pub fn compute_inline_segments(
    old_line: &str,
    new_line: &str,
    similarity_threshold: f64,
) -> (Vec<DiffSegment>, Vec<DiffSegment>) {
    if old_line == new_line {
        let seg = if old_line.is_empty() {
            Vec::new()
        } else {
            vec![DiffSegment {
                op: DiffOp::Equal,
                text: old_line.to_string(),
            }]
        };
        return (seg.clone(), seg);
    }
    if old_line.is_empty() {
        return (
            Vec::new(),
            vec![DiffSegment {
                op: DiffOp::Insert,
                text: new_line.to_string(),
            }],
        );
    }
    if new_line.is_empty() {
        return (
            vec![DiffSegment {
                op: DiffOp::Delete,
                text: old_line.to_string(),
            }],
            Vec::new(),
        );
    }

    let diff = TextDiff::from_chars(old_line, new_line);

    if (diff.ratio() as f64) < similarity_threshold {
        return (
            vec![DiffSegment {
                op: DiffOp::Delete,
                text: old_line.to_string(),
            }],
            vec![DiffSegment {
                op: DiffOp::Insert,
                text: new_line.to_string(),
            }],
        );
    }

    let old_slices = diff.old_slices();
    let new_slices = diff.new_slices();
    let mut old_segs: Vec<DiffSegment> = Vec::new();
    let mut new_segs: Vec<DiffSegment> = Vec::new();

    for op in diff.ops() {
        match *op {
            SimOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                let o_txt: String = old_slices[old_index..old_index + len].concat();
                let n_txt: String = new_slices[new_index..new_index + len].concat();
                old_segs.push(DiffSegment {
                    op: DiffOp::Equal,
                    text: o_txt,
                });
                new_segs.push(DiffSegment {
                    op: DiffOp::Equal,
                    text: n_txt,
                });
            }
            SimOp::Delete {
                old_index, old_len, ..
            } => {
                let o_txt: String = old_slices[old_index..old_index + old_len].concat();
                old_segs.push(DiffSegment {
                    op: DiffOp::Delete,
                    text: o_txt,
                });
            }
            SimOp::Insert {
                new_index, new_len, ..
            } => {
                let n_txt: String = new_slices[new_index..new_index + new_len].concat();
                new_segs.push(DiffSegment {
                    op: DiffOp::Insert,
                    text: n_txt,
                });
            }
            SimOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                let o_txt: String = old_slices[old_index..old_index + old_len].concat();
                let n_txt: String = new_slices[new_index..new_index + new_len].concat();
                old_segs.push(DiffSegment {
                    op: DiffOp::Delete,
                    text: o_txt,
                });
                new_segs.push(DiffSegment {
                    op: DiffOp::Insert,
                    text: n_txt,
                });
            }
        }
    }

    (merge_segments(old_segs), merge_segments(new_segs))
}

/// Compute structured line-by-line diff rows with intra-line character highlights.
#[allow(clippy::too_many_arguments)]
pub fn compute_article_diff(
    law_path: &str,
    file_name: &str,
    from_text: &str,
    to_text: &str,
    from_label: &str,
    to_label: &str,
    from_sha: Option<String>,
    to_sha: Option<String>,
) -> ArticleDiffResponse {
    let old_lines = split_lines_exact(from_text);
    let new_lines = split_lines_exact(to_text);

    let matcher = TextDiff::from_slices(&old_lines, &new_lines);
    let mut rows: Vec<DiffRow> = Vec::new();
    let mut added: i32 = 0;
    let mut deleted: i32 = 0;

    for op in matcher.ops() {
        match *op {
            SimOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                for offset in 0..len {
                    let line = old_lines[old_index + offset];
                    let seg = if line.is_empty() {
                        Vec::new()
                    } else {
                        vec![DiffSegment {
                            op: DiffOp::Equal,
                            text: line.to_string(),
                        }]
                    };
                    rows.push(DiffRow {
                        row_type: DiffRowType::Equal,
                        old_line_no: Some((old_index + offset + 1) as i32),
                        new_line_no: Some((new_index + offset + 1) as i32),
                        old_segments: seg.clone(),
                        new_segments: seg,
                    });
                }
            }
            SimOp::Delete {
                old_index, old_len, ..
            } => {
                for offset in 0..old_len {
                    let line = old_lines[old_index + offset];
                    rows.push(DiffRow {
                        row_type: DiffRowType::Delete,
                        old_line_no: Some((old_index + offset + 1) as i32),
                        new_line_no: None,
                        old_segments: if line.is_empty() {
                            Vec::new()
                        } else {
                            vec![DiffSegment {
                                op: DiffOp::Delete,
                                text: line.to_string(),
                            }]
                        },
                        new_segments: Vec::new(),
                    });
                    deleted += 1;
                }
            }
            SimOp::Insert {
                new_index, new_len, ..
            } => {
                for offset in 0..new_len {
                    let line = new_lines[new_index + offset];
                    rows.push(DiffRow {
                        row_type: DiffRowType::Insert,
                        old_line_no: None,
                        new_line_no: Some((new_index + offset + 1) as i32),
                        old_segments: Vec::new(),
                        new_segments: if line.is_empty() {
                            Vec::new()
                        } else {
                            vec![DiffSegment {
                                op: DiffOp::Insert,
                                text: line.to_string(),
                            }]
                        },
                    });
                    added += 1;
                }
            }
            SimOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                let paired = old_len.min(new_len);
                for k in 0..paired {
                    let o_line = old_lines[old_index + k];
                    let n_line = new_lines[new_index + k];
                    let (old_segs, new_segs) = compute_inline_segments(o_line, n_line, 0.35);
                    rows.push(DiffRow {
                        row_type: DiffRowType::Replace,
                        old_line_no: Some((old_index + k + 1) as i32),
                        new_line_no: Some((new_index + k + 1) as i32),
                        old_segments: old_segs,
                        new_segments: new_segs,
                    });
                    deleted += 1;
                    added += 1;
                }
                for k in paired..old_len {
                    let o_line = old_lines[old_index + k];
                    rows.push(DiffRow {
                        row_type: DiffRowType::Delete,
                        old_line_no: Some((old_index + k + 1) as i32),
                        new_line_no: None,
                        old_segments: if o_line.is_empty() {
                            Vec::new()
                        } else {
                            vec![DiffSegment {
                                op: DiffOp::Delete,
                                text: o_line.to_string(),
                            }]
                        },
                        new_segments: Vec::new(),
                    });
                    deleted += 1;
                }
                for k in paired..new_len {
                    let n_line = new_lines[new_index + k];
                    rows.push(DiffRow {
                        row_type: DiffRowType::Insert,
                        old_line_no: None,
                        new_line_no: Some((new_index + k + 1) as i32),
                        old_segments: Vec::new(),
                        new_segments: if n_line.is_empty() {
                            Vec::new()
                        } else {
                            vec![DiffSegment {
                                op: DiffOp::Insert,
                                text: n_line.to_string(),
                            }]
                        },
                    });
                    added += 1;
                }
            }
        }
    }

    ArticleDiffResponse {
        law_path: law_path.to_string(),
        file: file_name.to_string(),
        from_label: from_label.to_string(),
        to_label: to_label.to_string(),
        from_sha,
        to_sha,
        from_text: from_text.to_string(),
        to_text: to_text.to_string(),
        rows,
        stats: DiffStats { added, deleted },
    }
}
