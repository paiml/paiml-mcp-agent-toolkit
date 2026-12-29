//! `pmat build-perf scan`: work that the build and CI pipelines of a Rust project do twice.
//!
//! It reads manifests, the configuration of cargo and nextest, the Makefile, scripts and
//! workflows, and builds nothing.
//!
//! | Rule  | Finds                                                                       |
//! |-------|-----------------------------------------------------------------------------|
//! | BP-01 | every feature is compiled, and several of them are the same build           |
//! | BP-02 | several jobs of a workflow build the same program                           |
//! | BP-03 | a job compiles the same code again, because flags or the profile changed    |
//! | BP-04 | a workflow runs the same tests twice                                        |
//! | BP-05 | a failed test run is repeated behind `\|\|`                                  |
//! | BP-06 | a workflow runs tests that its coverage job runs too                        |
//! | BP-07 | a compile cache is set up, and nothing uses it                              |

mod cargo_call;
mod features;
mod pipeline;
mod rules;
mod shell;

#[cfg(test)]
mod tests;

use serde::Serialize;
use std::path::Path;

/// A line of a file. Lines count from 1.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub file: String,
    pub line: usize,
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}

/// Repeated work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub rule: String,
    pub file: String,
    pub line: usize,
    pub cause: String,
    pub fix: String,
}

/// Something that the scan could not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotMeasured {
    pub input: String,
    pub reason: String,
}

/// The result of a scan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Scan {
    pub findings: Vec<Finding>,
    pub not_measured: Vec<NotMeasured>,
}

impl Scan {
    /// `findings`, `clean`, or `not_measured` if nothing was found and something was not read.
    #[must_use]
    pub fn verdict(&self) -> &'static str {
        if !self.findings.is_empty() {
            "findings"
        } else if self.not_measured.is_empty() {
            "clean"
        } else {
            "not_measured"
        }
    }
}

/// Scans the project at `root`.
#[must_use]
pub fn scan(root: &Path) -> Scan {
    let mut inputs = pipeline::read(root);
    let mut findings = rules::check(&mut inputs);
    findings.sort_by(|a, b| (&a.file, a.line, &a.rule).cmp(&(&b.file, b.line, &b.rule)));
    findings.dedup();
    Scan {
        findings,
        not_measured: inputs.not_measured,
    }
}
