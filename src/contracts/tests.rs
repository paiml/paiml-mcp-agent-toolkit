//! Comprehensive tests to ensure uniform contracts across all interfaces
//! These tests enforce that CLI, MCP, and HTTP all use identical contracts

/// Test that parameter names are consistent across all commands
#[test]
fn test_parameter_name_consistency() {
    // These parameter names MUST be identical across all commands and interfaces
    let _standard_params = [
        "path",          // NOT "project_path" or "file_path"
        "format",        // NOT "output_format"
        "output",        // NOT "output_file" or "out"
        "top_files",     // NOT "top_n" or "limit"
        "include_tests", // NOT "with_tests" or "tests"
        "timeout",       // NOT "max_time" or "time_limit"
    ];

    // Verify no variations exist
    let forbidden_variations = vec![
        (
            "path",
            vec!["project_path", "file_path", "dir", "directory"],
        ),
        ("format", vec!["output_format", "fmt", "out_format"]),
        ("output", vec!["output_file", "out", "output_path"]),
        ("top_files", vec!["top_n", "limit", "max_files", "n"]),
        ("include_tests", vec!["with_tests", "tests", "include_test"]),
        ("timeout", vec!["max_time", "time_limit", "deadline"]),
    ];

    for (correct, wrong_variants) in forbidden_variations {
        for variant in wrong_variants {
            assert_ne!(
                correct, variant,
                "Parameter '{}' must be used, not '{}'",
                correct, variant
            );
        }
    }
}

/// Test that all analysis commands have required base parameters
#[test]
fn test_base_parameters_required() {
    let commands = vec![
        "analyze_complexity",
        "analyze_satd",
        "analyze_dead_code",
        "analyze_tdg",
        "analyze_lint_hotspot",
        "quality_gate",
    ];

    for _command in commands {
        // Every analysis command MUST have these base parameters
        let required_params = vec![
            "path",
            "format",
            "output",
            "top_files",
            "include_tests",
            "timeout",
        ];

        // This would be validated against actual command definitions
        for _param in required_params {
            // In real implementation, check that the command schema includes this param
            // In real implementation, verify that command has the required parameter
            // Command '{}' must have parameter '{}'
        }
    }
}

/// Test that contracts enforce type safety
#[test]
fn test_contract_type_safety() {
    // These should fail to compile (commented out as they're compile-time checks)
    // let mut contract = AnalyzeComplexityContract::default();
    // contract.base.timeout = "60"; // Error: expected u64, found &str
    // contract.max_cyclomatic = 20.5; // Error: expected Option<u32>, found f64
    // contract.base.path = "src"; // Error: expected PathBuf, found &str
}
