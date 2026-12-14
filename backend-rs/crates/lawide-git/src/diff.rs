//! Line-level and surgical character-level diff engine for Japanese statutory text.
//!
//! 1:1 port of `backend/app/services/diff_service.py` using the `similar` crate.

use lawide_models::{ArticleDiffResponse, DiffOp, DiffRow, DiffRowType, DiffSegment, DiffStats};
use similar::{DiffOp as SimDiffOp, TextDiff};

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
/// Mirrors `diff_service.py::compute_inline_segments` with `similarity_threshold = 0.35`.
pub fn compute_inline_segments(
    old_line: &str,
    new_line: &str,
    similarity_threshold: f32,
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

    if diff.ratio() < similarity_threshold {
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
    let mut old_segs = Vec::new();
    let mut new_segs = Vec::new();
    for op in diff.ops() {
        match *op {
            SimDiffOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                let o: String = old_slices[old_index..old_index + len].concat();
                let n: String = new_slices[new_index..new_index + len].concat();
                old_segs.push(DiffSegment {
                    op: DiffOp::Equal,
                    text: o,
                });
                new_segs.push(DiffSegment {
                    op: DiffOp::Equal,
                    text: n,
                });
            }
            SimDiffOp::Delete {
                old_index, old_len, ..
            } => {
                let o: String = old_slices[old_index..old_index + old_len].concat();
                old_segs.push(DiffSegment {
                    op: DiffOp::Delete,
                    text: o,
                });
            }
            SimDiffOp::Insert {
                new_index, new_len, ..
            } => {
                let n: String = new_slices[new_index..new_index + new_len].concat();
                new_segs.push(DiffSegment {
                    op: DiffOp::Insert,
                    text: n,
                });
            }
            SimDiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                let o: String = old_slices[old_index..old_index + old_len].concat();
                let n: String = new_slices[new_index..new_index + new_len].concat();
                old_segs.push(DiffSegment {
                    op: DiffOp::Delete,
                    text: o,
                });
                new_segs.push(DiffSegment {
                    op: DiffOp::Insert,
                    text: n,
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
    let old_lines: Vec<&str> = if from_text.is_empty() {
        Vec::new()
    } else {
        from_text.lines().collect()
    };
    let new_lines: Vec<&str> = if to_text.is_empty() {
        Vec::new()
    } else {
        to_text.lines().collect()
    };

    let diff = TextDiff::from_slices(&old_lines, &new_lines);
    let mut rows: Vec<DiffRow> = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    let mut added: i32 = 0;
    let mut deleted: i32 = 0;

    for op in diff.ops() {
        match *op {
            SimDiffOp::Equal {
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
            SimDiffOp::Delete {
                old_index, old_len, ..
            } => {
                for (i, &line) in old_lines
                    .iter()
                    .enumerate()
                    .skip(old_index)
                    .take(old_len)
                {
                    rows.push(DiffRow {
                        row_type: DiffRowType::Delete,
                        old_line_no: Some((i + 1) as i32),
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
            SimDiffOp::Insert {
                new_index, new_len, ..
            } => {
                for (j, &line) in new_lines
                    .iter()
                    .enumerate()
                    .skip(new_index)
                    .take(new_len)
                {
                    rows.push(DiffRow {
                        row_type: DiffRowType::Insert,
                        old_line_no: None,
                        new_line_no: Some((j + 1) as i32),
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
            SimDiffOp::Replace {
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
