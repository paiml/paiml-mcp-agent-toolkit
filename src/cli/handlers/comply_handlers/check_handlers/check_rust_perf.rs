#![cfg_attr(coverage_nightly, coverage(off))]
//! Narrowed, foreign-repo-safe Rust optimization LAB checks (`CB-2160`, `CB-2162`; GH #2527).
//!
//! - `CB-2160`: Bin/cdylib root release-profile optimization hygiene (`Skip` for pure libraries)
//! - `CB-2162`: Actionable direct duplicate dependency majors & dual-TLS (`ring` + `aws-lc-rs`)

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const CB2160_NAME: &str = "CB-2160: Release Profile Optimization Hygiene";
const CB2162_NAME: &str = "CB-2162: Actionable Duplicate Majors & Dual-TLS Hygiene";

fn is_bin_or_cdylib_root(doc: &toml::Value, project_path: &Path) -> bool {
    if doc.get("bin").is_some() || project_path.join("src/main.rs").is_file() {
        return true;
    }
    doc.get("lib")
        .and_then(|l| l.get("crate-type"))
        .and_then(|ct| ct.as_array())
        .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some("cdylib")))
}

/// `CB-2160`: Verify release profile hygiene on bin/cdylib roots (`Skip` on pure libraries).
pub(crate) fn check_cb2160_release_profile(project_path: &Path) -> ComplianceCheck {
    let manifest_path = project_path.join("Cargo.toml");
    let Ok(raw) = std::fs::read_to_string(&manifest_path) else {
        return skip_check(CB2160_NAME, "No Cargo.toml present");
    };
    let Ok(doc) = toml::from_str::<toml::Value>(&raw) else {
        return ComplianceCheck {
            name: CB2160_NAME.to_string(),
            status: CheckStatus::Fail,
            message: "Invalid Cargo.toml".to_string(),
            severity: Severity::Error,
        };
    };
    if !is_bin_or_cdylib_root(&doc, project_path) {
        return skip_check(
            CB2160_NAME,
            "Pure library crate (Cargo ignores [profile.*] for non-root libraries)",
        );
    }
    let issues = inspect_release_profile_issues(&doc);
    if issues.is_empty() {
        ComplianceCheck {
            name: CB2160_NAME.to_string(),
            status: CheckStatus::Pass,
            message: "[profile.release] has no unambiguous optimization anti-patterns".to_string(),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: CB2160_NAME.to_string(),
            status: CheckStatus::Fail,
            message: issues.join("; "),
            severity: Severity::Error,
        }
    }
}

fn inspect_release_profile_issues(doc: &toml::Value) -> Vec<String> {
    let mut issues = Vec::new();
    let Some(rel) = doc.get("profile").and_then(|p| p.get("release")) else {
        return issues;
    };
    if rel.get("opt-level").and_then(|v| v.as_integer()) == Some(0) {
        issues.push("[profile.release] sets opt-level = 0".to_string());
    }
    if rel.get("debug").and_then(|v| v.as_bool()) == Some(true) && rel.get("strip").is_none() {
        issues.push("[profile.release] enables debug = true without strip".to_string());
    }
    issues
}

/// `CB-2162`: Detect actionable dual-TLS (`ring` + `aws-lc-rs`) or direct duplicate majors in `Cargo.lock`.
pub(crate) fn check_cb2162_duplicate_majors(project_path: &Path) -> ComplianceCheck {
    let lock_path = project_path.join("Cargo.lock");
    if !lock_path.is_file() {
        return skip_check(CB2162_NAME, "No Cargo.lock present");
    }
    let Ok(raw) = std::fs::read_to_string(&lock_path) else {
        return ComplianceCheck {
            name: CB2162_NAME.to_string(),
            status: CheckStatus::Fail,
            message: "Unreadable Cargo.lock".to_string(),
            severity: Severity::Error,
        };
    };
    let Ok(doc) = toml::from_str::<toml::Value>(&raw) else {
        return ComplianceCheck {
            name: CB2162_NAME.to_string(),
            status: CheckStatus::Fail,
            message: "Invalid Cargo.lock TOML".to_string(),
            severity: Severity::Error,
        };
    };
    let issues = inspect_lockfile_hygiene(&doc);
    if issues.is_empty() {
        ComplianceCheck {
            name: CB2162_NAME.to_string(),
            status: CheckStatus::Pass,
            message: "No dual-TLS (ring + aws-lc-rs) or triple-major bloat detected".to_string(),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: CB2162_NAME.to_string(),
            status: CheckStatus::Warn,
            message: issues.join("; "),
            severity: Severity::Warning,
        }
    }
}

