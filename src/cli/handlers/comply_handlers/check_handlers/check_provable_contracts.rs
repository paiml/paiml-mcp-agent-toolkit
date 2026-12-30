// Provable Contracts compliance checks (CB-1200)
//
// Detects if a project uses provable-contracts YAML contract files
// and validates them in-process via read-only `provable_contracts` APIs.
// Integrates contract quality scoring into pmat comply quality gates.

/// Quick check if a directory contains any contract YAML files (not just binding.yaml).
pub(super) fn has_contract_yamls(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            let p = e.path();
            p.is_file()
                && p.extension()
                    .is_some_and(|ext| ext == "yaml" || ext == "yml")
                && !p
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().contains("binding"))
        })
}

/// The value of the first `name = "…"` in a manifest.
fn first_name(cargo_toml: &Path) -> Option<String> {
    let content = std::fs::read_to_string(cargo_toml).ok()?;
    let mut lines = content.lines().map(str::trim);
    let line = lines.find(|line| line.starts_with("name") && line.contains('='))?;
    let name = line.split('=').nth(1)?;
    Some(name.trim().trim_matches('"').to_string())
}

/// Resolve the contracts directory — sibling provable-contracts preferred, local fallback.
/// Prefers ../provable-contracts/contracts/<name> because it contains only provable-contracts
/// YAMLs. Local contracts/ may contain pmat work contracts (different schema) that pv lint
/// cannot parse.
fn resolve_contracts_dir(project_path: &Path) -> Option<std::path::PathBuf> {
    let abs = std::fs::canonicalize(project_path).ok()?;
    let parent = abs.parent()?;
    let pv_contracts = parent.join("provable-contracts").join("contracts");
    if pv_contracts.exists() {
        // Try directory name first
        let dir_name = abs.file_name()?.to_str()?;
        let sibling = pv_contracts.join(dir_name);
        if sibling.exists() {
            return Some(sibling);
        }
        // Try Cargo.toml package name (e.g., paiml-mcp-agent-toolkit → pmat)
        if let Some(name) = first_name(&project_path.join("Cargo.toml")) {
            let by_pkg = pv_contracts.join(name);
            if by_pkg.exists() {
                return Some(by_pkg);
            }
        }
    }
    // Fallback: local contracts/ if it has provable-contracts YAMLs
    let local = project_path.join("contracts");
    if local.exists() && has_contract_yamls(&local) {
        return Some(local);
    }
    None
}
//
// Auto-skips if no contracts/ directory or *.yaml contract files found.

use std::path::Path;

use provable_contracts::binding::parse_binding;
use provable_contracts::lint::finding::LintFinding;
use provable_contracts::lint::{
    collect_yaml_files, run_named_gate, GateDetail, GateResult, NamedGateOutcome,
};
use provable_contracts::schema::parse_contract;
use provable_contracts::scoring::{score_contract, Grade};

use super::types::*;

/// Check if project uses provable-contracts and validate contract quality (CB-1200)
///
/// Detection: looks for `contracts/` directory containing YAML files with
/// `proof_obligations` or `equations` keys (provable-contracts schema markers).
///
/// If detected, runs read-only in-process `provable_contracts::lint::run_named_gate(..., "validate")`
/// and in-memory contract scoring (zero `pv` subprocess, zero disk writes) and reports:
/// - Contract count and coverage
/// - Proof obligation status
/// - Quality score (A-F grade)
/// - Any validation errors or warnings
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_provable_contracts(project_path: &Path) -> ComplianceCheck {
    // Phase 1: Detect if this project uses provable-contracts
    let contracts_dir = match resolve_contracts_dir(project_path) {
        Some(d) => d,
        None => {
            return skip_check(
                "CB-1200: Provable Contracts",
                "No provable-contract YAML files found in contracts/",
            );
        }
    };

    let contract_files = find_contract_files(&contracts_dir);
    if contract_files.is_empty() {
        return skip_check(
            "CB-1200: Provable Contracts",
            "No provable-contract YAML files found in contracts/",
        );
    }

    // Phase 2: Run read-only in-process validation + score (zero external `pv` binary)
    let (lint_result, score_result) =
        run_in_process_lint_and_score(&contracts_dir, &contract_files);

    // Phase 3: Check binding coverage
    let binding_result = check_binding_coverage(project_path);

    // Build composite result
    build_provable_contracts_result(&contract_files, lint_result, score_result, binding_result)
}

