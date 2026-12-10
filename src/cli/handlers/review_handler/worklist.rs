//! Changed-function worklist for `pmat review --worklist` (#2217).
//!
//! Pure: the caller passes the added lines from the diff and the function
//! spans from the index. The index is never rebuilt here.

use super::AddedLine;

/// One indexed function, with the span the index recorded for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FnSpan {
    pub file: String,
    pub function: String,
    pub start_line: usize,
    pub end_line: usize,
    pub is_test: bool,
}

/// A function that contains at least one added line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChangedFn {
    pub file: String,
    pub function: String,
    pub start_line: usize,
    pub end_line: usize,
    pub added_lines: usize,
    pub is_test: bool,
}

/// Whether the index was built at the commit under review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Freshness {
    Fresh,
    /// The index was built at another commit; it is never silently trusted.
    Stale {
        built_at: String,
        head: String,
    },
    /// The manifest records no commit (non-git build or an older manifest).
    AgeUnknown,
}

/// Compare the commit an index was built at with the current HEAD.
#[must_use]
pub(super) fn freshness(built_at_commit: Option<&str>, head: &str) -> Freshness {
    match built_at_commit {
        None => Freshness::AgeUnknown,
        Some(built) if built == head => Freshness::Fresh,
        Some(built) => Freshness::Stale {
            built_at: built.to_string(),
            head: head.to_string(),
        },
    }
}

/// Attribute each added line to the function whose span holds it. Changed
/// functions come back sorted by added lines (descending), then path and
/// start line. Lines outside every span are counted per file.
#[must_use]
pub(super) fn map_added_lines(
    added: &[AddedLine],
    spans: &[FnSpan],
) -> (Vec<ChangedFn>, Vec<(String, usize)>) {
    let mut changed: Vec<ChangedFn> = Vec::new();
    let mut unattributed: Vec<(String, usize)> = Vec::new();
    for line in added {
        // Nested functions: the innermost span holding the line owns it.
        let owner = spans
            .iter()
            .filter(|s| s.file == line.file && (s.start_line..=s.end_line).contains(&line.line))
            .min_by_key(|s| s.end_line.saturating_sub(s.start_line));
        match owner {
            Some(span) => match changed.iter_mut().find(|c| {
                c.file == span.file
                    && c.function == span.function
                    && c.start_line == span.start_line
            }) {
                Some(entry) => entry.added_lines += 1,
                None => changed.push(ChangedFn {
                    file: span.file.clone(),
                    function: span.function.clone(),
                    start_line: span.start_line,
                    end_line: span.end_line,
                    added_lines: 1,
                    is_test: span.is_test,
                }),
            },
            None => match unattributed.iter_mut().find(|(f, _)| *f == line.file) {
                Some((_, n)) => *n += 1,
                None => unattributed.push((line.file.clone(), 1)),
            },
        }
    }
    changed.sort_by(|a, b| {
        b.added_lines
            .cmp(&a.added_lines)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.start_line.cmp(&b.start_line))
    });
    unattributed.sort();
    (changed, unattributed)
}