fn semver_compat_bucket(ver: &str) -> String {
    let mut parts = ver.split('.');
    let major = parts.next().unwrap_or("0");
    let minor = parts.next().unwrap_or("0");
    if major == "0" {
        format!("0.{minor}")
    } else {
        major.to_string()
    }
}

fn inspect_lockfile_hygiene(doc: &toml::Value) -> Vec<String> {
    let mut by_name: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if let Some(pkgs) = doc.get("package").and_then(|p| p.as_array()) {
        for pkg in pkgs {
            let Some(name) = pkg.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(ver) = pkg.get("version").and_then(|v| v.as_str()) else {
                continue;
            };
            by_name
                .entry(name.to_string())
                .or_default()
                .insert(semver_compat_bucket(ver));
        }
    }
    let mut issues = Vec::new();
    if by_name.contains_key("ring") && by_name.contains_key("aws-lc-rs") {
        issues.push("Dual TLS crypto backends in Cargo.lock: both `ring` and `aws-lc-rs`".into());
    }
    for (name, buckets) in &by_name {
        if name.starts_with("windows") {
            continue;
        }
        if buckets.len() >= 3 {
            let vers: Vec<&str> = buckets.iter().map(String::as_str).collect();
            issues.push(format!(
                "{name} has {} incompatible majors ({})",
                buckets.len(),
                vers.join(", ")
            ));
        }
    }
    issues
}

/// Run `CB-2160` and `CB-2162` checks.
pub(crate) fn run_all_rust_perf_checks(project_path: &Path) -> Vec<ComplianceCheck> {
    vec![
        check_cb2160_release_profile(project_path),
        check_cb2162_duplicate_majors(project_path),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cb2160_skips_pure_library_and_fails_bin_with_opt_level_zero() {
        let lib_dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            lib_dir.path().join("Cargo.toml"),
            "[package]\nname = \"purelib\"\nversion = \"0.1.0\"\n[profile.release]\nopt-level = 0\n",
        )
        .expect("write");
        assert_eq!(
            check_cb2160_release_profile(lib_dir.path()).status,
            CheckStatus::Skip
        );

        let bin_dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(bin_dir.path().join("src")).expect("mkdir");
        std::fs::write(bin_dir.path().join("src/main.rs"), "fn main() {}\n").expect("main");
        std::fs::write(
            bin_dir.path().join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[profile.release]\nopt-level = 0\n",
        )
        .expect("plant");
        assert_eq!(
            check_cb2160_release_profile(bin_dir.path()).status,
            CheckStatus::Fail
        );

        std::fs::write(
            bin_dir.path().join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[profile.release]\nopt-level = 3\nlto = \"thin\"\n",
        )
        .expect("restore");
        assert_eq!(
            check_cb2160_release_profile(bin_dir.path()).status,
            CheckStatus::Pass
        );
    }

    #[test]
    fn cb2162_detects_dual_tls_and_ignores_windows_sys() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("Cargo.lock"),
            "[[package]]\nname = \"windows-sys\"\nversion = \"0.48.0\"\n\
             [[package]]\nname = \"windows-sys\"\nversion = \"0.52.0\"\n\
             [[package]]\nname = \"windows-sys\"\nversion = \"0.59.0\"\n",
        )
        .expect("windows-only");
        assert_eq!(
            check_cb2162_duplicate_majors(dir.path()).status,
            CheckStatus::Pass
        );

        std::fs::write(
            dir.path().join("Cargo.lock"),
            "[[package]]\nname = \"ring\"\nversion = \"0.17.8\"\n\
             [[package]]\nname = \"aws-lc-rs\"\nversion = \"1.12.0\"\n",
        )
        .expect("dual-tls");
        let res = check_cb2162_duplicate_majors(dir.path());
        assert_eq!(res.status, CheckStatus::Warn);
        assert!(res.message.contains("ring"));
    }
}
