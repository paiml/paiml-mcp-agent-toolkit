// Tests for rust tooling scorer
// Extracted for file health compliance (CB-040)

use super::*;

mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_scorer_creation() {
        let scorer = RustToolingScorer::new();
        assert_eq!(scorer.name(), "Rust Tooling & CI/CD");
        assert_eq!(scorer.max_points(), 130.0); // v2.0: 25 + 12 + 37 + 35 + 10 + 11 (profiles)
    }

    #[test]
    fn test_scorer_implements_trait() {
        let scorer = RustToolingScorer::new();
        let _trait_obj: &dyn Scorer = &scorer;
    }

    // v2.0 Workspace Lints Tests (RED phase - following EXTREME TDD)

    #[test]
    fn test_workspace_lints_no_cargo_toml() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let score = scorer.score_workspace_lints(temp_dir.path(), None).unwrap();
        assert_eq!(
            score, 0.0,
            "Should return 0 points when Cargo.toml doesn't exist"
        );
    }

    fn check_workspace_lints(content: &str, expected_score: f64, message: &str) {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, content).unwrap();

        let score = scorer.score_workspace_lints(temp_dir.path(), None).unwrap();
        assert_eq!(score, expected_score, "{message}");
    }

    #[test]
    fn test_workspace_lints_no_workspace_section() {
        // Create Cargo.toml without workspace lints
        check_workspace_lints(
            r#"
[package]
name = "test"
version = "0.1.0"
edition = "2021"
"#,
            0.0,
            "Should return 0 points when no workspace lints configured",
        );
    }

    #[test]
    fn test_workspace_lints_rust_only() {
        check_workspace_lints(
            r#"
[workspace.lints.rust]
rust_2018_idioms = { level = "warn", priority = -1 }
unreachable_pub = "warn"
"#,
            9.0,
            "Should get 5pts (workspace lints) + 4pts (high-value: unreachable_pub)",
        );
    }

    #[test]
    fn test_workspace_lints_clippy_only() {
        check_workspace_lints(r#"
[workspace.lints.clippy]
checked_conversions = "warn"
fallible_impl_from = "warn"
"#, 9.0, "Should get 5pts (workspace lints) + 4pts (high-value: checked_conversions, fallible_impl_from)");
    }

    #[test]
    fn test_workspace_lints_both_rust_and_clippy() {
        check_workspace_lints(
            r#"
[workspace.lints.rust]
unsafe_op_in_unsafe_fn = "warn"
unused_lifetimes = "warn"

[workspace.lints.clippy]
checked_conversions = "warn"
"#,
            9.0,
            "Should get 5pts (workspace lints) + 4pts (high-value lints)",
        );
    }

    fn check_workspace_lints_2(content: &str, content_2: &str, message: &str) {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, content).unwrap();

        let clippy_toml = temp_dir.path().join(".clippy.toml");
        std::fs::write(&clippy_toml, content_2).unwrap();

        let score = scorer.score_workspace_lints(temp_dir.path(), None).unwrap();
        assert_eq!(score, 12.0, "{message}");
    }

    #[test]
    fn test_workspace_lints_with_clippy_toml() {
        check_workspace_lints_2(
            r#"
[workspace.lints.clippy]
checked_conversions = "warn"
"#,
            r#"
disallowed-methods = [
    { path = "std::option::Option::map_or", reason = "prefer map(..).unwrap_or(..)" },
]
"#,
            "Should get 5pts + 4pts + 3pts (clippy.toml) = 12pts",
        );
    }

    #[test]
    fn test_workspace_lints_full_score() {
        // Create Cargo.toml with workspace lints (like clap/tokio)
        // Create .clippy.toml with disallowed-methods
        check_workspace_lints_2(
            r#"
[workspace.lints.rust]
rust_2018_idioms = { level = "warn", priority = -1 }
unreachable_pub = "warn"
unsafe_op_in_unsafe_fn = "warn"
unused_lifetimes = "warn"

[workspace.lints.clippy]
checked_conversions = "warn"
fallible_impl_from = "warn"
"#,
            r#"
allow-print-in-tests = true
disallowed-methods = [
    { path = "std::option::Option::map_or", reason = "prefer map(..).unwrap_or(..)" },
    { path = "std::iter::Iterator::for_each", reason = "prefer for loops" },
]
"#,
            "Should get full 12 points: 5 + 4 + 3",
        );
    }

    #[test]
    fn test_workspace_lints_no_high_value_lints() {
        check_workspace_lints(
            r#"
[workspace.lints.clippy]
# Low-value lints only (no correctness/safety lints)
bool_assert_comparison = "allow"
"#,
            5.0,
            "Should get 5pts (workspace section exists) but not 4pts (no high-value lints)",
        );
    }

    // CI/CD Integration Tests (v2.0 Phase 2)
    // Based on "Learn from Rust Giants" specification
    // Academic Foundation: Hilton 2016 ASE, Memon 2017 ICSE-SEIP

    #[test]
    fn test_ci_cd_full_score() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        // Create .github/workflows directory
        let workflows_dir = temp_dir.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows_dir).unwrap();

        // Create ci.yml with multi-platform matrix (like clap/tokio)
        let ci_workflow = workflows_dir.join("ci.yml");
        std::fs::write(
            &ci_workflow,
            r#"
name: CI

on: [push, pull_request]

jobs:
  test:
    strategy:
      matrix:
        os: [ubuntu-latest, windows-latest, macos-latest]
        features: [minimal, default, full]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - run: cargo test --features ${{ matrix.features }}
"#,
        )
        .unwrap();

        // Create audit.yml workflow (security)
        let audit_workflow = workflows_dir.join("audit.yml");
        std::fs::write(
            &audit_workflow,
            r#"
name: Security Audit

on:
  schedule:
    - cron: '0 0 * * *'

jobs:
  audit:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: cargo audit
"#,
        )
        .unwrap();

        // Create bench.yml workflow (benchmarks)
        let bench_workflow = workflows_dir.join("bench.yml");
        std::fs::write(
            &bench_workflow,
            r#"
name: Benchmarks

on: [push]

jobs:
  benchmark:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: cargo bench
"#,
        )
        .unwrap();

        // Create justfile (Rust-native build automation)
        let justfile = temp_dir.path().join("justfile");
        std::fs::write(
            &justfile,
            r#"
# Build commands
build:
    cargo build --release

# Test commands
test:
    cargo test

# Lint commands
lint:
    cargo clippy -- -D warnings

# Benchmark commands
bench:
    cargo bench
"#,
        )
        .unwrap();

        let score = scorer
            .score_ci_cd_integration(temp_dir.path(), None)
            .unwrap();

        // Expected score:
        // Multi-platform: +6 (Linux+Windows+Mac)
        // Feature matrix: +4 (minimal, default, full)
        // CI workflow diversity: +6 (≥3 workflows: ci.yml, audit.yml, bench.yml)
        // Dedicated audit: +4 (audit.yml)
        // Dedicated benchmark: +3 (bench.yml)
        // Build automation (justfile): +5
        // Common targets: +3 (build, test, lint, bench all present)
        // Note: Separate workflows for stress/loom (+3) NOT counted (no stress.yml/loom.yml)
        // Total: 31 points
        assert_eq!(score, 31.0, "Should get 31 points for complete CI/CD setup");
    }

    fn check_ci_cd(file: &str, content: &str, expected_score: f64, message: &str) {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let workflows_dir = temp_dir.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows_dir).unwrap();

        let ci_workflow = workflows_dir.join(file);
        std::fs::write(&ci_workflow, content).unwrap();

        let score = scorer
            .score_ci_cd_integration(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, expected_score, "{message}");
    }

    #[test]
    fn test_ci_cd_multi_platform_only() {
        // Only multi-platform CI, no other workflows
        check_ci_cd(
            "ci.yml",
            r#"
jobs:
  test:
    strategy:
      matrix:
        os: [ubuntu-latest, windows-latest, macos-latest]
"#,
            6.0,
            "Should get 6pts for Linux+Windows+Mac",
        );
    }

    #[test]
    fn test_ci_cd_feature_matrix() {
        check_ci_cd(
            "ci.yml",
            r#"
jobs:
  test:
    strategy:
      matrix:
        features: [minimal, default, full]
"#,
            4.0,
            "Should get 4pts for feature matrix testing",
        );
    }

    #[test]
    fn test_ci_cd_workflow_counting() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let workflows_dir = temp_dir.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows_dir).unwrap();

        // Create 3 workflows (ci, test, lint)
        std::fs::write(workflows_dir.join("ci.yml"), "name: CI").unwrap();
        std::fs::write(workflows_dir.join("test.yml"), "name: Test").unwrap();
        std::fs::write(workflows_dir.join("lint.yml"), "name: Lint").unwrap();

        let score = scorer
            .score_ci_cd_integration(temp_dir.path(), None)
            .unwrap();
        // +6 for ≥3 workflows + +2 for dedicated lint workflow = 8 total
        assert_eq!(
            score, 8.0,
            "Should get 8pts (6 for ≥3 workflows + 2 for lint workflow)"
        );
    }

    #[test]
    fn test_ci_cd_dedicated_audit_workflow() {
        check_ci_cd(
            "audit.yml",
            r#"
name: Security Audit
jobs:
  audit:
    steps:
      - run: cargo audit
"#,
            4.0,
            "Should get 4pts for dedicated audit workflow",
        );
    }

    #[test]
    fn test_ci_cd_dedicated_benchmark_workflow() {
        check_ci_cd(
            "bench.yml",
            r#"
name: Benchmarks
jobs:
  benchmark:
    steps:
      - run: cargo bench
"#,
            3.0,
            "Should get 3pts for dedicated benchmark workflow",
        );
    }

    fn check_ci_cd_detection(file: &str, content: &str, expected_score: f64, message: &str) {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let justfile = temp_dir.path().join(file);
        std::fs::write(&justfile, content).unwrap();

        let score = scorer
            .score_ci_cd_integration(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, expected_score, "{message}");
    }

    #[test]
    fn test_ci_cd_justfile_detection() {
        // Create justfile with common targets
        check_ci_cd_detection(
            "justfile",
            r#"
build:
    cargo build

test:
    cargo test

lint:
    cargo clippy

bench:
    cargo bench
"#,
            8.0,
            "Should get 5pts for justfile + 3pts for common targets",
        );
    }

    #[test]
    fn test_ci_cd_makefile_detection() {
        // Create Makefile (downgraded to 3pts per TPS review)
        check_ci_cd_detection(
            "Makefile",
            r#"
build:
	cargo build

test:
	cargo test
"#,
            5.0,
            "Should get 5pts for Makefile (#244: equal to justfile)",
        );
    }

    #[test]
    fn test_ci_cd_no_workflows() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let score = scorer
            .score_ci_cd_integration(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, 0.0, "Should get 0pts with no CI/CD infrastructure");
    }

    #[test]
    fn test_ci_cd_partial_platform_coverage() {
        // Only Linux and Windows (no Mac)
        check_ci_cd(
            "ci.yml",
            r#"
jobs:
  test:
    strategy:
      matrix:
        os: [ubuntu-latest, windows-latest]
"#,
            0.0,
            "Should get 0pts - all 3 platforms required (Linux+Windows+Mac)",
        );
    }

    // Advanced Metadata Tests (v2.0 Phase 3)
    // Based on "Learn from Rust Giants" specification
    // Academic Foundation: Aghajani 2019 ICSE, FSE 2022

    // docs.rs Metadata Tests (10pts total)

    fn check_docs_rs_metadata(content: &str, expected_score: f64, message: &str) {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, content).unwrap();

        let score = scorer
            .score_docs_rs_metadata(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, expected_score, "{message}");
    }

    #[test]
    fn test_docs_rs_metadata_full_score() {
        // +5 for [package.metadata.docs.rs]
        // +3 for all-features = true
        // +2 for --generate-link-to-definition
        check_docs_rs_metadata(
            r#"
[package]
name = "test-crate"
version = "1.0.0"

[package.metadata.docs.rs]
all-features = true
rustdoc-args = ["--cfg", "docsrs", "--generate-link-to-definition"]
"#,
            10.0,
            "Should get full 10 points for complete docs.rs config",
        );
    }

    #[test]
    fn test_docs_rs_metadata_basic() {
        check_docs_rs_metadata(
            r#"
[package]
name = "test-crate"

[package.metadata.docs.rs]
features = ["std"]
"#,
            5.0,
            "Should get 5pts for basic docs.rs metadata",
        );
    }

    #[test]
    fn test_docs_rs_no_metadata() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, "[package]\nname = \"test\"").unwrap();

        let score = scorer
            .score_docs_rs_metadata(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, 0.0, "Should get 0pts with no docs.rs metadata");
    }

    // Workspace Organization Tests (13pts total)

    fn check_workspace_organization(content: &str, expected_score: f64, message: &str) {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, content).unwrap();

        let score = scorer
            .score_workspace_organization(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, expected_score, "{message}");
    }

    #[test]
    fn test_workspace_organization_full_score() {
        // +6 for [workspace] section
        // +3 for resolver = "2"
        // +2 for [workspace.dependencies]
        // +2 for [workspace.package]
        check_workspace_organization(
            r#"
[workspace]
members = ["crate-a", "crate-b"]
resolver = "2"

[workspace.dependencies]
serde = "1.0"
tokio = { version = "1.0", features = ["full"] }

[workspace.package]
version = "1.0.0"
edition = "2021"
license = "MIT"
authors = ["Test Author"]
"#,
            13.0,
            "Should get full 13 points for complete workspace config",
        );
    }

    #[test]
    fn test_workspace_organization_basic() {
        check_workspace_organization(
            r#"
[workspace]
members = ["crate-a"]
"#,
            6.0,
            "Should get 6pts for basic workspace",
        );
    }

    #[test]
    fn test_workspace_organization_with_resolver() {
        check_workspace_organization(
            r#"
[workspace]
members = ["crate-a"]
resolver = "2"
"#,
            9.0,
            "Should get 9pts (6 for workspace + 3 for resolver)",
        );
    }

    #[test]
    fn test_workspace_organization_no_workspace() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, "[package]\nname = \"single-crate\"").unwrap();

        let score = scorer
            .score_workspace_organization(temp_dir.path(), None)
            .unwrap();
        assert_eq!(
            score, 0.0,
            "Should get 0pts for single-crate project (no workspace)"
        );
    }

    // Release Automation Tests (12pts total)

    #[test]
    fn test_release_automation_full_score() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(
            &cargo_toml,
            r#"
[package]
name = "test-crate"

[workspace]
members = ["crate-a", "crate-b"]

[package.metadata.release]
shared-version = true
tag-name = "v{{version}}"
pre-release-replacements = [
  {file="CHANGELOG.md", search="Unreleased", replace="{{version}}", min=1},
]
"#,
        )
        .unwrap();

        // Create post-release workflow
        let workflows_dir = temp_dir.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows_dir).unwrap();
        std::fs::write(
            workflows_dir.join("post-release.yml"),
            r#"
name: Post-Release
on:
  release:
    types: [published]
"#,
        )
        .unwrap();

        let score = scorer
            .score_release_automation(temp_dir.path(), None)
            .unwrap();
        // +5 for [package.metadata.release]
        // +3 for CHANGELOG.md automation (pre-release-replacements)
        // +2 for shared-version (workspace version sync)
        // +2 for post-release.yml workflow
        assert_eq!(
            score, 12.0,
            "Should get full 12 points for complete release automation"
        );
    }

    fn check_release_automation(content: &str, expected_score: f64, message: &str) {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, content).unwrap();

        let score = scorer
            .score_release_automation(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, expected_score, "{message}");
    }

    #[test]
    fn test_release_automation_basic_metadata() {
        check_release_automation(
            r#"
[package.metadata.release]
tag-name = "v{{version}}"
"#,
            5.0,
            "Should get 5pts for basic release metadata",
        );
    }

    #[test]
    fn test_release_automation_changelog_only() {
        check_release_automation(
            r#"
[package.metadata.release]
pre-release-replacements = [
  {file="CHANGELOG.md", search="Unreleased", replace="{{version}}"},
]
"#,
            8.0,
            "Should get 8pts (5 for metadata + 3 for changelog automation)",
        );
    }

    #[test]
    fn test_release_automation_no_metadata() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, "[package]\nname = \"test\"").unwrap();

        let score = scorer
            .score_release_automation(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, 0.0, "Should get 0pts with no release automation");
    }

    // MSRV Tracking Tests (10pts total)

    #[test]
    fn test_msrv_tracking_full_score() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        // Create Cargo.toml with rust-version
        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(
            &cargo_toml,
            r#"
[package]
name = "test-crate"
rust-version = "1.74"
"#,
        )
        .unwrap();

        // Create README with MSRV documentation
        let readme = temp_dir.path().join("README.md");
        std::fs::write(&readme, "MSRV: 1.74").unwrap();

        // Create CI workflow testing MSRV
        let workflows_dir = temp_dir.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows_dir).unwrap();
        std::fs::write(
            workflows_dir.join("ci.yml"),
            r#"
jobs:
  test:
    strategy:
      matrix:
        rust: [1.74, stable]
"#,
        )
        .unwrap();

        let score = scorer.score_msrv_tracking(temp_dir.path(), None).unwrap();
        // +5 for rust-version field
        // +3 for CI testing MSRV
        // +2 for README documentation
        assert_eq!(
            score, 10.0,
            "Should get full 10 points for complete MSRV tracking"
        );
    }

    #[test]
    fn test_msrv_tracking_cargo_toml_only() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(
            &cargo_toml,
            r#"
[package]
rust-version = "1.68"
"#,
        )
        .unwrap();

        let score = scorer.score_msrv_tracking(temp_dir.path(), None).unwrap();
        assert_eq!(score, 5.0, "Should get 5pts for rust-version field only");
    }

    #[test]
    fn test_msrv_tracking_with_ci() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, "[package]\nrust-version = \"1.70\"").unwrap();

        let workflows_dir = temp_dir.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows_dir).unwrap();
        std::fs::write(workflows_dir.join("msrv.yml"), "rust: [1.70, stable]").unwrap();

        let score = scorer.score_msrv_tracking(temp_dir.path(), None).unwrap();
        assert_eq!(score, 8.0, "Should get 8pts (5 for field + 3 for CI)");
    }

    #[test]
    fn test_msrv_tracking_no_rust_version() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, "[package]\nname = \"test\"").unwrap();

        let score = scorer.score_msrv_tracking(temp_dir.path(), None).unwrap();
        assert_eq!(score, 0.0, "Should get 0pts without rust-version field");
    }

    // Release Profile Optimization Tests (11pts total)

    fn check_release_profiles(content: &str, expected_score: f64, message: &str) {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, content).unwrap();

        let score = scorer
            .score_release_profiles(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, expected_score, "{message}");
    }

    #[test]
    fn test_release_profiles_full_score() {
        // +4 for LTO in release
        // +3 for codegen-units = 1
        // +2 for panic = "abort" in release
        // +2 for panic = "abort" in dev
        check_release_profiles(
            r#"
[package]
name = "test-crate"

[profile.release]
lto = true
codegen-units = 1
panic = "abort"

[profile.dev]
panic = "abort"
"#,
            11.0,
            "Should get full 11 points for optimized release profiles",
        );
    }

    #[test]
    fn test_release_profiles_release_only() {
        check_release_profiles(
            r#"
[profile.release]
lto = true
codegen-units = 1
panic = "abort"
"#,
            9.0,
            "Should get 9pts (4+3+2 for release profile only)",
        );
    }

    #[test]
    fn test_release_profiles_lto_penalty() {
        // +4 for LTO in release
        // -3 penalty for LTO in dev (slows TDD)
        check_release_profiles(
            r#"
[profile.release]
lto = true

[profile.dev]
lto = true
"#,
            1.0,
            "Should get 1pt (4 - 3 penalty for LTO in dev)",
        );
    }

    #[test]
    fn test_release_profiles_lto_in_test_penalty() {
        check_release_profiles(
            r#"
[profile.release]
lto = true

[profile.test]
lto = true
"#,
            1.0,
            "Should get 1pt (4 - 3 penalty for LTO in test)",
        );
    }

    #[test]
    fn test_release_profiles_no_optimizations() {
        let scorer = RustToolingScorer::new();
        let temp_dir = TempDir::new().unwrap();

        let cargo_toml = temp_dir.path().join("Cargo.toml");
        std::fs::write(&cargo_toml, "[package]\nname = \"test\"").unwrap();

        let score = scorer
            .score_release_profiles(temp_dir.path(), None)
            .unwrap();
        assert_eq!(score, 0.0, "Should get 0pts with no profile optimizations");
    }

    #[test]
    fn test_release_profiles_partial() {
        check_release_profiles(
            r#"
[profile.release]
lto = "thin"
"#,
            4.0,
            "Should get 4pts for LTO (thin counts)",
        );
    }
}

// Coverage tests extracted to rust_tooling_scorer_coverage_tests.rs for file health compliance (CB-040)
#[path = "rust_tooling_scorer_coverage_tests.rs"]
mod coverage_tests;
