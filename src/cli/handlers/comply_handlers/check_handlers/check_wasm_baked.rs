#![cfg_attr(coverage_nightly, coverage(off))]
//! WASM binary quality & baked-simulation compliance checks (`CB-2146..CB-2149`).
//!
//! Tracking issue: `paiml/paiml-mcp-agent-toolkit#2429`.
//!
//! - `CB-2146`: WASM Binary Size & Section Budget Accounting
//! - `CB-2147`: WASM Baked-Simulation Determinism
//! - `CB-2148`: WASM Baked-Simulation Manifest & SHA-256 Integrity
//! - `CB-2149`: WASM Proposal & Profile Policy Compliance

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const CB2146_NAME: &str = "CB-2146: WASM Binary Size & Section Budget Accounting";
const CB2147_NAME: &str = "CB-2147: WASM Baked-Simulation Determinism";
const CB2148_NAME: &str = "CB-2148: WASM Baked-Simulation Manifest & SHA-256 Integrity";
const CB2149_NAME: &str = "CB-2149: WASM Proposal & Profile Policy Compliance";

fn is_ignored_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "node_modules" | ".pmat" | ".cargo" | "dist-cache"
    )
}

fn discover_wasm_files(project_path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in WalkDir::new(project_path)
        .max_depth(6)
        .into_iter()
        .filter_entry(|e| {
            !e.file_type().is_dir()
                || e.depth() == 0
                || e.file_name().to_str().is_none_or(|n| !is_ignored_dir(n))
        })
        .flatten()
    {
        if entry.file_type().is_file()
            && entry
                .path()
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("wasm"))
        {
            files.push(entry.into_path());
        }
    }
    files.sort();
    files
}

fn find_manifest_for_wasm(wasm_path: &Path) -> Option<PathBuf> {
    let stem = wasm_path.file_stem()?.to_str()?;
    let parent = wasm_path.parent()?;
    let per_file = parent.join(format!("{stem}.manifest.json"));
    if per_file.is_file() {
        return Some(per_file);
    }
    let dir_manifest = parent.join("wasm-manifest.json");
    if dir_manifest.is_file() {
        return Some(dir_manifest);
    }
    None
}

