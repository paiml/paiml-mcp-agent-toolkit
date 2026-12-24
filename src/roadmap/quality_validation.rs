// TaskQualityGate async validation methods and coverage parsing
// Included from quality.rs - no `use` imports or `#!` attributes

/// Injectable subprocess runner for deterministic testing of `TaskQualityGate`.
trait RoadmapCmdRunner: Sync {
    fn run(&self, program: &str, args: &[&str]) -> std::io::Result<std::process::Output>;
}

struct SystemRoadmapCmdRunner;

impl RoadmapCmdRunner for SystemRoadmapCmdRunner {
    fn run(&self, program: &str, args: &[&str]) -> std::io::Result<std::process::Output> {
        std::process::Command::new(program).args(args).output()
    }
}

/// Without `--fail-on-violation` it exits with 0 whatever it finds.
pub(crate) const SATD_GATE: [&str; 4] = ["analyze", "satd", "--strict", "--fail-on-violation"];

/// Ends like pmat in a project with open debt: `analyze satd` fails only when it is told to.
#[cfg(test)]
pub(crate) fn pmat_with_debt(args: &[&str]) -> std::io::Result<std::process::Output> {
    let args = ["pmat"].iter().chain(args);
    let args: Vec<String> = args.map(ToString::to_string).collect();
    let fails = crate::cli::commands::on_big_stack(move || {
        let cli = <crate::cli::Cli as clap::Parser>::try_parse_from(args).expect("arguments");
        format!("{:?}", cli.command).contains("fail_on_violation: true")
    });
    std::process::Command::new(if fails { "false" } else { "true" }).output()
}

impl TaskQualityGate {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new(task_id: &str, config: QualityGateConfig) -> Self {
        let checks = vec![
            QualityCheck::Complexity(config.complexity_max),
            QualityCheck::NoSatd,
            QualityCheck::LintCompliance,
            QualityCheck::Documentation,
            QualityCheck::RoadmapUpdated,
        ];

        Self {
            task_id: task_id.to_string(),
            checks,
            config,
        }
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn validate(&self) -> Result<QualityReport> {
        self.validate_with_runner(&SystemRoadmapCmdRunner).await
    }

    async fn validate_with_runner(&self, runner: &dyn RoadmapCmdRunner) -> Result<QualityReport> {
        let mut report = QualityReport::new(&self.task_id);

        for check in &self.checks {
            let result = self.run_single_check(check, runner).await?;
            report.add_check_result(check.clone(), result);
        }

        Ok(report)
    }

    async fn run_single_check(
        &self,
        check: &QualityCheck,
        runner: &dyn RoadmapCmdRunner,
    ) -> Result<CheckResult> {
        match check {
            QualityCheck::Complexity(max) => self.check_complexity(*max, runner).await,
            QualityCheck::TestCoverage(min) => self.check_coverage(*min, runner).await,
            QualityCheck::Documentation => self.check_documentation(runner).await,
            QualityCheck::NoSatd => self.check_satd(runner).await,
            QualityCheck::LintCompliance => self.check_lint(runner).await,
            QualityCheck::RoadmapUpdated => self.check_roadmap_status(runner).await,
        }
    }

    async fn check_complexity(&self, max: u32, runner: &dyn RoadmapCmdRunner) -> Result<CheckResult> {
        let max_s = max.to_string();
        let output = runner.run(
            "pmat",
            &[
                "analyze",
                "complexity",
                "--max-cyclomatic",
                &max_s,
                "--format",
                "json",
            ],
        )?;

        let passed = output.status.success();
        let message = if passed {
            format!("Complexity within limit (≤ {max})")
        } else {
            format!("Complexity exceeds limit (> {max})")
        };

        Ok(CheckResult {
            check: QualityCheck::Complexity(max),
            passed,
            message,
            details: Some(String::from_utf8_lossy(&output.stdout).to_string()),
        })
    }

    async fn check_coverage(&self, min: u8, runner: &dyn RoadmapCmdRunner) -> Result<CheckResult> {
        let output = runner.run("cargo", &["llvm-cov", "report", "--summary-only"])?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let coverage = parse_coverage_percentage(&stdout).unwrap_or(0.0);

        let passed = coverage >= f64::from(min);
        let message = if passed {
            format!("Test coverage sufficient ({coverage:.1}% ≥ {min}%)")
        } else {
            format!("Test coverage insufficient ({coverage:.1}% < {min}%)")
        };

        Ok(CheckResult {
            check: QualityCheck::TestCoverage(min),
            passed,
            message,
            details: Some(stdout.to_string()),
        })
    }

    async fn check_documentation(&self, runner: &dyn RoadmapCmdRunner) -> Result<CheckResult> {
        let output = runner.run("git", &["diff", "--name-only", "HEAD~1", "HEAD"])?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let docs_updated = stdout
            .lines()
            .any(|line| line.contains("docs/") || line.ends_with(".md"));

        let passed = docs_updated || !self.config.documentation_required;
        let message = if passed {
            "Documentation updated".to_string()
        } else {
            "Documentation not updated".to_string()
        };

        Ok(CheckResult {
            check: QualityCheck::Documentation,
            passed,
            message,
            details: None,
        })
    }

