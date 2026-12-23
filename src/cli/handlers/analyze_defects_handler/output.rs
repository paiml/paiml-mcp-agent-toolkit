#![cfg_attr(coverage_nightly, coverage(off))]
//! Output formatting for defect reports: text, JSON, and JUnit formats

use super::types::DefectReport;
use crate::cli::colors;
use crate::services::defect_detector::{DefectPattern, Severity};
use anyhow::{Context, Result};
use std::fmt::Write;

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
/// Print text report.
pub fn print_text_report(report: &DefectReport) {
    print!("{}", text_report(report));
}

/// The report for people, with colours.
pub(crate) fn text_report(report: &DefectReport) -> String {
    let mut out = String::new();
    let out = &mut out;
    let _ = writeln!(out, "\n{}", colors::header("Known Defects Report"));
    let _ = writeln!(out, "{}", colors::rule());

    let _ = writeln!(out, "\n\u{1f4ca} {}", colors::subheader("Summary"));
    let _ = writeln!(
        out,
        "  Total Files Scanned: {}",
        colors::number(&report.summary.total_files_scanned.to_string())
    );
    let _ = writeln!(
        out,
        "  Files with Defects: {}",
        colors::number(&report.summary.files_with_defects.to_string())
    );
    let _ = writeln!(
        out,
        "  Total Defects: {}",
        colors::number(&report.summary.total_defects.to_string())
    );
    let _ = writeln!(
        out,
        "  {}Critical:{} {}",
        colors::RED,
        colors::RESET,
        colors::number(&report.summary.by_severity.critical.to_string())
    );
    let _ = writeln!(
        out,
        "  {}High:{} {}",
        colors::BOLD_RED,
        colors::RESET,
        colors::number(&report.summary.by_severity.high.to_string())
    );
    let _ = writeln!(
        out,
        "  {}Medium:{} {}",
        colors::YELLOW,
        colors::RESET,
        colors::number(&report.summary.by_severity.medium.to_string())
    );
    let _ = writeln!(
        out,
        "  {}Low:{} {}",
        colors::DIM,
        colors::RESET,
        colors::number(&report.summary.by_severity.low.to_string())
    );

    // Group defects by severity
    let critical_defects: Vec<_> = report
        .defects
        .iter()
        .filter(|d| matches!(d.severity, Severity::Critical))
        .collect();
    let high_defects: Vec<_> = report
        .defects
        .iter()
        .filter(|d| matches!(d.severity, Severity::High))
        .collect();
    let medium_defects: Vec<_> = report
        .defects
        .iter()
        .filter(|d| matches!(d.severity, Severity::Medium))
        .collect();

    if !critical_defects.is_empty() {
        let _ = writeln!(
            out,
            "\n\u{1f534} {}CRITICAL Defects ({}){}",
            colors::RED,
            critical_defects.len(),
            colors::RESET
        );
        for defect in critical_defects {
            write_defect_pattern(out, defect);
        }
    }

    if !high_defects.is_empty() {
        let _ = writeln!(
            out,
            "\n\u{1f7e0} {}HIGH Defects ({}){}",
            colors::BOLD_RED,
            high_defects.len(),
            colors::RESET
        );
        for defect in high_defects {
            write_defect_pattern(out, defect);
        }
    }

    if !medium_defects.is_empty() {
        let _ = writeln!(
            out,
            "\n\u{1f7e1} {}MEDIUM Defects ({}){}",
            colors::YELLOW,
            medium_defects.len(),
            colors::RESET
        );
        for defect in medium_defects {
            write_defect_pattern(out, defect);
        }
    }

    let _ = writeln!(out, "\n{}", colors::separator());
    let _ = writeln!(
        out,
        "{} {} {}",
        colors::subheader("Exit code:"),
        colors::number(&report.exit_code.to_string()),
        if report.has_critical_defects {
            format!("{}(critical defects found){}", colors::RED, colors::RESET)
        } else {
            format!("{}(no critical defects){}", colors::GREEN, colors::RESET)
        }
    );
    std::mem::take(out)
}

fn write_defect_pattern(out: &mut String, defect: &DefectPattern) {
    let severity_color = match defect.severity {
        Severity::Critical => colors::RED,
        Severity::High => colors::BOLD_RED,
        Severity::Medium => colors::YELLOW,
        Severity::Low => colors::DIM,
    };
    let _ = writeln!(
        out,
        "\n  {}{}{}: {} ({} instances)",
        severity_color,
        defect.id,
        colors::RESET,
        colors::label(&defect.name),
        colors::number(&defect.instances.len().to_string())
    );

    // Show first 10 instances
    for (i, instance) in defect.instances.iter().take(10).enumerate() {
        let _ = writeln!(
            out,
            "    - {}{}{}:{}",
            colors::CYAN,
            instance.file,
            colors::RESET,
            instance.line
        );
        if i == 9 && defect.instances.len() > 10 {
            let _ = writeln!(
                out,
                "    {} ({} more)",
                colors::dim("..."),
                defect.instances.len() - 10
            );
        }
    }

    let _ = writeln!(
        out,
        "\n  {} {}",
        colors::label("Fix:"),
        defect.fix_recommendation
    );
    let _ = writeln!(
        out,
        "  {} {}",
        colors::label("Evidence:"),
        defect.evidence_description
    );
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
/// Print json report.
pub fn print_json_report(report: &DefectReport) -> Result<()> {
    print!("{}", json_report(report)?);
    Ok(())
}

pub(crate) fn json_report(report: &DefectReport) -> Result<String> {
    let json =
        serde_json::to_string_pretty(report).context("Failed to serialize report to JSON")?;
    Ok(json + "\n")
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
/// Print junit report.
pub fn print_junit_report(report: &DefectReport) -> Result<()> {
    print!("{}", junit_report(report));
    Ok(())
}

pub(crate) fn junit_report(report: &DefectReport) -> String {
    use crate::cli::handlers::readme_validate_handlers::output::xml_escape;
    let mut out = String::new();
    let _ = writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let total = report.summary.total_defects;
    let _ = writeln!(
        out,
        "<testsuites name=\"Known Defects Analysis\" tests=\"{total}\" failures=\"{total}\" errors=\"0\">"
    );

    for defect in &report.defects {
        let id = xml_escape(&defect.id);
        let name = xml_escape(&defect.name);
        let evidence = xml_escape(&defect.evidence_description);
        let fix = xml_escape(&defect.fix_recommendation);
        let count = defect.instances.len();
        let _ = writeln!(
            out,
            "  <testsuite name=\"{id}\" tests=\"{count}\" failures=\"{count}\" errors=\"0\">"
        );

        for instance in &defect.instances {
            let place = format!("{}:{}", xml_escape(&instance.file), instance.line);
            let _ = writeln!(out, "    <testcase name=\"{place}\" classname=\"{id}\">");
            let _ = writeln!(out, "      <failure message=\"{name} detected\">");
            let _ = writeln!(out, "File: {place}");
            let _ = writeln!(out, "Pattern: {id}");
            let _ = writeln!(out, "Severity: {}", defect.severity.as_str());
            let _ = writeln!(out, "Evidence: {evidence}");
            let _ = writeln!(out, "Fix: {fix}");
            let _ = writeln!(out, "      </failure>");
            let _ = writeln!(out, "    </testcase>");
        }

        let _ = writeln!(out, "  </testsuite>");
    }

    let _ = writeln!(out, "</testsuites>");
    out
}
