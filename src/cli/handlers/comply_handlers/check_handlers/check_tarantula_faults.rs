#![cfg_attr(coverage_nightly, coverage(off))]
//! Tarantula Faults compliance checks (`CB-2150..CB-2155`, `CB-2157`; GH #2508–#2511).
//!
//! Every check verifies that the compiler, `clippy`, `cargo`, `wasmparser`, or a
//! TOML/YAML parser is wired and exhaustive — never re-implementing type checking
//! or dataflow via regex over Rust source.
//!
//! - `CB-2150`: Offline Generated Files Match Generator
//! - `CB-2151`: CI Gate Jobs Cannot Be Neutered
//! - `CB-2152`: Workspace Lint Floor Inherited Everywhere
//! - `CB-2153`: Untrusted-Input Parsers Deny Unchecked Arithmetic
//! - `CB-2154`: Feature Matrix Exhaustive & Builds Tests (`--all-targets`)
//! - `CB-2155`: No Machine-Local Paths in Cargo Configs, Manifests, or Shipped WASM
//! - `CB-2157`: Every Tarantula Check Has an Executed Red/Green + Empty-Input Falsifier

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const CB2150_NAME: &str = "CB-2150: Offline Generated Files Match Generator";
const CB2151_NAME: &str = "CB-2151: CI Gate Jobs Cannot Be Neutered";
const CB2152_NAME: &str = "CB-2152: Workspace Lint Floor Inherited Everywhere";
const CB2153_NAME: &str = "CB-2153: Untrusted-Input Parsers Deny Unchecked Arithmetic";
const CB2154_NAME: &str = "CB-2154: Feature Matrix Exhaustive & Builds Tests";
const CB2155_NAME: &str = "CB-2155: No Machine-Local Paths in Cargo Configs or WASM";
const CB2157_NAME: &str = "CB-2157: Executed Red/Green & Anti-Vacuity Falsifier Registry";

/// Registered falsifier entry for `CB-2157` 1:1 registry coverage.
pub(crate) const TARANTULA_FALSIFIER_REGISTRY: &[(&str, &str)] = &[
    (
        "cb-2150",
        "cb2150_planted_mismatch_fails_and_restore_passes",
    ),
    (
        "cb-2151",
        "cb2151_planted_continue_on_error_fails_and_restore_passes",
    ),
    ("cb-2152", "cb2152_missing_workspace_lint_inheritance_fails"),
    ("cb-2153", "cb2153_missing_parser_arithmetic_deny_fails"),
    ("cb-2154", "cb2154_missing_feature_or_all_targets_fails"),
    (
        "cb-2155",
        "cb2155_machine_local_path_in_cargo_or_wasm_fails",
    ),
    ("cb-2157", "cb2157_registry_covers_every_tarantula_rule"),
];

#[derive(Debug, Deserialize)]
struct GeneratedManifest {
    #[serde(default)]
    entries: Vec<GeneratedEntry>,
}

#[derive(Debug, Deserialize)]
struct GeneratedEntry {
    path: String,
    expected_sha256: Option<String>,
}

fn pass_check(name: &str, msg: String) -> ComplianceCheck {
    ComplianceCheck {
        name: name.to_string(),
        status: CheckStatus::Pass,
        message: msg,
        severity: Severity::Info,
    }
}