fn looks_like_a_contract(yaml: &str) -> bool {
    [
        "proof_obligations",
        "equations:",
        "falsification_tests",
        "kani_harnesses",
    ]
    .iter()
    .any(|key| yaml.contains(key))
}

/// Find YAML files that are provable-contracts schema files
fn find_contract_files(contracts_dir: &Path) -> Vec<String> {
    let mut files = Vec::new();

    for entry in walkdir::WalkDir::new(contracts_dir)
        .max_depth(3)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if path.is_file()
            && (path.extension().is_some_and(|e| e == "yaml" || e == "yml"))
            && !is_binding_file(path)
        {
            let content = std::fs::read_to_string(path).unwrap_or_default();
            if looks_like_a_contract(&content) {
                let rel = path.strip_prefix(contracts_dir).unwrap_or(path);
                files.push(rel.display().to_string());
            }
        }
    }

    files
}

/// Check if a YAML file is a binding registry (not a contract)
fn is_binding_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().contains("binding"))
}

fn fail_lint(warnings: usize, details: Vec<String>) -> PvLintResult {
    PvLintResult {
        passed: false,
        errors: 1,
        warnings,
        error_details: details,
    }
}

fn extract_validate_result(gate: &GateResult, findings: &[LintFinding]) -> PvLintResult {
    if gate.name != "validate" {
        return fail_lint(0, vec!["in-process validate gate did not run".into()]);
    }
    let GateDetail::Validate {
        contracts,
        errors,
        warnings,
        error_messages,
    } = &gate.detail
    else {
        return fail_lint(
            0,
            vec!["in-process validate gate returned unexpected detail".into()],
        );
    };
    if *contracts == 0 {
        return fail_lint(
            *warnings,
            vec![
                "0 contracts validated in-process (use .yaml extension outside excluded subdirs)"
                    .into(),
            ],
        );
    }
    if !gate.passed && *errors == 0 {
        let mut details: Vec<String> = findings.iter().take(5).map(|f| f.message.clone()).collect();
        if details.is_empty() {
            details.push("in-process validate gate reported failure".into());
        }
        return fail_lint(*warnings, details);
    }
    PvLintResult {
        passed: gate.passed && *errors == 0,
        errors: *errors,
        warnings: *warnings,
        error_details: error_messages.iter().take(5).cloned().collect(),
    }
}

fn score_contracts_read_only(contracts_dir: &Path) -> PvScoreResult {
    let mut paths = Vec::new();
    collect_yaml_files(contracts_dir, &mut paths);
    paths.sort();
    let binding_path = contracts_dir.join("binding.yaml");
    let binding = binding_path
        .is_file()
        .then(|| parse_binding(&binding_path).ok())
        .flatten();
    let (mut total, mut count) = (0.0f64, 0usize);
    for path in &paths {
        if let Ok(contract) = parse_contract(path) {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("contract");
            total += score_contract(&contract, binding.as_ref(), stem).composite;
            count += 1;
        }
    }
    if count == 0 {
        return PvScoreResult {
            overall_score: 0.0,
            grade: "?".into(),
            error: Some("No contract score computed".into()),
        };
    }
    let mean = total / count as f64;
    PvScoreResult {
        overall_score: mean,
        grade: Grade::from_score(mean).to_string(),
        error: None,
    }
}

fn unvalidated_contract_files(contracts_dir: &Path, discovered: &[String]) -> Vec<String> {
    let mut walked = Vec::new();
    collect_yaml_files(contracts_dir, &mut walked);
    let walked_rel: std::collections::BTreeSet<String> = walked
        .iter()
        .map(|p| {
            p.strip_prefix(contracts_dir)
                .unwrap_or(p)
                .display()
                .to_string()
        })
        .collect();
    let mut skipped: Vec<String> = discovered
        .iter()
        .filter(|f| !walked_rel.contains(f.as_str()))
        .cloned()
        .collect();
    skipped.sort();
    skipped
}

fn merge_unvalidated(mut lint: PvLintResult, unvalidated: &[String]) -> PvLintResult {
    if unvalidated.is_empty() {
        return lint;
    }
    lint.passed = false;
    lint.errors = lint.errors.saturating_add(unvalidated.len());
    let mut details: Vec<String> = unvalidated
        .iter()
        .take(5)
        .map(|u| format!("unvalidated contract skipped by linter: {u}"))
        .collect();
    details.extend(lint.error_details);
    details.truncate(5);
    lint.error_details = details;
    lint
}

