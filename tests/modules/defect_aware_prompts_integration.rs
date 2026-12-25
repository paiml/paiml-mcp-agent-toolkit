// Integration test for DefectAwarePromptGenerator with real OIP data
// Tests end-to-end functionality with actual summary files

use pmat::prompts::DefectAwarePromptGenerator;

#[test]
fn test_prompt_quality_meets_requirements() {
    let oip_summary_path = "/tmp/oip-test-baseline.yaml";

    if !std::path::Path::new(oip_summary_path).exists() {
        println!("Skipping test - OIP summary not available");
        return;
    }

    let generator = DefectAwarePromptGenerator::from_file(oip_summary_path).unwrap();
    let prompt = generator.generate_prompt(
        "Implement HTTP client with retry logic",
        "Adding resilient API communication",
    );

    // Quality requirements for prompts
    assert!(prompt.len() > 100, "Prompt should be substantial");
    assert!(
        prompt.contains("Quality Requirements"),
        "Must include quality section"
    );
    assert!(
        prompt.contains("Quality Gates"),
        "Must include quality gates"
    );
    assert!(
        prompt.contains("Defect Patterns"),
        "Must include defect patterns"
    );

    // Should only include high-frequency defects (>= 10)
    assert!(prompt.contains("ConfigurationErrors")); // frequency = 25
    assert!(prompt.contains("IntegrationFailures")); // frequency = 18
}
