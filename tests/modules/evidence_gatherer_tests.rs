// EXTREME TDD: Evidence Gatherer Tests (RED Phase)
//
// Test-Driven Development for multi-source evidence validation
// Specification: Section 3.2 - Claim Categories
// Target: Gather empirical evidence for hallucination detection

use pmat::red_team::{Claim, ClaimCategory, EvidenceGatherer, EvidenceSource};

// RED Test 1: Gather evidence for test status claim
#[test]
fn test_gather_test_status_evidence() {
    let gatherer = EvidenceGatherer::new();

    let claim = create_test_status_claim("all tests passing", true);

    let evidence = gatherer.gather_evidence(&claim, &create_mock_repo_context());

    // Should check multiple sources
    assert!(evidence.len() >= 2);

    // Should include git history check
    assert!(evidence
        .iter()
        .any(|e| e.source == EvidenceSource::GitHistory));

    // Should include test execution
    assert!(evidence
        .iter()
        .any(|e| e.source == EvidenceSource::TestExecution));

    // Each evidence should have confidence score
    assert!(evidence
        .iter()
        .all(|e| e.confidence >= 0.0 && e.confidence <= 1.0));
}

// RED Test 2: Evidence supports claim (positive case)
#[test]
fn test_evidence_supports_claim() {
    let gatherer = EvidenceGatherer::new();

    let claim = create_coverage_claim("coverage at 85%", Some(85.0));

    // Mock: Actual coverage is 86% (supports claim)
    let context = create_mock_context_with_coverage(86.0);

    let evidence = gatherer.gather_evidence(&claim, &context);

    // Should find supporting evidence
    let coverage_evidence = evidence
        .iter()
        .find(|e| e.source == EvidenceSource::CoverageReport)
        .expect("Coverage evidence should exist");

    assert!(coverage_evidence.supports_claim);
    assert!(coverage_evidence.confidence > 0.8); // High confidence
}

// RED Test 3: Evidence contradicts claim (hallucination detected)
#[test]
fn test_evidence_contradicts_claim() {
    let gatherer = EvidenceGatherer::new();

    let claim = create_coverage_claim("coverage at 85%", Some(85.0));

    // Mock: Actual coverage is 65% (contradicts claim)
    let context = create_mock_context_with_coverage(65.0);

    let evidence = gatherer.gather_evidence(&claim, &context);

    // Should find contradicting evidence
    let coverage_evidence = evidence
        .iter()
        .find(|e| e.source == EvidenceSource::CoverageReport)
        .expect("Coverage evidence should exist");

    assert!(!coverage_evidence.supports_claim);
    assert!(coverage_evidence.confidence > 0.8); // High confidence in contradiction
    assert!(coverage_evidence.details.contains("65")); // Show actual value
}

// RED Test 10: Migration evidence - old system still referenced
#[test]
fn test_migration_evidence_old_system_referenced() {
    let gatherer = EvidenceGatherer::new();

    let claim = create_migration_claim("Complete migration to libsql", true);

    // Mock: Old system (sled) still referenced in 15 files
    let context = create_mock_context_with_old_system_refs("sled", 15);

    let evidence = gatherer.gather_evidence(&claim, &context);

    let migration_evidence = evidence
        .iter()
        .find(|e| e.source == EvidenceSource::CodeGrep)
        .expect("Code grep evidence should exist");

    assert!(!migration_evidence.supports_claim);
    assert!(migration_evidence.details.contains("15 files"));
    assert!(migration_evidence.details.contains("sled"));
}

// RED Test 12: Qualified claim (has scope) requires less evidence
#[test]
fn test_qualified_claim_evidence_gathering() {
    let gatherer = EvidenceGatherer::new();

    // Claim with scope qualifier ("MVP - Sprint 42")
    let mut claim = create_feature_completion_claim("Complete feature X", false);
    claim.has_scope_qualifier = true;
    claim.scope = Some("MVP - Sprint 42".to_string());

    let context = create_mock_repo_context();

    let evidence = gatherer.gather_evidence(&claim, &context);

    // Qualified claims should still gather evidence but interpret it differently
    // (This is tested in interpretation, not gathering)
    assert!(!evidence.is_empty());
}

// RED Test 15: Evidence details are human-readable
#[test]
fn test_evidence_details_human_readable() {
    let gatherer = EvidenceGatherer::new();

    let claim = create_test_status_claim("all tests passing", true);
    let context = create_mock_repo_context();

    let evidence = gatherer.gather_evidence(&claim, &context);

    // All evidence should have non-empty, descriptive details
    assert!(evidence.iter().all(|e| !e.details.is_empty()));
    assert!(evidence.iter().all(|e| e.details.len() > 10)); // Reasonably descriptive
}

// Helper functions to create test data
fn create_test_status_claim(text: &str, is_absolute: bool) -> Claim {
    Claim {
        category: ClaimCategory::TestStatus,
        text: text.to_string(),
        is_absolute,
        numeric_value: None,
        issue_number: None,
        has_scope_qualifier: false,
        scope: None,
    }
}

fn create_coverage_claim(text: &str, value: Option<f64>) -> Claim {
    Claim {
        category: ClaimCategory::Coverage,
        text: text.to_string(),
        is_absolute: false,
        numeric_value: value,
        issue_number: None,
        has_scope_qualifier: false,
        scope: None,
    }
}

fn create_feature_completion_claim(text: &str, is_absolute: bool) -> Claim {
    Claim {
        category: ClaimCategory::FeatureCompletion,
        text: text.to_string(),
        is_absolute,
        numeric_value: None,
        issue_number: None,
        has_scope_qualifier: false,
        scope: None,
    }
}

fn create_migration_claim(text: &str, is_absolute: bool) -> Claim {
    Claim {
        category: ClaimCategory::Migration,
        text: text.to_string(),
        is_absolute,
        numeric_value: None,
        issue_number: None,
        has_scope_qualifier: false,
        scope: None,
    }
}

// Mock context creators (implementations will vary based on EvidenceGatherer design)
use pmat::red_team::RepositoryContext;

fn create_mock_repo_context() -> RepositoryContext {
    RepositoryContext::new_mock()
}

fn create_mock_context_with_coverage(coverage: f64) -> RepositoryContext {
    RepositoryContext::new_mock().with_coverage(coverage)
}

fn create_mock_context_with_old_system_refs(old_system: &str, count: usize) -> RepositoryContext {
    RepositoryContext::new_mock().with_code_grep_results(old_system, count)
}