    async fn check_satd(&self, runner: &dyn RoadmapCmdRunner) -> Result<CheckResult> {
        let output = runner.run("pmat", &[&SATD_GATE[..], &["--format", "json"]].concat())?;

        let passed = output.status.success() || self.config.satd_tolerance > 0;
        let message = if passed {
            "No SATD violations found".to_string()
        } else {
            "SATD violations detected".to_string()
        };

        Ok(CheckResult {
            check: QualityCheck::NoSatd,
            passed,
            message,
            details: Some(String::from_utf8_lossy(&output.stdout).to_string()),
        })
    }

    async fn check_lint(&self, runner: &dyn RoadmapCmdRunner) -> Result<CheckResult> {
        if !self.config.lint_compliance {
            return Ok(CheckResult {
                check: QualityCheck::LintCompliance,
                passed: true,
                message: "Lint check skipped".to_string(),
                details: None,
            });
        }

        let output = runner.run("make", &["lint"])?;

        let passed = output.status.success();
        let message = if passed {
            "No lint violations".to_string()
        } else {
            "Lint violations found".to_string()
        };

        Ok(CheckResult {
            check: QualityCheck::LintCompliance,
            passed,
            message,
            details: Some(String::from_utf8_lossy(&output.stderr).to_string()),
        })
    }

    async fn check_roadmap_status(&self, runner: &dyn RoadmapCmdRunner) -> Result<CheckResult> {
        let output = runner.run("git", &["diff", "--name-only", "HEAD~1", "HEAD"])?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let roadmap_updated = stdout.lines().any(|line| line.contains("roadmap.md"));

        let passed = roadmap_updated;
        let message = if passed {
            "Roadmap status updated".to_string()
        } else {
            "Roadmap status not updated".to_string()
        };

        Ok(CheckResult {
            check: QualityCheck::RoadmapUpdated,
            passed,
            message,
            details: None,
        })
    }
}

fn parse_coverage_percentage(output: &str) -> Option<f64> {
    // Look for pattern like "Coverage: 85.5%"
    for line in output.lines() {
        if let Some((_, rest)) = line.split_once("Coverage:") {
            let rest = rest.trim();
            if let Some(percent_pos) = rest.find('%') {
                let num_str = rest.get(..percent_pos).unwrap_or_default().trim();
                return num_str.parse().ok();
            }
        }
    }
    None
}

#[cfg(test)]
mod quality_validation_coverage_tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};

    struct MockRoadmapRunner {
        code: i32,
        stdout: &'static str,
    }

    impl RoadmapCmdRunner for MockRoadmapRunner {
        fn run(&self, _program: &str, _args: &[&str]) -> std::io::Result<Output> {
            Ok(Output {
                status: ExitStatus::from_raw(self.code << 8),
                stdout: self.stdout.as_bytes().to_vec(),
                stderr: b"err".to_vec(),
            })
        }
    }

    #[tokio::test]
    async fn test_task_quality_gate_all_checks_pass_and_fail() {
        // Real runner with fast builtin `true` + empty-checks validate()
        assert!(SystemRoadmapCmdRunner.run("true", &[]).expect("true").status.success());
        let mut empty_gate = TaskQualityGate::new("T-0", QualityGateConfig::default());
        empty_gate.checks.clear();
        let _ = empty_gate.validate().await.expect("empty validate");

        // All 6 check types passing
        let mut gate = TaskQualityGate::new(
            "T-1",
            QualityGateConfig {
                complexity_max: 20,
                coverage_min: 80,
                documentation_required: true,
                satd_tolerance: 0,
                lint_compliance: true,
            },
        );
        gate.checks.push(QualityCheck::TestCoverage(80));
        let pass_runner = MockRoadmapRunner {
            code: 0,
            stdout: "Coverage: 92.5%\ndocs/roadmap.md\n",
        };
        let pass_rep = gate.validate_with_runner(&pass_runner).await.expect("pass");
        assert!(pass_rep.passed());

        // All 6 check types failing
        let fail_runner = MockRoadmapRunner {
            code: 1,
            stdout: "src/lib.rs\n",
        };
        let fail_rep = gate.validate_with_runner(&fail_runner).await.expect("fail");
        assert!(!fail_rep.passed());

        // Lint skipped + docs optional
        let opt_gate = TaskQualityGate::new(
            "T-2",
            QualityGateConfig {
                complexity_max: 20,
                coverage_min: 80,
                documentation_required: false,
                satd_tolerance: 1,
                lint_compliance: false,
            },
        );
        let _ = opt_gate.validate_with_runner(&fail_runner).await.expect("opt");

        // parse_coverage_percentage edge cases
        assert_eq!(parse_coverage_percentage("Coverage: 85.5%\n"), Some(85.5));
        assert_eq!(parse_coverage_percentage("Coverage: no-pct\n"), None);
        assert_eq!(parse_coverage_percentage("nothing"), None);
    }
}
