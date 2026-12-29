//! `pmat build-perf scan` (GH-2693).

use crate::cli::commands::misc_commands::BuildPerfFormat;
use crate::cli::handlers::comply_handlers::check_handlers::check::build_checks;
use crate::services::build_perf::{scan, Scan};
use anyhow::{ensure, Result};
use serde::Serialize;
use std::fmt::Write;
use std::path::Path;

/// A check of `pmat comply` on the same subject that is not green.
#[derive(Debug, Serialize)]
struct Related {
    id: String,
    status: String,
    message: String,
}

#[derive(Debug, Serialize)]
struct Report {
    verdict: &'static str,
    #[serde(flatten)]
    scan: Scan,
    checks: Vec<Related>,
}

/// Scans the project and prints the result.
pub fn handle_build_perf_scan(path: &Path, format: BuildPerfFormat) -> Result<()> {
    ensure!(path.is_dir(), "{} is not a folder", path.display());
    let report = report(path);
    match format {
        BuildPerfFormat::Json => println!("{}", serde_json::to_string_pretty(&report)?),
        BuildPerfFormat::Text => print!("{}", text(&report)),
    }
    Ok(())
}

fn report(path: &Path) -> Report {
    let scan = scan(path);
    let checks = build_checks(path)
        .into_iter()
        .map(|(id, status, message)| Related {
            id,
            status,
            message,
        });
    Report {
        verdict: scan.verdict(),
        scan,
        checks: checks.collect(),
    }
}

fn text(report: &Report) -> String {
    let mut out = String::new();
    let count = report.scan.findings.len();
    let _ = match report.verdict {
        "clean" => writeln!(out, "No repeated work found."),
        "not_measured" => writeln!(
            out,
            "NOT MEASURED: nothing found, but not everything was read."
        ),
        _ => writeln!(out, "{count} finding(s) of repeated work:"),
    };
    for finding in &report.scan.findings {
        let _ = writeln!(out, "\n{}:{} {}", finding.file, finding.line, finding.rule);
        let _ = writeln!(out, "  cause: {}", finding.cause);
        let _ = writeln!(out, "  fix:   {}", finding.fix);
    }
    if !report.scan.not_measured.is_empty() {
        let _ = writeln!(out, "\nNot measured:");
    }
    for missing in &report.scan.not_measured {
        let _ = writeln!(out, "  {} {}", missing.input, missing.reason);
    }
    if !report.checks.is_empty() {
        let _ = writeln!(out, "\nChecks of `pmat comply check` on build speed:");
    }
    for check in &report.checks {
        let _ = writeln!(out, "  {} {}: {}", check.id, check.status, check.message);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKFLOW: &str = "on: push
jobs:
  test:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo test --lib
      - run: cargo test --lib
";

    #[test]
    fn the_report_names_place_cause_fix_and_related_checks() {
        let dir = tempfile::tempdir().expect("a folder");
        let workflows = dir.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows).expect("a folder");
        std::fs::write(workflows.join("ci.yml"), WORKFLOW).expect("a file");
        let manifest = "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[profile.dev]\ndebug = 2\n";
        std::fs::write(dir.path().join("Cargo.toml"), manifest).expect("a file");

        let report = report(dir.path());
        let text = text(&report);
        assert!(text.starts_with("1 finding(s)"), "{text}");
        assert!(text.contains(".github/workflows/ci.yml:7 BP-04"), "{text}");
        assert!(text.contains("  cause: runs the same tests as"), "{text}");
        assert!(
            text.contains("  fix:   remove one of the two runs"),
            "{text}"
        );
        assert!(text.contains("CB-2130 warn"), "{text}");

        let json = serde_json::to_value(&report).expect("JSON");
        assert_eq!(json["verdict"], "findings");
        assert_eq!(json["findings"][0]["line"], 7);
        assert_eq!(json["not_measured"], serde_json::json!([]));
    }

    #[test]
    fn a_path_that_is_no_folder_is_an_error() {
        let result = handle_build_perf_scan(Path::new("/does/not/exist"), BuildPerfFormat::Text);
        assert!(result.is_err());
    }
}