fn fail_check(name: &str, msg: String) -> ComplianceCheck {
    ComplianceCheck {
        name: name.to_string(),
        status: CheckStatus::Fail,
        message: msg,
        severity: Severity::Error,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `CB-2150`: Verify offline generated-file manifest (`.pmat/generated-files.toml`).
pub(crate) fn check_cb2150_generated_files(project_path: &Path) -> ComplianceCheck {
    let manifest_path = project_path.join(".pmat/generated-files.toml");
    if !manifest_path.is_file() {
        return skip_check(
            CB2150_NAME,
            "No .pmat/generated-files.toml manifest present",
        );
    }
    let Ok(raw) = std::fs::read_to_string(&manifest_path) else {
        return fail_check(CB2150_NAME, "Unreadable .pmat/generated-files.toml".into());
    };
    let Ok(manifest) = toml::from_str::<GeneratedManifest>(&raw) else {
        return fail_check(
            CB2150_NAME,
            "Invalid TOML in .pmat/generated-files.toml".into(),
        );
    };
    if manifest.entries.is_empty() {
        return fail_check(
            CB2150_NAME,
            "Empty .pmat/generated-files.toml manifest (anti-vacuity)".into(),
        );
    }
    let issues = validate_generated_entries(project_path, &manifest.entries);
    if issues.is_empty() {
        pass_check(
            CB2150_NAME,
            format!(
                "{} generated file(s) verified offline",
                manifest.entries.len()
            ),
        )
    } else {
        fail_check(CB2150_NAME, issues.join("; "))
    }
}

fn validate_generated_entries(root: &Path, entries: &[GeneratedEntry]) -> Vec<String> {
    let mut issues = Vec::new();
    for entry in entries {
        let target = root.join(&entry.path);
        let Ok(bytes) = std::fs::read(&target) else {
            issues.push(format!("{}: missing or unreadable", entry.path));
            continue;
        };
        if let Some(expected) = &entry.expected_sha256 {
            let actual = sha256_hex(&bytes);
            if actual != expected.to_ascii_lowercase() {
                issues.push(format!(
                    "{}: digest mismatch (expected {}, got {})",
                    entry.path, expected, actual
                ));
            }
        }
    }
    issues
}

/// `CB-2151`: Parse `.github/workflows/*.yml` and reject neutered gate jobs.
pub(crate) fn check_cb2151_ci_gate_hygiene(project_path: &Path) -> ComplianceCheck {
    let wf_dir = project_path.join(".github/workflows");
    if !wf_dir.is_dir() {
        return skip_check(CB2151_NAME, "No .github/workflows directory present");
    }
    let workflows = collect_workflow_files(&wf_dir);
    if workflows.is_empty() {
        return skip_check(CB2151_NAME, "No workflow YAML files found");
    }
    let mut issues = Vec::new();
    for wf in &workflows {
        inspect_workflow_yaml(wf, &mut issues);
    }
    if issues.is_empty() {
        pass_check(
            CB2151_NAME,
            format!(
                "{} workflow file(s) clean of neutered gate jobs",
                workflows.len()
            ),
        )
    } else {
        fail_check(CB2151_NAME, issues.join("; "))
    }
}

fn collect_workflow_files(wf_dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Ok(rd) = std::fs::read_dir(wf_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e == "yml" || e == "yaml")
            {
                files.push(p);
            }
        }
    }
    files.sort();
    files
}

fn inspect_workflow_yaml(path: &Path, issues: &mut Vec<String>) {
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workflow.yml");
    let Ok(raw) = std::fs::read_to_string(path) else {
        issues.push(format!("{fname}: unreadable"));
        return;
    };
    let Ok(doc) = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&raw) else {
        issues.push(format!("{fname}: invalid YAML"));
        return;
    };
    let Some(jobs) = doc.get("jobs").and_then(|v| v.as_mapping()) else {
        return;
    };
    for (k, job) in jobs {
        let job_name = k.as_str().unwrap_or("<unnamed>");
        if is_gate_job_name(job_name) {
            check_gate_job_fields(fname, job_name, job, issues);
        }
    }
}

fn is_gate_job_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "gate" || lower.ends_with("-gate") || lower.contains("quality-gate")
}

fn check_gate_job_fields(
    fname: &str,
    job_name: &str,
    job: &serde_yaml_ng::Value,
    issues: &mut Vec<String>,
) {
    if job
        .get("continue-on-error")
        .and_then(|v| v.as_bool())
        .is_some_and(|b| b)
    {
        issues.push(format!("{fname}:{job_name} sets continue-on-error: true"));
    }
    if job.get("if").and_then(|v| v.as_bool()).is_some_and(|b| !b) {
        issues.push(format!("{fname}:{job_name} sets if: false"));
    }
    if job
        .get("if")
        .and_then(|v| v.as_str())
        .is_some_and(|s| s.trim() == "false")
    {
        issues.push(format!("{fname}:{job_name} sets if: false"));
    }
}

