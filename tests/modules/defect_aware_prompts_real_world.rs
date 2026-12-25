// Real-world test with actual paiml organization data
// Validates end-to-end workflow: OIP analyze → summarize → PMAT prompt generation

use pmat::prompts::DefectAwarePromptGenerator;

#[test]
#[ignore = "requires defect analysis setup"]
fn test_paiml_defect_patterns() {
    let summary_path = "/tmp/paiml-summary.yaml";

    if !std::path::Path::new(summary_path).exists() {
        println!("⚠️  Skipping - run OIP analysis first");
        return;
    }

    let generator = DefectAwarePromptGenerator::from_file(summary_path).unwrap();

    println!("\n📋 PAIML Defect Patterns (frequency >= 10):");
    for pattern in generator
        .defect_patterns
        .iter()
        .filter(|p| p.frequency >= 10)
    {
        let avg_tdg = pattern.quality_signals.avg_tdg_score.unwrap_or(0.0);
        println!(
            "   • {} (freq: {}, TDG: {:.1})",
            pattern.category, pattern.frequency, avg_tdg
        );
    }

    // Validate that prompts only include high-frequency defects
    let prompt = generator.generate_prompt("Test task", "Test context");

    for pattern in generator.defect_patterns.iter() {
        if pattern.frequency >= 10 {
            assert!(
                prompt.contains(&pattern.category),
                "High-frequency defect {} should be in prompt",
                pattern.category
            );
        } else {
            assert!(
                !prompt.contains(&pattern.category),
                "Low-frequency defect {} should NOT be in prompt",
                pattern.category
            );
        }
    }
}

#[test]
#[ignore = "requires defect analysis setup"]
fn test_paiml_vs_test_data_comparison() {
    let test_baseline = "/tmp/oip-test-baseline.yaml";
    let paiml_summary = "/tmp/paiml-summary.yaml";

    if !std::path::Path::new(paiml_summary).exists() {
        println!("⚠️  Skipping - run OIP analysis first");
        return;
    }

    let paiml_gen = DefectAwarePromptGenerator::from_file(paiml_summary).unwrap();

    println!("\n🔍 Comparison: Test Data vs Real PAIML Data\n");
    println!("   PAIML:");
    println!(
        "      Repositories: {}",
        paiml_gen.metadata.repositories_analyzed
    );
    println!("      Commits: {}", paiml_gen.metadata.commits_analyzed);
    println!("      Patterns: {}", paiml_gen.defect_patterns.len());
    println!("      Analysis Date: {}", paiml_gen.metadata.analysis_date);

    if std::path::Path::new(test_baseline).exists() {
        let test_gen = DefectAwarePromptGenerator::from_file(test_baseline).unwrap();
        println!("\n   Test Baseline:");
        println!(
            "      Repositories: {}",
            test_gen.metadata.repositories_analyzed
        );
        println!("      Commits: {}", test_gen.metadata.commits_analyzed);
        println!("      Patterns: {}", test_gen.defect_patterns.len());

        // Compare prompt lengths
        let paiml_prompt = paiml_gen.generate_prompt("Test task", "Test context");
        let test_prompt = test_gen.generate_prompt("Test task", "Test context");

        println!("\n   Prompt Comparison:");
        println!("      PAIML prompt length: {} chars", paiml_prompt.len());
        println!("      Test prompt length: {} chars", test_prompt.len());
    }
}