#[cfg(feature = "wasm-ast")]
fn check_cb2146_budgets(wasm_files: &[PathBuf]) -> ComplianceCheck {
    use crate::services::wasm::budgets::{
        analyze_wasm_budgets_with_profile, HostImportPolicy, WasmProfile,
    };

    let mut total_raw = 0usize;
    let mut total_gzip = 0usize;
    let mut errors = Vec::new();

    for path in wasm_files {
        let Ok(bytes) = std::fs::read(path) else {
            errors.push(format!("{}: unreadable", path.display()));
            continue;
        };
        match analyze_wasm_budgets_with_profile(
            &bytes,
            WasmProfile::Generic,
            &HostImportPolicy::default(),
            5,
        ) {
            Ok(report) => {
                total_raw += report.sections.total_bytes;
                total_gzip += report.sections.gzip_bytes;
            }
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }

    if errors.is_empty() {
        ComplianceCheck {
            name: CB2146_NAME.to_string(),
            status: CheckStatus::Pass,
            message: format!(
                "{} .wasm artifact(s) accounted ({} bytes raw, {} bytes gzip)",
                wasm_files.len(),
                total_raw,
                total_gzip
            ),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: CB2146_NAME.to_string(),
            status: CheckStatus::Fail,
            message: format!("Invalid .wasm artifact(s): {}", errors.join("; ")),
            severity: Severity::Error,
        }
    }
}

#[cfg(feature = "wasm-ast")]
fn check_cb2147_determinism(wasm_files: &[PathBuf]) -> ComplianceCheck {
    use crate::services::wasm::determinism::{analyze_determinism, WasmDeterminismVerdict};

    let mut nondet = Vec::new();
    for path in wasm_files {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if let Ok(report) = analyze_determinism(&bytes) {
            if report.verdict == WasmDeterminismVerdict::Nondeterministic {
                nondet.push(format!(
                    "{} ({} finding(s))",
                    path.file_name().and_then(|n| n.to_str()).unwrap_or("wasm"),
                    report.findings.len()
                ));
            }
        }
    }

    if nondet.is_empty() {
        ComplianceCheck {
            name: CB2147_NAME.to_string(),
            status: CheckStatus::Pass,
            message: format!(
                "All {} .wasm artifact(s) passed static determinism analysis",
                wasm_files.len()
            ),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: CB2147_NAME.to_string(),
            status: CheckStatus::Warn,
            message: format!("Nondeterministic imports/opcodes in: {}", nondet.join(", ")),
            severity: Severity::Warning,
        }
    }
}

#[cfg(feature = "wasm-ast")]
fn verify_single_manifest(wasm_path: &Path, manifest: &Path) -> Option<String> {
    use crate::services::wasm::determinism::verify_baked_sim_manifest;

    let Ok(bytes) = std::fs::read(wasm_path) else {
        return Some(format!("{}: unreadable", wasm_path.display()));
    };
    match verify_baked_sim_manifest(manifest, &bytes) {
        Ok(v) if v.passed => None,
        Ok(v) => Some(format!("{}: {}", wasm_path.display(), v.issues.join("; "))),
        Err(e) => Some(format!("{}: {e}", manifest.display())),
    }
}

#[cfg(feature = "wasm-ast")]
fn check_cb2148_manifests(wasm_files: &[PathBuf]) -> ComplianceCheck {
    let mut checked = 0usize;
    let mut failures = Vec::new();

    for path in wasm_files {
        if let Some(manifest) = find_manifest_for_wasm(path) {
            checked += 1;
            if let Some(err) = verify_single_manifest(path, &manifest) {
                failures.push(err);
            }
        }
    }

    if checked == 0 {
        return skip_check(CB2148_NAME, "No baked-simulation manifests found");
    }
    if failures.is_empty() {
        ComplianceCheck {
            name: CB2148_NAME.to_string(),
            status: CheckStatus::Pass,
            message: format!("{checked} baked-simulation manifest(s) verified (SHA-256 + seed)"),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: CB2148_NAME.to_string(),
            status: CheckStatus::Fail,
            message: format!("Manifest verification failed: {}", failures.join("; ")),
            severity: Severity::Error,
        }
    }
}

#[cfg(feature = "wasm-ast")]
fn check_cb2149_proposals(wasm_files: &[PathBuf]) -> ComplianceCheck {
    use crate::services::wasm::budgets::{
        analyze_wasm_budgets_with_profile, HostImportPolicy, WasmProfile,
    };

    let mut flagged = Vec::new();
    for path in wasm_files {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if let Ok(report) = analyze_wasm_budgets_with_profile(
            &bytes,
            WasmProfile::Generic,
            &HostImportPolicy::default(),
            3,
        ) {
            if report.sections.dwarf_bytes > 0 {
                flagged.push(format!(
                    "{}: unstripped DWARF ({} bytes)",
                    path.file_name().and_then(|n| n.to_str()).unwrap_or("wasm"),
                    report.sections.dwarf_bytes
                ));
            }
        }
    }

    if flagged.is_empty() {
        ComplianceCheck {
            name: CB2149_NAME.to_string(),
            status: CheckStatus::Pass,
            message: format!(
                "All {} .wasm artifact(s) clean of unstripped DWARF bloat",
                wasm_files.len()
            ),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: CB2149_NAME.to_string(),
            status: CheckStatus::Warn,
            message: flagged.join("; "),
            severity: Severity::Warning,
        }
    }
}

/// Run all `CB-2146..CB-2149` checks for a repository.
pub(crate) fn run_all_wasm_baked_checks(project_path: &Path) -> Vec<ComplianceCheck> {
    let wasm_files = discover_wasm_files(project_path);
    if wasm_files.is_empty() {
        return vec![
            skip_check(CB2146_NAME, "No .wasm artifacts found in repository"),
            skip_check(CB2147_NAME, "No .wasm artifacts found in repository"),
            skip_check(CB2148_NAME, "No .wasm artifacts found in repository"),
            skip_check(CB2149_NAME, "No .wasm artifacts found in repository"),
        ];
    }

    #[cfg(feature = "wasm-ast")]
    {
        vec![
            check_cb2146_budgets(&wasm_files),
            check_cb2147_determinism(&wasm_files),
            check_cb2148_manifests(&wasm_files),
            check_cb2149_proposals(&wasm_files),
        ]
    }
    #[cfg(not(feature = "wasm-ast"))]
    {
        vec![
            skip_check(CB2146_NAME, "wasm-ast feature not compiled in"),
            skip_check(CB2147_NAME, "wasm-ast feature not compiled in"),
            skip_check(CB2148_NAME, "wasm-ast feature not compiled in"),
            skip_check(CB2149_NAME, "wasm-ast feature not compiled in"),
        ]
    }
}

#[cfg(all(test, feature = "wasm-ast"))]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn minimal_valid_wasm() -> Vec<u8> {
        vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]
    }

    #[test]
    fn skips_cleanly_when_no_wasm_files_present() {
        let dir = tempfile::tempdir().expect("tempdir");
        let checks = run_all_wasm_baked_checks(dir.path());
        assert_eq!(checks.len(), 4);
        assert!(checks.iter().all(|c| c.status == CheckStatus::Skip));
    }

    #[test]
    fn passes_valid_wasm_and_matching_manifest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wasm = minimal_valid_wasm();
        let wasm_path = dir.path().join("sim.wasm");
        std::fs::write(&wasm_path, &wasm).expect("write wasm");

        let digest: String = Sha256::digest(&wasm)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let manifest = format!(r#"{{"wasm_sha256":"{digest}","seed":7}}"#);
        std::fs::write(dir.path().join("sim.manifest.json"), manifest).expect("write manifest");

        let checks = run_all_wasm_baked_checks(dir.path());
        assert_eq!(checks[0].status, CheckStatus::Pass);
        assert_eq!(checks[1].status, CheckStatus::Pass);
        assert_eq!(checks[2].status, CheckStatus::Pass);
        assert_eq!(checks[3].status, CheckStatus::Pass);
    }

    #[test]
    fn fails_on_manifest_sha256_mismatch() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wasm = minimal_valid_wasm();
        std::fs::write(dir.path().join("sim.wasm"), &wasm).expect("write wasm");
        std::fs::write(
            dir.path().join("sim.manifest.json"),
            r#"{"wasm_sha256":"deadbeef","seed":7}"#,
        )
        .expect("write manifest");

        let checks = run_all_wasm_baked_checks(dir.path());
        assert_eq!(checks[2].status, CheckStatus::Fail);
    }
}