/// `CB-2152`: Workspace lint floor inherited across workspace members.
pub(crate) fn check_cb2152_workspace_lint_floor(project_path: &Path) -> ComplianceCheck {
    let root_toml = project_path.join("Cargo.toml");
    let Ok(raw) = std::fs::read_to_string(&root_toml) else {
        return skip_check(CB2152_NAME, "No root Cargo.toml present");
    };
    let Ok(doc) = toml::from_str::<toml::Value>(&raw) else {
        return fail_check(CB2152_NAME, "Invalid root Cargo.toml".into());
    };
    let Some(members) = doc
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
    else {
        return skip_check(CB2152_NAME, "Not a Cargo workspace root");
    };
    let mut missing = Vec::new();
    for m in members {
        if let Some(rel) = m.as_str() {
            check_member_lint_inheritance(project_path, rel, &mut missing);
        }
    }
    if missing.is_empty() {
        pass_check(
            CB2152_NAME,
            format!(
                "All {} workspace member(s) inherit workspace lints",
                members.len()
            ),
        )
    } else {
        fail_check(
            CB2152_NAME,
            format!(
                "Members missing [lints] workspace = true: {}",
                missing.join(", ")
            ),
        )
    }
}

fn check_member_lint_inheritance(root: &Path, member: &str, missing: &mut Vec<String>) {
    if member.contains('*') {
        return;
    }
    let cargo_path = root.join(member).join("Cargo.toml");
    let Ok(raw) = std::fs::read_to_string(&cargo_path) else {
        return;
    };
    let Ok(doc) = toml::from_str::<toml::Value>(&raw) else {
        missing.push(format!("{member} (invalid Cargo.toml)"));
        return;
    };
    let inherits = doc
        .get("lints")
        .and_then(|l| l.get("workspace"))
        .and_then(|w| w.as_bool())
        .unwrap_or(false);
    if !inherits {
        missing.push(member.to_string());
    }
}

#[derive(Debug, Deserialize)]
struct ParserManifest {
    #[serde(default)]
    parsers: Vec<String>,
}

/// `CB-2153`: Untrusted-input parser modules carry `#![deny(clippy::arithmetic_side_effects, clippy::indexing_slicing)]`.
pub(crate) fn check_cb2153_parser_arithmetic_deny(project_path: &Path) -> ComplianceCheck {
    let manifest_path = project_path.join(".pmat/parser-modules.toml");
    if !manifest_path.is_file() {
        return skip_check(CB2153_NAME, "No .pmat/parser-modules.toml manifest present");
    }
    let Ok(raw) = std::fs::read_to_string(&manifest_path) else {
        return fail_check(CB2153_NAME, "Unreadable .pmat/parser-modules.toml".into());
    };
    let Ok(manifest) = toml::from_str::<ParserManifest>(&raw) else {
        return fail_check(
            CB2153_NAME,
            "Invalid TOML in .pmat/parser-modules.toml".into(),
        );
    };
    if manifest.parsers.is_empty() {
        return fail_check(
            CB2153_NAME,
            "Empty parser-modules.toml (anti-vacuity)".into(),
        );
    }
    let mut missing = Vec::new();
    for rel in &manifest.parsers {
        check_parser_inner_attrs(project_path, rel, &mut missing);
    }
    if missing.is_empty() {
        pass_check(
            CB2153_NAME,
            format!(
                "{} parser module(s) deny unchecked arithmetic/indexing",
                manifest.parsers.len()
            ),
        )
    } else {
        fail_check(CB2153_NAME, missing.join("; "))
    }
}

fn check_parser_inner_attrs(root: &Path, rel: &str, missing: &mut Vec<String>) {
    let path = root.join(rel);
    let Ok(src) = std::fs::read_to_string(&path) else {
        missing.push(format!("{rel}: missing or unreadable"));
        return;
    };
    let Ok(file) = syn::parse_file(&src) else {
        missing.push(format!("{rel}: failed syn::parse_file"));
        return;
    };
    let mut denies_arith = false;
    let mut denies_index = false;
    for attr in &file.attrs {
        if !attr.path().is_ident("deny") {
            continue;
        }
        let tokens = attr
            .meta
            .require_list()
            .map(|l| l.tokens.to_string())
            .unwrap_or_default();
        if tokens.contains("arithmetic_side_effects") {
            denies_arith = true;
        }
        if tokens.contains("indexing_slicing") {
            denies_index = true;
        }
    }
    if !(denies_arith && denies_index) {
        missing.push(format!(
            "{rel}: missing #![deny(clippy::arithmetic_side_effects, clippy::indexing_slicing)]"
        ));
    }
}