/// Run read-only in-process validation and scoring (zero disk writes, zero subprocesses).
fn run_in_process_lint_and_score(
    contracts_dir: &Path,
    discovered: &[String],
) -> (PvLintResult, PvScoreResult) {
    let unvalidated = unvalidated_contract_files(contracts_dir, discovered);
    match run_named_gate(contracts_dir, "validate") {
        NamedGateOutcome::Ran { result, findings } => (
            merge_unvalidated(extract_validate_result(&result, &findings), &unvalidated),
            score_contracts_read_only(contracts_dir),
        ),
        _ => (
            fail_lint(0, vec!["in-process validate gate unavailable".into()]),
            PvScoreResult {
                overall_score: 0.0,
                grade: "?".into(),
                error: Some("No contract score computed".into()),
            },
        ),
    }
}

/// Check binding.yaml coverage for the project
fn check_binding_coverage(project_path: &Path) -> BindingResult {
    let contracts_dir =
        resolve_contracts_dir(project_path).unwrap_or_else(|| project_path.join("contracts"));

    // Look for binding.yaml files in contracts/
    let binding_files: Vec<_> = walkdir::WalkDir::new(&contracts_dir)
        .max_depth(3)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| is_binding_file(e.path()) && e.path().is_file())
        .collect();

    if binding_files.is_empty() {
        return BindingResult::default();
    }

    let mut result = BindingResult {
        has_bindings: true,
        ..BindingResult::default()
    };
    for entry in &binding_files {
        let content = std::fs::read_to_string(entry.path()).unwrap_or_default();
        for line in content.lines().filter(|line| line.contains("status:")) {
            result.count(line);
        }
    }
    result
}

// --- Result types ---

struct PvLintResult {
    passed: bool,
    errors: usize,
    warnings: usize,
    error_details: Vec<String>,
}

struct PvScoreResult {
    overall_score: f64,
    grade: String,
    error: Option<String>,
}

#[derive(Default)]
struct BindingResult {
    has_bindings: bool,
    total_bindings: usize,
    implemented: usize,
    partial: usize,
    not_implemented: usize,
}

impl BindingResult {
    /// One `status:` line of a binding file.
    fn count(&mut self, status: &str) {
        self.total_bindings += 1;
        let not_implemented = status.contains("not_implemented");
        if status.contains("implemented") && !not_implemented {
            self.implemented += 1;
        } else if status.contains("partial") {
            self.partial += 1;
        } else if not_implemented {
            self.not_implemented += 1;
        }
    }
}

// --- Result builder ---

