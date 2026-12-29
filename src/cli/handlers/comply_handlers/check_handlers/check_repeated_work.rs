//! `CB-2165`: builds and CI pipelines do work twice (GH-2693). A warning only.

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use crate::services::build_perf::{scan, Scan};
use std::path::Path;

const NAME: &str = "CB-2165: Repeated Work in Builds and CI";
const SHOWN: usize = 8;

/// `CB-2165`: what `pmat build-perf scan` finds.
pub(crate) fn check_cb2165_repeated_work(project_path: &Path) -> ComplianceCheck {
    verdict(&scan(project_path))
}

fn verdict(scan: &Scan) -> ComplianceCheck {
    let shown = |items: Vec<String>| {
        let more = match items.len().saturating_sub(SHOWN) {
            0 => String::new(),
            more => format!("; and {more} more"),
        };
        let first: Vec<_> = items.into_iter().take(SHOWN).collect();
        format!("{}{more}", first.join("; "))
    };
    if scan.verdict() == "not_measured" {
        let missing = scan.not_measured.iter();
        let missing = missing
            .map(|m| format!("{} {}", m.input, m.reason))
            .collect();
        return skip_check(NAME, &format!("Not measured: {}", shown(missing)));
    }
    let (status, severity, message) = if scan.findings.is_empty() {
        (
            CheckStatus::Pass,
            Severity::Info,
            "No repeated work found".to_string(),
        )
    } else {
        let findings = scan.findings.iter();
        let lines = findings.map(|f| format!("{}:{} {} {}", f.file, f.line, f.rule, f.cause));
        let count = scan.findings.len();
        let message = format!("{count} finding(s): {}", shown(lines.collect()));
        (CheckStatus::Warn, Severity::Warning, message)
    };
    ComplianceCheck {
        name: NAME.into(),
        status,
        message,
        severity,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finding_warns_and_what_was_not_read_is_no_pass() {
        let steps = |second: &str| {
            format!("on: push\njobs:\n  t:\n    steps:\n      - run: cargo test --lib\n      - run: {second}\n")
        };
        for (text, status, part) in [
            (
                steps("cargo test --lib"),
                CheckStatus::Warn,
                "ci.yml:6 BP-04",
            ),
            (
                steps("cargo test --doc"),
                CheckStatus::Pass,
                "No repeated work",
            ),
            (
                "jobs: [".to_string(),
                CheckStatus::Skip,
                "Not measured: .github/workflows/ci.yml",
            ),
        ] {
            let dir = tempfile::tempdir().expect("a folder");
            let workflows = dir.path().join(".github/workflows");
            std::fs::create_dir_all(&workflows).expect("a folder");
            std::fs::write(workflows.join("ci.yml"), &text).expect("a file");
            let check = check_cb2165_repeated_work(dir.path());
            assert_eq!(check.status, status, "{text}: {}", check.message);
            assert!(check.message.contains(part), "{}", check.message);
        }
    }
}