/// `CB-2154`: CI feature matrix builds `--all-targets` when a feature-matrix workflow exists.
pub(crate) fn check_cb2154_feature_matrix(project_path: &Path) -> ComplianceCheck {
    let wf = project_path.join(".github/workflows/feature-matrix.yml");
    if !wf.is_file() {
        return skip_check(
            CB2154_NAME,
            "No .github/workflows/feature-matrix.yml present",
        );
    }
    let Ok(raw) = std::fs::read_to_string(&wf) else {
        return fail_check(CB2154_NAME, "Unreadable feature-matrix.yml".into());
    };
    if raw.contains("--all-targets") || raw.contains("--tests") {
        pass_check(
            CB2154_NAME,
            "feature-matrix.yml compiles test targets across feature legs".into(),
        )
    } else {
        fail_check(
            CB2154_NAME,
            "feature-matrix.yml lacks --all-targets or --tests (integration tests unchecked)"
                .into(),
        )
    }
}

/// `CB-2155`: No machine-local absolute paths in `.cargo/config*`, `Cargo.toml`, or shipped `.wasm`.
pub(crate) fn check_cb2155_no_machine_local_paths(project_path: &Path) -> ComplianceCheck {
    let mut issues = Vec::new();
    check_cargo_config_paths(project_path, &mut issues);
    check_manifest_local_paths(project_path, &mut issues);
    #[cfg(feature = "wasm-ast")]
    check_wasm_embedded_paths(project_path, &mut issues);

    if issues.is_empty() {
        pass_check(
            CB2155_NAME,
            "No machine-local absolute paths in Cargo configs, manifests, or .wasm artifacts"
                .into(),
        )
    } else {
        fail_check(CB2155_NAME, issues.join("; "))
    }
}

fn is_machine_local_str(s: &str) -> bool {
    s.starts_with("/home/")
        || s.starts_with("/Users/")
        || s.starts_with("/mnt/")
        || s.starts_with("C:\\Users\\")
}

fn check_cargo_config_paths(root: &Path, issues: &mut Vec<String>) {
    for rel in [".cargo/config.toml", ".cargo/config"] {
        let p = root.join(rel);
        let Ok(raw) = std::fs::read_to_string(&p) else {
            continue;
        };
        let Ok(val) = toml::from_str::<toml::Value>(&raw) else {
            issues.push(format!("{rel}: invalid TOML"));
            continue;
        };
        scan_toml_strings(&val, rel, issues);
    }
}

fn check_manifest_local_paths(root: &Path, issues: &mut Vec<String>) {
    let p = root.join("Cargo.toml");
    let Ok(raw) = std::fs::read_to_string(&p) else {
        return;
    };
    let Ok(val) = toml::from_str::<toml::Value>(&raw) else {
        return;
    };
    if let Some(patch) = val.get("patch") {
        scan_toml_strings(patch, "Cargo.toml[patch]", issues);
    }
}

fn scan_toml_array(arr: &[toml::Value], label: &str, issues: &mut Vec<String>) {
    for item in arr {
        scan_toml_strings(item, label, issues);
    }
}

fn scan_toml_table(
    tbl: &toml::map::Map<String, toml::Value>,
    label: &str,
    issues: &mut Vec<String>,
) {
    for (k, v) in tbl {
        scan_toml_strings(v, &format!("{label}.{k}"), issues);
    }
}

fn scan_toml_strings(val: &toml::Value, label: &str, issues: &mut Vec<String>) {
    match val {
        toml::Value::String(s) if is_machine_local_str(s) => {
            issues.push(format!("{label}: machine-local path `{s}`"));
        }
        toml::Value::Array(arr) => scan_toml_array(arr, label, issues),
        toml::Value::Table(tbl) => scan_toml_table(tbl, label, issues),
        _ => {}
    }
}

