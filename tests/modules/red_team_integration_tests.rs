// EXTREME TDD: Red Team Mode Integration Tests (RED Phase)
//
// Integration tests combining ClaimExtractor + IntentClassifier
// Tests end-to-end hallucination detection workflow

use pmat::red_team::{ClaimCategory, ClaimExtractor, IntentClassifier};

// Helper to create commit info
fn create_commit(
    message: &str,
    timestamp: i64,
    files: Vec<&str>,
    issue_num: Option<u32>,
    issue_created: Option<i64>,
    branch: &str,
    added_tests: usize,
    fixed_tests: usize,
) -> CommitInfo {
    CommitInfo {
        message: message.to_string(),
        timestamp_seconds: timestamp,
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
