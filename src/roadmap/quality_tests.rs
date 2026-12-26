// Unit tests and property tests for quality module
// Included from quality.rs - no `use` imports or `#!` attributes

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quality_check_variants() {
        // Test all quality check types can be created
        let _complexity = QualityCheck::Complexity(20);
        let _coverage = QualityCheck::TestCoverage(80);
        let _docs = QualityCheck::Documentation;
        let _satd = QualityCheck::NoSatd;
        let _lint = QualityCheck::LintCompliance;
        let _roadmap = QualityCheck::RoadmapUpdated;
    }

    #[test]
    fn test_check_result_creation() {
        let result = CheckResult {
            check: QualityCheck::TestCoverage(80),
            passed: true,
            message: "Test coverage meets threshold".to_string(),
            details: Some("Coverage: 85%".to_string()),
        };

        assert!(result.passed);
        assert!(result.message.contains("coverage"));
        assert!(result.details.is_some());
    }

    #[test]
    fn test_quality_report_new() {
        let report = QualityReport::new("PMAT-1001");

        assert_eq!(report.task_id, "PMAT-1001");
        assert!(report.checks.is_empty());
        assert!(report.overall_passed);
    }

    #[test]
    fn test_quality_report_add_check_result() {
        let mut report = QualityReport::new("PMAT-2001");

        let passing_check = CheckResult {
            check: QualityCheck::LintCompliance,
            passed: true,
            message: "Lint checks passed".to_string(),
            details: None,
        };

        report.add_check_result(QualityCheck::LintCompliance, passing_check);
        assert_eq!(report.checks.len(), 1);
        assert!(report.overall_passed);

        let failing_check = CheckResult {
            check: QualityCheck::TestCoverage(80),
            passed: false,
            message: "Coverage below threshold".to_string(),
            details: Some("Current: 65%".to_string()),
        };

        report.add_check_result(QualityCheck::TestCoverage(80), failing_check);
        assert_eq!(report.checks.len(), 2);
        assert!(!report.overall_passed);
    }

    /// `analyze satd` answers with 0 unless it is told to fail, so this check always passed.
    #[tokio::test]
    async fn open_debt_fails_the_satd_check() {
        struct Satd;
        impl RoadmapCmdRunner for Satd {
            fn run(&self, _: &str, args: &[&str]) -> std::io::Result<std::process::Output> {
                pmat_with_debt(args)
            }
        }
        let config = QualityGateConfig {
            satd_tolerance: 0,
            ..Default::default()
        };
        let gate = TaskQualityGate::new("PMAT-1", config);
        let result = gate.check_satd(&Satd).await.expect("result");
        assert!(!result.passed, "{}", result.message);
    }

    #[test]
    fn test_quality_check_serialization() {
        let check = QualityCheck::Complexity(15);
        let json = serde_json::to_string(&check).unwrap();
        let deserialized: QualityCheck = serde_json::from_str(&json).unwrap();

        match deserialized {
            QualityCheck::Complexity(val) => assert_eq!(val, 15),
            _ => panic!("Wrong variant deserialized"),
        }
    }
}