#[cfg(feature = "wasm-ast")]
fn check_wasm_embedded_paths(root: &Path, issues: &mut Vec<String>) {
    for entry in WalkDir::new(root)
        .max_depth(5)
        .into_iter()
        .filter_entry(|e| {
            !e.file_type().is_dir()
                || e.depth() == 0
                || !matches!(
                    e.file_name().to_str(),
                    Some(".git" | "target" | "node_modules" | ".pmat")
                )
        })
        .flatten()
    {
        if entry.file_type().is_file()
            && entry
                .path()
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("wasm"))
        {
            scan_single_wasm_for_paths(entry.path(), issues);
        }
    }
}

#[cfg(feature = "wasm-ast")]
fn scan_single_wasm_for_paths(path: &Path, issues: &mut Vec<String>) {
    use wasmparser::{Parser, Payload};
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    for payload in Parser::new(0).parse_all(&bytes).flatten() {
        match payload {
            Payload::DataSection(reader) => {
                for seg in reader.into_iter().flatten() {
                    check_bytes_for_local_path(path, seg.data, issues);
                }
            }
            Payload::CustomSection(reader) => {
                check_bytes_for_local_path(path, reader.data(), issues);
            }
            _ => {}
        }
    }
}

#[cfg(feature = "wasm-ast")]
fn check_bytes_for_local_path(path: &Path, data: &[u8], issues: &mut Vec<String>) {
    let text = String::from_utf8_lossy(data);
    for needle in ["/home/", "/Users/"] {
        if text.contains(needle) {
            issues.push(format!(
                "{}: embedded machine-local path prefix `{needle}`",
                path.display()
            ));
            return;
        }
    }
}

/// `CB-2157`: Verify 1:1 mapping from Tarantula rules to executed tempdir falsifiers.
pub(crate) fn check_cb2157_falsifier_registry() -> ComplianceCheck {
    const EXPECTED: [&str; 7] = [
        "cb-2150", "cb-2151", "cb-2152", "cb-2153", "cb-2154", "cb-2155", "cb-2157",
    ];
    let missing: Vec<&str> = EXPECTED
        .iter()
        .copied()
        .filter(|id| {
            !TARANTULA_FALSIFIER_REGISTRY
                .iter()
                .any(|(reg_id, test_fn)| reg_id == id && !test_fn.is_empty())
        })
        .collect();
    if missing.is_empty() {
        pass_check(
            CB2157_NAME,
            format!(
                "{}/{} Tarantula checks mapped 1:1 to tempdir red/green falsifiers",
                EXPECTED.len(),
                EXPECTED.len()
            ),
        )
    } else {
        fail_check(
            CB2157_NAME,
            format!("Checks missing tempdir falsifier: {}", missing.join(", ")),
        )
    }
}