fn build_provable_contracts_result(
    contract_files: &[String],
    lint: PvLintResult,
    score: PvScoreResult,
    binding: BindingResult,
) -> ComplianceCheck {
    use crate::cli::colors as c;

    let mut parts = Vec::new();
    let mut has_errors = false;
    let mut has_warnings = false;

    // Contract count
    parts.push(format!(
        "{} contract(s) found",
        c::number(&contract_files.len().to_string())
    ));

    // Lint results
    if lint.passed {
        parts.push(c::pass("lint passed").to_string());
    } else {
        has_errors = true;
        parts.push(format!(
            "{} lint: {} error(s), {} warning(s)",
            c::fail(""),
            c::number(&lint.errors.to_string()),
            c::number(&lint.warnings.to_string()),
        ));
        for detail in lint.error_details.iter().take(3) {
            parts.push(format!("  {}", c::dim(detail)));
        }
    }

    // Score results
    if score.error.is_none() && score.overall_score > 0.0 {
        let grade_str = format!("grade {}", score.grade);
        let grade_colored = if score.overall_score >= 0.8 {
            c::pass(&grade_str)
        } else if score.overall_score >= 0.6 {
            format!(
                "{}{}{}",
                crate::cli::colors::YELLOW,
                grade_str,
                crate::cli::colors::RESET
            )
        } else {
            c::fail(&grade_str)
        };
        parts.push(format!(
            "Score: {:.0}% ({})",
            score.overall_score * 100.0,
            grade_colored
        ));

        if score.overall_score < 0.7 {
            has_warnings = true;
        }
    }

    // Binding results
    if binding.has_bindings {
        let coverage_pct = if binding.total_bindings > 0 {
            (binding.implemented as f64 / binding.total_bindings as f64) * 100.0
        } else {
            0.0
        };

        parts.push(format!(
            "Bindings: {}/{} implemented ({:.0}%)",
            c::number(&binding.implemented.to_string()),
            c::number(&binding.total_bindings.to_string()),
            coverage_pct,
        ));

        if binding.not_implemented > 0 {
            has_warnings = true;
            parts.push(format!(
                "  {} unimplemented binding(s)",
                c::number(&binding.not_implemented.to_string()),
            ));
        }
    }

    let message = parts.join("\n    ");
    let (status, severity) = if has_errors {
        (CheckStatus::Fail, Severity::Error)
    } else if has_warnings {
        (CheckStatus::Warn, Severity::Warning)
    } else {
        (CheckStatus::Pass, Severity::Info)
    };

    ComplianceCheck {
        name: "CB-1200: Provable Contracts".into(),
        status,
        message,
        severity,
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_no_contracts_dir_skips() {
        let temp = tempfile::tempdir().unwrap();
        let check = check_provable_contracts(temp.path());
        assert_eq!(check.status, CheckStatus::Skip);
        assert!(check.message.contains("No provable-contract"));
    }

    #[test]
    fn test_empty_contracts_dir_skips() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("contracts")).unwrap();
        let check = check_provable_contracts(temp.path());
        assert_eq!(check.status, CheckStatus::Skip);
        assert!(check.message.contains("No provable-contract YAML"));
    }

    #[test]
    fn test_non_contract_yaml_skips() {
        let temp = tempfile::tempdir().unwrap();
        let contracts_dir = temp.path().join("contracts");
        std::fs::create_dir(&contracts_dir).unwrap();
        std::fs::write(contracts_dir.join("config.yaml"), "some_key: some_value\n").unwrap();
        let check = check_provable_contracts(temp.path());
        assert_eq!(check.status, CheckStatus::Skip);
    }

    #[test]
    fn test_contract_yaml_detected() {
        let temp = tempfile::tempdir().unwrap();
        let contracts_dir = temp.path().join("contracts");
        std::fs::create_dir(&contracts_dir).unwrap();
        std::fs::write(
            contracts_dir.join("softmax-kernel-v1.yaml"),
            "equations:\n  softmax:\n    formula: test\nproof_obligations:\n  - type: invariant\n",
        )
        .unwrap();
        let files = find_contract_files(&contracts_dir);
        assert_eq!(files.len(), 1);
        assert!(files[0].contains("softmax"));
    }

    #[test]
    fn test_binding_file_excluded_from_contracts() {
        let temp = tempfile::tempdir().unwrap();
        let contracts_dir = temp.path().join("contracts");
        std::fs::create_dir(&contracts_dir).unwrap();
        std::fs::write(
            contracts_dir.join("binding.yaml"),
            "bindings:\n  - contract: test\n    status: implemented\n",
        )
        .unwrap();
        let files = find_contract_files(&contracts_dir);
        assert!(files.is_empty());
    }

    #[test]
    fn test_is_binding_file() {
        assert!(is_binding_file(Path::new(
            "contracts/aprender/binding.yaml"
        )));
        assert!(is_binding_file(Path::new("binding.yaml")));
        assert!(!is_binding_file(Path::new("softmax-kernel-v1.yaml")));
    }

    #[test]
    fn test_in_process_lint_and_score_catches_malformed_contract() {
        let temp = tempfile::tempdir().expect("tempdir");
        let contracts_dir = temp.path().join("contracts");
        std::fs::create_dir(&contracts_dir).expect("mkdir contracts");
        std::fs::write(
            contracts_dir.join("broken-v1.yaml"),
            "equations:\n  eq1: not_a_map\n",
        )
        .expect("write broken yaml");
        let check = check_provable_contracts(temp.path());
        assert_eq!(check.status, CheckStatus::Fail);
        assert_eq!(check.severity, Severity::Error);
        assert!(!temp.path().join(".pv").exists());
        assert!(!contracts_dir.join(".pv").exists());
    }

    #[test]
    fn test_in_process_lint_and_score_evaluates_valid_contract() {
        let temp = tempfile::tempdir().expect("tempdir");
        let contracts_dir = temp.path().join("contracts");
        std::fs::create_dir(&contracts_dir).expect("mkdir contracts");
        std::fs::write(
            contracts_dir.join("demo-v1.yaml"),
            r#"metadata:
  version: "1.0.0"
  kind: pattern
  description: "Demo contract for in-process lint verification"
  references:
    - "Internal specification"
equations:
  identity:
    formula: "f(x) = x"
    domain: "x in R"
    invariants:
      - "f(x) == x"
proof_obligations:
  - type: invariant
    property: "Identity preservation"
    formal: "forall x, f(x) = x"
falsification_tests:
  - id: FALSIFY-DEMO-001
    rule: "Identity preservation"
    prediction: "f(1) == 1"
    if_fails: "Identity violated"
"#,
        )
        .expect("write demo yaml");
        let discovered = find_contract_files(&contracts_dir);
        let (lint, score) = run_in_process_lint_and_score(&contracts_dir, &discovered);
        assert!(
            lint.passed,
            "expected valid contract to pass lint: {:?}",
            lint.error_details
        );
        assert_eq!(lint.errors, 0);
        assert!(score.error.is_none());
        assert!(score.overall_score > 0.0);
        assert!(!temp.path().join(".pv").exists());
        assert!(!contracts_dir.join(".pv").exists());
    }

    #[test]
    fn test_in_process_yml_vacuity_fails_closed() {
        let temp = tempfile::tempdir().expect("tempdir");
        let contracts_dir = temp.path().join("contracts");
        std::fs::create_dir(&contracts_dir).expect("mkdir contracts");
        std::fs::write(
            contracts_dir.join("broken.yml"),
            "equations:\n  eq1: not_a_map\n",
        )
        .expect("write broken yml");
        let check = check_provable_contracts(temp.path());
        assert_eq!(check.status, CheckStatus::Fail);
        assert_eq!(check.severity, Severity::Error);
        assert!(!temp.path().join(".pv").exists());
    }

    #[test]
    fn test_extract_validate_result_fails_closed_when_gate_failed_with_zero_errors() {
        let gate = GateResult {
            name: "validate".into(),
            passed: false,
            skipped: false,
            verdict: provable_contracts::ontology::verdict::Verdict::Fail,
            duration_ms: 0,
            detail: GateDetail::Validate {
                contracts: 1,
                errors: 0,
                warnings: 0,
                error_messages: vec![],
            },
            extra: None,
        };
        let finding = LintFinding::new(
            "PV-ENT-002",
            provable_contracts::lint::rules::RuleSeverity::Error,
            "entity style violation",
            "demo.yaml",
        );
        let res = extract_validate_result(&gate, &[finding]);
        assert!(!res.passed);
        assert_eq!(res.errors, 1);
        assert!(res.error_details.iter().any(|d| d.contains("entity style")));
    }

    #[test]
    fn test_in_process_partial_vacuity_fails_closed() {
        let temp = tempfile::tempdir().expect("tempdir");
        let contracts_dir = temp.path().join("contracts");
        std::fs::create_dir(&contracts_dir).expect("mkdir contracts");
        let valid_yaml = r#"metadata:
  version: "1.0.0"
  kind: pattern
  description: "Valid contract for partial-vacuity test"
  references:
    - "Internal specification"
equations:
  identity:
    formula: "f(x) = x"
    domain: "x in R"
    invariants:
      - "f(x) == x"
proof_obligations:
  - type: invariant
    property: "Identity preservation"
    formal: "forall x, f(x) = x"
falsification_tests:
  - id: FALSIFY-DEMO-001
    rule: "Identity preservation"
    prediction: "f(1) == 1"
    if_fails: "Identity violated"
"#;
        std::fs::write(contracts_dir.join("good-v1.yaml"), valid_yaml).expect("write good yaml");

        // Counterexample A: malformed .yml alongside valid .yaml
        let yml = contracts_dir.join("broken.yml");
        std::fs::write(&yml, "equations:\n  eq1: not_a_map\n").expect("write broken yml");
        let check = check_provable_contracts(temp.path());
        assert_eq!(check.status, CheckStatus::Fail);
        assert_eq!(check.severity, Severity::Error);
        assert!(check.message.contains("broken.yml"));
        assert!(!temp.path().join(".pv").exists());
        std::fs::remove_file(&yml).expect("remove broken yml");

        // Counterexample B: malformed contract in UNWALKED_DIRS (legacy/) alongside valid .yaml
        let legacy = contracts_dir.join("legacy");
        std::fs::create_dir(&legacy).expect("mkdir legacy");
        let legacy_file = legacy.join("broken.yaml");
        std::fs::write(&legacy_file, "equations:\n  eq1: not_a_map\n").expect("write legacy yaml");
        let check = check_provable_contracts(temp.path());
        assert_eq!(check.status, CheckStatus::Fail);
        assert_eq!(check.severity, Severity::Error);
        assert!(check.message.contains("legacy/broken.yaml"));
        assert!(!temp.path().join(".pv").exists());
        std::fs::remove_file(&legacy_file).expect("remove legacy yaml");

        // Counterexample C: malformed dotfile alongside valid .yaml
        let dotfile = contracts_dir.join(".broken.yaml");
        std::fs::write(&dotfile, "equations:\n  eq1: not_a_map\n").expect("write dotfile yaml");
        let check = check_provable_contracts(temp.path());
        assert_eq!(check.status, CheckStatus::Fail);
        assert_eq!(check.severity, Severity::Error);
        assert!(check.message.contains(".broken.yaml"));
        assert!(!temp.path().join(".pv").exists());
    }

    #[test]
    fn test_binding_coverage_no_bindings() {
        let temp = tempfile::tempdir().unwrap();
        let contracts_dir = temp.path().join("contracts");
        std::fs::create_dir(&contracts_dir).unwrap();
        let result = check_binding_coverage(temp.path());
        assert!(!result.has_bindings);
    }

    #[test]
    fn test_binding_coverage_with_bindings() {
        let temp = tempfile::tempdir().unwrap();
        let contracts_dir = temp.path().join("contracts");
        std::fs::create_dir(&contracts_dir).unwrap();
        std::fs::write(
            contracts_dir.join("binding.yaml"),
            "bindings:\n  - contract: a.yaml\n    status: implemented\n  - contract: b.yaml\n    status: partial\n  - contract: c.yaml\n    status: not_implemented\n",
        )
        .unwrap();
        let result = check_binding_coverage(temp.path());
        assert!(result.has_bindings);
        assert_eq!(result.total_bindings, 3);
        assert_eq!(result.implemented, 1);
        assert_eq!(result.partial, 1);
        assert_eq!(result.not_implemented, 1);
    }

    #[test]
    fn test_build_result_all_pass() {
        let files = vec!["softmax.yaml".to_string()];
        let lint = PvLintResult {
            passed: true,
            errors: 0,
            warnings: 0,
            error_details: vec![],
        };
        let score = PvScoreResult {
            overall_score: 0.9,
            grade: "A".into(),
            error: None,
        };
        let binding = BindingResult {
            has_bindings: true,
            total_bindings: 5,
            implemented: 5,
            partial: 0,
            not_implemented: 0,
        };
        let check = build_provable_contracts_result(&files, lint, score, binding);
        assert_eq!(check.status, CheckStatus::Pass);
    }

    #[test]
    fn test_build_result_lint_errors() {
        let files = vec!["test.yaml".to_string()];
        let lint = PvLintResult {
            passed: false,
            errors: 2,
            warnings: 0,
            error_details: vec!["Missing proof_obligations".into()],
        };
        let score = PvScoreResult {
            overall_score: 0.0,
            grade: "?".into(),
            error: None,
        };
        let binding = BindingResult {
            has_bindings: false,
            total_bindings: 0,
            implemented: 0,
            partial: 0,
            not_implemented: 0,
        };
        let check = build_provable_contracts_result(&files, lint, score, binding);
        assert_eq!(check.status, CheckStatus::Fail);
        assert_eq!(check.severity, Severity::Error);
    }

    #[test]
    fn test_build_result_low_score_warns() {
        let files = vec!["test.yaml".to_string()];
        let lint = PvLintResult {
            passed: true,
            errors: 0,
            warnings: 0,
            error_details: vec![],
        };
        let score = PvScoreResult {
            overall_score: 0.5,
            grade: "F".into(),
            error: None,
        };
        let binding = BindingResult {
            has_bindings: false,
            total_bindings: 0,
            implemented: 0,
            partial: 0,
            not_implemented: 0,
        };
        let check = build_provable_contracts_result(&files, lint, score, binding);
        assert_eq!(check.status, CheckStatus::Warn);
    }
}
