//! `pmat review`: a machine review step on a PR diff (#2176, slice of #2174).
//!
//! Exit 0 = pass, 1 = blocked, 2 = could not measure. Exit 2 is never a pass:
//! an empty diff, an unparseable diff, an unknown SHA or a failed git call all
//! exit 2. The parser and the checks are pure over the unified diff text; only
//! `git_stdout` touches the repository.

#[cfg(test)]
mod tests;

pub mod signals;
pub mod worklist;

use super::review_claims::{claim_vs_diff, ClaimKind};
use crate::utils::bounded_command::run_with_timeout;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Added non-test source lines a diff may carry before the size cap blocks it.
pub const SIZE_CAP_ADDED_LINES: usize = 200;

/// Files the size-cap message and the JSON `by_file` array name.
pub const SIZE_CAP_TOP_FILES: usize = 5;

/// Verdict of one review run. `exit_code` is the process contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Blocked,
    NotMeasured,
}

impl Verdict {
    #[must_use]
    pub fn exit_code(self) -> i32 {
        match self {
            Self::Pass => 0,
            Self::Blocked => 1,
            Self::NotMeasured => 2,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Blocked => "blocked",
            Self::NotMeasured => "not_measured",
        }
    }
}

/// One line added by the diff, with its position on the new side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedLine {
    pub file: String,
    pub line: usize,
    pub text: String,
}

/// One result from a check. Later checks reuse this shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub class: &'static str,
    pub file: String,
    pub line: usize,
    pub message: String,
    pub blocking: bool,
}

/// Version of the JSON receipt. Bump when a field changes meaning.
pub const SCHEMA_VERSION: u32 = 1;

/// Every check `evaluate` runs, in order.
pub const CHECKS: &[&str] = &["size-cap"];

/// What one run measured: the resolved commits and which checks ran. A reader
/// of a pass can see how much was checked, and bind it to the head commit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Receipt {
    pub base: Option<String>,
    pub head: Option<String>,
    pub merge_base: Option<String>,
    pub checks_run: Vec<&'static str>,
    pub checks_skipped: Vec<(&'static str, String)>,
    pub elapsed_ms: u128,
}

/// The outcome of one review run, before it is rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub verdict: Verdict,
    pub pr: Option<u64>,
    pub added_source_lines: usize,
    /// The largest counted files, most lines first. Empty when nothing counted.
    pub by_file: Vec<(String, usize)>,
    pub findings: Vec<Finding>,
    pub receipt: Receipt,
    /// Diff-scoped LAB / not_measured signals (#2337, #2338, #2339).
    pub signals: Vec<signals::Signal>,
    /// Optional changed-function worklist when `--worklist` is requested (#2217).
    pub worklist: Option<worklist::Worklist>,
}

/// A report for a run that could not measure. Exit 2, never a pass.
#[must_use]
pub fn not_measured(reason: String, pr: Option<u64>) -> Report {
    Report {
        verdict: Verdict::NotMeasured,
        pr,
        added_source_lines: 0,
        by_file: Vec::new(),
        findings: vec![Finding {
            class: "not-measured",
            file: String::new(),
            line: 0,
            message: reason,
            blocking: false,
        }],
        receipt: Receipt {
            checks_skipped: CHECKS
                .iter()
                .map(|check| (*check, "run not measured".to_string()))
                .collect(),
            ..Receipt::default()
        },
        signals: Vec::new(),
        worklist: None,
    }
}

pub fn evaluate_with_claims(
    diff: Result<String, String>,
    claims: Option<&str>,
    pr: Option<u64>,
) -> Report {
    let diff_text = diff.clone().unwrap_or_default();
    let mut report = evaluate(diff, pr);
    if report.verdict == Verdict::NotMeasured {
        return report;
    }
    report
        .findings
        .append(&mut claim_check_findings(claims, &diff_text));
    if report.findings.iter().any(|f| f.blocking) {
        report.verdict = Verdict::Blocked;
    }
    report
}

fn claim_check_findings(claims: Option<&str>, diff: &str) -> Vec<Finding> {
    let Some(text) = claims else {
        return vec![Finding {
            class: "claim-check-skipped",
            file: String::new(),
            line: 0,
            message: "no --claims-file: the claim-versus-diff check did not run".to_string(),
            blocking: false,
        }];
    };
    claim_vs_diff(text, diff)
        .into_iter()
        .map(|m| Finding {
            class: claim_class(m.kind),
            file: String::new(),
            line: 0,
            message: format!(
                "claims {} but the diff shows {} (\"{}\")",
                m.claimed, m.observed, m.quote
            ),
            blocking: true,
        })
        .collect()
}

fn claim_class(kind: ClaimKind) -> &'static str {
    match kind {
        ClaimKind::FilePath => "claim-file-path",
        ClaimKind::LineCount => "claim-line-count",
        ClaimKind::FileCount => "claim-file-count",
        ClaimKind::TestName => "claim-test-name",
        ClaimKind::CloseKeyword => "claim-close-keyword",
    }
}

/// Evaluate a diff (or the reason it could not be read) against every check.
#[must_use]
pub fn evaluate(diff: Result<String, String>, pr: Option<u64>) -> Report {
    let parsed = diff.and_then(|text| parse_added_lines(&text));
    let added = match parsed {
        Ok(added) => added,
        Err(reason) => return not_measured(reason, pr),
    };
    let (counted, cap) = check_size_cap(&added, SIZE_CAP_ADDED_LINES);
    let diff_signals = signals::evaluate_diff_signals(&added);
    let findings: Vec<Finding> = cap.into_iter().collect();
    let verdict = if findings.iter().any(|f| f.blocking) {
        Verdict::Blocked
    } else {
        Verdict::Pass
    };
    Report {
        verdict,
        pr,
        added_source_lines: counted,
        by_file: largest_files(&added, SIZE_CAP_TOP_FILES),
        findings,
        receipt: Receipt {
            checks_run: CHECKS.to_vec(),
            ..Receipt::default()
        },
        signals: diff_signals,
        worklist: None,
    }
}

include!("diff_parse.rs");