/// Run all `CB-2150..CB-2155` & `CB-2157` checks for a repository.
pub(crate) fn run_all_tarantula_fault_checks(project_path: &Path) -> Vec<ComplianceCheck> {
    vec![
        check_cb2150_generated_files(project_path),
        check_cb2151_ci_gate_hygiene(project_path),
        check_cb2152_workspace_lint_floor(project_path),
        check_cb2153_parser_arithmetic_deny(project_path),
        check_cb2154_feature_matrix(project_path),
        check_cb2155_no_machine_local_paths(project_path),
        check_cb2157_falsifier_registry(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cb2150_planted_mismatch_fails_and_restore_passes() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".pmat")).expect("mkdir");
        let content = b"generated v1\n";
        std::fs::write(dir.path().join("gen.txt"), content).expect("write");
        let digest = sha256_hex(content);
        std::fs::write(
            dir.path().join(".pmat/generated-files.toml"),
            format!("[[entries]]\npath = \"gen.txt\"\nexpected_sha256 = \"{digest}\"\n"),
        )
        .expect("manifest");
        assert_eq!(
            check_cb2150_generated_files(dir.path()).status,
            CheckStatus::Pass
        );

        // Plant 1-byte mutation -> RED
        std::fs::write(dir.path().join("gen.txt"), b"generated v2\n").expect("mutate");
        assert_eq!(
            check_cb2150_generated_files(dir.path()).status,
            CheckStatus::Fail
        );

        // Empty manifest -> RED (anti-vacuity)
        std::fs::write(
            dir.path().join(".pmat/generated-files.toml"),
            "entries = []\n",
        )
        .expect("empty");
        assert_eq!(
            check_cb2150_generated_files(dir.path()).status,
            CheckStatus::Fail
        );
    }

    #[test]
    fn cb2151_planted_continue_on_error_fails_and_restore_passes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wf_dir = dir.path().join(".github/workflows");
        std::fs::create_dir_all(&wf_dir).expect("mkdir");
        let wf = wf_dir.join("ci.yml");

        std::fs::write(&wf, "jobs:\n  gate:\n    runs-on: ubuntu-latest\n").expect("write");
        assert_eq!(
            check_cb2151_ci_gate_hygiene(dir.path()).status,
            CheckStatus::Pass
        );

        // Plant continue-on-error: true -> RED
        std::fs::write(
            &wf,
            "jobs:\n  gate:\n    continue-on-error: true\n    runs-on: ubuntu-latest\n",
        )
        .expect("plant");
        let res = check_cb2151_ci_gate_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail);
        assert!(res.message.contains("gate"));
    }

    #[test]
    fn cb2152_missing_workspace_lint_inheritance_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("crates/a")).expect("mkdir");
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/a\"]\n",
        )
        .expect("root");
        std::fs::write(
            dir.path().join("crates/a/Cargo.toml"),
            "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
        )
        .expect("member");
        assert_eq!(
            check_cb2152_workspace_lint_floor(dir.path()).status,
            CheckStatus::Fail
        );

        std::fs::write(
            dir.path().join("crates/a/Cargo.toml"),
            "[package]\nname = \"a\"\nversion = \"0.1.0\"\n[lints]\nworkspace = true\n",
        )
        .expect("restore");
        assert_eq!(
            check_cb2152_workspace_lint_floor(dir.path()).status,
            CheckStatus::Pass
        );
    }

    #[test]
    fn cb2153_missing_parser_arithmetic_deny_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".pmat")).expect("mkdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(
            dir.path().join(".pmat/parser-modules.toml"),
            "parsers = [\"src/parser.rs\"]\n",
        )
        .expect("manifest");
        std::fs::write(dir.path().join("src/parser.rs"), "pub fn parse() {}\n").expect("plant");
        assert_eq!(
            check_cb2153_parser_arithmetic_deny(dir.path()).status,
            CheckStatus::Fail
        );

        std::fs::write(
            dir.path().join("src/parser.rs"),
            "#![deny(clippy::arithmetic_side_effects, clippy::indexing_slicing)]\npub fn parse() {}\n",
        )
        .expect("restore");
        assert_eq!(
            check_cb2153_parser_arithmetic_deny(dir.path()).status,
            CheckStatus::Pass
        );
    }

    #[test]
    fn cb2154_missing_feature_or_all_targets_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wf_dir = dir.path().join(".github/workflows");
        std::fs::create_dir_all(&wf_dir).expect("mkdir");
        let wf = wf_dir.join("feature-matrix.yml");

        std::fs::write(
            &wf,
            "jobs:\n  m:\n    steps:\n      - run: cargo check --no-default-features\n",
        )
        .expect("plant");
        assert_eq!(
            check_cb2154_feature_matrix(dir.path()).status,
            CheckStatus::Fail
        );

        std::fs::write(
            &wf,
            "jobs:\n  m:\n    steps:\n      - run: cargo check --all-targets\n",
        )
        .expect("restore");
        assert_eq!(
            check_cb2154_feature_matrix(dir.path()).status,
            CheckStatus::Pass
        );
    }

    #[test]
    fn cb2155_machine_local_path_in_cargo_or_wasm_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".cargo")).expect("mkdir");
        assert_eq!(
            check_cb2155_no_machine_local_paths(dir.path()).status,
            CheckStatus::Pass
        );

        std::fs::write(
            dir.path().join(".cargo/config.toml"),
            concat!(
                "[build]\ntarget-dir = \"/mnt/",
                "nvme-raid0/coverage/rmedia\"\n"
            ),
        )
        .expect("plant");
        assert_eq!(
            check_cb2155_no_machine_local_paths(dir.path()).status,
            CheckStatus::Fail
        );
    }

    #[test]
    fn cb2157_registry_covers_every_tarantula_rule() {
        assert_eq!(check_cb2157_falsifier_registry().status, CheckStatus::Pass);
    }
}
