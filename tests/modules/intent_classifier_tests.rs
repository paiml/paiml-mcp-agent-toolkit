// EXTREME TDD: Intent Classifier Tests (RED Phase)
//
// Test-Driven Development for distinguishing hallucination fixes from planned iterations
// Specification: Section 2.1 - Multi-Signal Temporal Analysis
// Target: <5% false positive rate

use pmat::red_team::IntentClassifier;

// Helper function to create test commits
fn create_commit(
    message: &str,
    timestamp_seconds: i64,
    files: Vec<&str>,
    issue_num: Option<u32>,
    issue_created: Option<i64>,
    branch: &str,
    added_tests: usize,
    fixed_tests: usize,
) -> CommitInfo {
    CommitInfo {
        message: message.to_string(),
        timestamp_seconds,
        modified_files: files.iter().map(|s| s.to_string()).collect(),
        issue_number: issue_num,
        issue_created_timestamp: issue_created,
        branch: branch.to_string(),
        test_changes: TestChanges {
            added_tests,
            fixed_tests,
            modified_test_files: vec![],
        },
    }
}
