#![cfg_attr(coverage_nightly, coverage(off))]

use super::*;
use std::path::PathBuf;

fn create_test_result(status: MutantStatus, file: &str, line: usize) -> MutationResult {
    MutationResult {
        mutant: Mutant {
            id: format!("test_{}", line),
            original_file: PathBuf::from(file),
            mutated_source: String::new(),
            location: SourceLocation {
                line,
                column: 1,
                end_line: line,
                end_column: 10,
            },
            operator: MutationOperatorType::ArithmeticReplacement,
            hash: format!("hash_{}", line),
            status: status.clone(),
        },
        status,
        test_failures: vec![],
        execution_time_ms: 100,
        error_message: None,
    }
}

#[test]
fn a_score_counts_killed_and_survived() {
    let results = vec![
        create_test_result(MutantStatus::Killed, "foo.rs", 10),
        create_test_result(MutantStatus::Survived, "foo.rs", 20),
    ];

    let score = MutationScore::from_results(&results);

    assert_eq!(score.total, 2);
    assert_eq!(score.killed, 1);
    assert_eq!(score.survived, 1);
    assert!((score.score - 0.5).abs() < 0.01);
}

#[test]
fn equivalent_mutants_do_not_count() {
    let results = vec![
        create_test_result(MutantStatus::Killed, "foo.rs", 10),
        create_test_result(MutantStatus::Killed, "foo.rs", 20),
        create_test_result(MutantStatus::Equivalent, "foo.rs", 30),
    ];

    let score = MutationScore::from_results(&results);

    // Score should be 2/2 = 1.0 (equivalent mutants excluded)
    assert_eq!(score.score, 1.0);
    assert_eq!(score.equivalent, 1);
}
