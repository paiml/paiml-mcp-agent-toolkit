#![allow(deprecated)]
#![cfg(feature = "red-phase-tests")]
//! Integration tests for `pmat prompt` command using assert_cmd
//!
//! These tests verify the prompt command works correctly as a CLI binary.

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_list() {
    let mut cmd = Command::cargo_bin("pmat").unwrap();
    cmd.args(["prompt", "show", "--list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Available Prompts:"))
        .stdout(predicate::str::contains("code-coverage"))
        .stdout(predicate::str::contains("debug"))
        .stdout(predicate::str::contains("continue"))
        .stdout(predicate::str::contains("EXTREME TDD"));
}

fn check_prompt_2(text: &str, part: &str, part_2: &str, part_3: &str, part_4: &str) {
    let mut cmd = Command::cargo_bin("pmat").unwrap();
    cmd.args(["prompt", "show", text])
        .assert()
        .success()
        .stdout(predicate::str::contains(part))
        .stdout(predicate::str::contains(part_2))
        .stdout(predicate::str::contains(part_3))
        .stdout(predicate::str::contains(part_4));
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_show_yaml_format() {
    check_prompt_2(
        "code-coverage",
        "name: code-coverage",
        "description:",
        "priority: critical",
        "coverage_target: 85",
    );
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_show_json_format() {
    let mut cmd = Command::cargo_bin("pmat").unwrap();
    cmd.args(["prompt", "show", "continue", "--format", "json"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("{"))
        .stdout(predicate::str::contains("\"name\": \"continue\""))
        .stdout(predicate::str::contains("\"priority\":"))
        .stdout(predicate::str::contains("\"category\":"));
}

fn check_prompt_3(text: &str, text_2: &str, part: &str, part_2: &str, part_3: &str) {
    let mut cmd = Command::cargo_bin("pmat").unwrap();
    cmd.args(["prompt", "show", text, "--format", text_2])
        .assert()
        .success()
        .stdout(predicate::str::contains(part))
        .stdout(predicate::str::contains(part_2))
        .stdout(predicate::str::contains(part_3));
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_show_text_format() {
    check_prompt_3("debug", "text", "Five Whys", "ROOT CAUSE", "EXTREME TDD");
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_show_variables() {
    let mut cmd = Command::cargo_bin("pmat").unwrap();
    cmd.args(["prompt", "show", "code-coverage", "--show-variables"])
        .assert()
        .success();
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_write_to_file() {
    let temp_dir = TempDir::new().unwrap();
    let output_path = temp_dir.path().join("test-prompt.yaml");

    let mut cmd = Command::cargo_bin("pmat").unwrap();
    cmd.args([
        "prompt",
        "mutation-testing",
        "-o",
        output_path.to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout(predicate::str::contains("Prompt written to"));

    // Verify file was created and contains expected content
    assert!(output_path.exists());
    let content = fs::read_to_string(output_path).unwrap();
    assert!(content.contains("name: mutation-testing"));
    assert!(content.contains("description:"));
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_json_to_file() {
    let temp_dir = TempDir::new().unwrap();
    let output_path = temp_dir.path().join("test-prompt.json");

    let mut cmd = Command::cargo_bin("pmat").unwrap();
    cmd.args([
        "prompt",
        "security-audit",
        "--format",
        "json",
        "-o",
        output_path.to_str().unwrap(),
    ])
    .assert()
    .success();

    // Verify JSON file is valid
    assert!(output_path.exists());
    let content = fs::read_to_string(output_path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&content).unwrap();
    assert_eq!(json["name"], "security-audit");
    assert_eq!(json["priority"], "critical");
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_all_available_prompts() {
    let prompts = [
        "code-coverage",
        "clean-repo-cruft",
        "continue",
        "assert-cmd-testing",
        "documentation",
        "debug",
        "mutation-testing",
        "performance-optimization",
        "quality-enforcement",
        "refactor-hotspots",
        "security-audit",
    ];

    for prompt in &prompts {
        let mut cmd = Command::cargo_bin("pmat").unwrap();
        cmd.args(["prompt", "show", prompt])
            .assert()
            .success()
            .stdout(predicate::str::contains(format!("name: {prompt}")));
    }
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_help() {
    check_prompt_2(
        "--help",
        "workflow prompts",
        "EXTREME TDD",
        "--list",
        "--format",
    );
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_missing_name_without_list() {
    let mut cmd = Command::cargo_bin("pmat").unwrap();
    cmd.args(["prompt"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("specify a prompt name"));
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_yaml_format_explicit() {
    check_prompt_3(
        "refactor-hotspots",
        "yaml",
        "name: refactor-hotspots",
        "category:",
        "priority:",
    );
}

fn check_prompt(text: &str, part: &str, part_2: &str) {
    let mut cmd = Command::cargo_bin("pmat").unwrap();
    cmd.args(["prompt", "show", text])
        .assert()
        .success()
        .stdout(predicate::str::contains(part))
        .stdout(predicate::str::contains(part_2));
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_clean_repo_cruft() {
    check_prompt("clean-repo-cruft", "temporary files", ".gitignore");
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_assert_cmd_testing() {
    check_prompt("assert-cmd-testing", "CLI", "assert_cmd");
}

/// FAILED: Integration test - requires pmat binary
#[ignore = "requires prompt integration setup"]
#[test]
// Integration test requires pmat binary
fn test_prompt_documentation() {
    check_prompt(
        "documentation",
        "pmat validate-docs",
        "pmat validate-readme",
    );
}

#[cfg(test)]
mod property_tests {
    use super::*;

    #[test]
    #[ignore] // Integration test requires pmat binary
    fn test_all_prompts_produce_valid_yaml() {
        let prompts = [
            "code-coverage",
            "clean-repo-cruft",
            "continue",
            "assert-cmd-testing",
            "documentation",
            "debug",
            "mutation-testing",
            "performance-optimization",
            "quality-enforcement",
            "refactor-hotspots",
            "security-audit",
            "github-ticket",
            "repo-image",
            "book-documentation",
            "comply-pmat",
            "implement",
        ];

        for prompt in &prompts {
            let mut cmd = Command::cargo_bin("pmat").unwrap();
            let output = cmd.args(["prompt", "show", prompt]).output().unwrap();

            assert!(output.status.success());
            let stdout = String::from_utf8(output.stdout).unwrap();

            // Parse as YAML to ensure it's valid
            let parsed: pmat::yaml::Value = pmat::yaml::from_str(&stdout)
                .unwrap_or_else(|e| panic!("Failed to parse YAML for {}: {}", prompt, e));

            // Verify required fields
            assert!(parsed["name"].as_str().is_some());
            assert!(parsed["description"].as_str().is_some());
            assert!(parsed["category"].as_str().is_some());
            assert!(parsed["priority"].as_str().is_some());
        }
    }

    /// FAILED: Integration test - requires pmat binary
    #[ignore = "requires prompt integration setup"]
    #[test]
    // Integration test requires pmat binary
    fn test_all_prompts_produce_valid_json() {
        let prompts = [
            "code-coverage",
            "clean-repo-cruft",
            "continue",
            "assert-cmd-testing",
            "documentation",
            "debug",
            "mutation-testing",
            "performance-optimization",
            "quality-enforcement",
            "refactor-hotspots",
            "security-audit",
            "github-ticket",
            "repo-image",
            "book-documentation",
            "comply-pmat",
            "implement",
        ];

        for prompt in &prompts {
            let mut cmd = Command::cargo_bin("pmat").unwrap();
            let output = cmd
                .args(["prompt", "show", prompt, "--format", "json"])
                .output()
                .unwrap();

            assert!(output.status.success());
            let stdout = String::from_utf8(output.stdout).unwrap();

            // Parse as JSON to ensure it's valid
            let parsed: serde_json::Value = serde_json::from_str(&stdout)
                .unwrap_or_else(|e| panic!("Failed to parse JSON for {}: {}", prompt, e));

            // Verify required fields
            assert!(parsed["name"].is_string());
            assert!(parsed["description"].is_string());
            assert!(parsed["category"].is_string());
            assert!(parsed["priority"].is_string());
        }
    }
}
