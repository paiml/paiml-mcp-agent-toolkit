//! GH-2720: what a report did not check is in it, and both options have an effect.

use super::*;

const PYTHON: &str =
    "def used(n):\n    # TODO: find a better way\n    for i in range(n):\n        \
    for j in range(n):\n            print(i, j)\n\n\nused(3)\n";

async fn report(analyses: &[AnalysisType], min_confidence: u8) -> DefectReport {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("main.py"), PYTHON).expect("write");
    std::fs::write(dir.path().join("clean.py"), "X = 1\n").expect("write");
    let service = DefectReportService::new();
    let made = service.generate_report_of(dir.path(), analyses, min_confidence);
    made.await.expect("report")
}

fn categories(report: &DefectReport) -> Vec<&str> {
    let names = report.summary.by_category.keys();
    names.map(String::as_str).collect()
}

#[tokio::test]
async fn the_report_names_what_it_does_not_check() {
    let report = report(&[], 0).await;
    assert_eq!(report.metadata.total_files_analyzed, 2);
    assert!(report.metadata.not_checked.keys().eq(["architecture"]));

    let service = DefectReportService::new();
    for text in [
        service.format_json(&report).expect("json"),
        service.format_csv(&report).expect("csv"),
        service.format_text(&report).expect("text"),
        service
            .format_markdown_with(&report, false)
            .expect("markdown"),
    ] {
        assert!(
            text.contains("does not look for circular dependencies"),
            "{text}"
        );
    }
}

#[tokio::test]
async fn only_the_named_analyses_run_and_the_threshold_applies() {
    let debt = report(&[AnalysisType::TechnicalDebt], 50).await;
    assert_eq!(categories(&debt), ["TechnicalDebt"]);
    assert!(debt.metadata.not_checked.is_empty());

    let nested_loops = [AnalysisType::BigO];
    assert_eq!(categories(&report(&nested_loops, 0).await), ["Performance"]);
    assert!(report(&nested_loops, 100).await.defects.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_check_that_fails_or_does_not_finish_has_a_reason() {
    let failed = run_check(true, async { anyhow::bail!("no such tool") }).await;
    assert_eq!(failed.expect_err("failed"), "failed: no such tool");
    let slow = run_check(true, std::future::pending()).await;
    assert_eq!(slow.expect_err("too slow"), "not finished after 30 s");
}
