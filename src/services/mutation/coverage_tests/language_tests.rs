#![cfg_attr(coverage_nightly, coverage(off))]

use super::*;

#[test]
fn test_test_run_result_fields() {
    let result = TestRunResult {
        passed: false,
        failures: vec!["test_one".to_string(), "test_two".to_string()],
        execution_time_ms: 500,
        stdout: "running 2 tests".to_string(),
        stderr: "thread panicked".to_string(),
    };

    assert!(!result.passed);
    assert_eq!(result.failures.len(), 2);
    assert_eq!(result.execution_time_ms, 500);
    assert!(result.stdout.contains("running"));
    assert!(result.stderr.contains("panicked"));
}
