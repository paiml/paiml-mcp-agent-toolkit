#![cfg_attr(coverage_nightly, coverage(off))]
//! Extended Lean 4 Compliance Checks (CB-1054 to CB-1059) and `--verify-lean`.
//!
//! - CB-1054: `autoImplicit = false` and `relaxedAutoImplicit = false` required in `[leanOptions]`
//! - CB-1055: `lean-toolchain` version pin and `lake-manifest.json` lockfile present
//! - CB-1056: Reservoir metadata (`license`, `description`, `keywords`, `homepage`) on standalone Lean repos or `[lean] reservoir = true`
//! - CB-1057: `.lake` build cache ignored in `.gitignore` on standalone Lean repos
//! - CB-1058: Custom `axiom` declarations accounted for in `Axioms.lean` (standalone repos or when `Axioms.lean` exists)
//! - CB-1059: Blanket `import Mathlib` flagged in favor of targeted `import Mathlib.<Module>`
//! - `--verify-lean`: runs `lake build` per discovered package with a fail-fast Mathlib cache guard

use super::lean_best_practices::walkdir_lean_files;
use super::types::*;
use crate::services::lean_text::strip_lean_comments_and_strings;
use crate::services::lean_workspace::{LeanPackage, LeanWorkspace};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

/// CB-1054: Require `autoImplicit = false` and `relaxedAutoImplicit = false`
/// on every discovered Lean package (both root and embedded sub-packages).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1054_auto_implicit(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    let mut violations = Vec::new();
    for pkg in &ws.packages {
        let file = pkg.manifest_path.display().to_string();
        if pkg.lean_options.auto_implicit != Some(false) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1054".to_string(),
                file: file.clone(),
                line: 1,
                description: "Missing or enabled `autoImplicit` in [leanOptions] (set `autoImplicit = false`)".to_string(),
                severity: Severity::Error,
            });
        }
        if pkg.lean_options.relaxed_auto_implicit != Some(false) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1054".to_string(),
                file,
                line: 1,
                description: "Missing or enabled `relaxedAutoImplicit` in [leanOptions] (set `relaxedAutoImplicit = false`)".to_string(),
                severity: Severity::Error,
            });
        }
    }
    violations
}

/// CB-1055: Require pinned `lean-toolchain` and `lake-manifest.json` per Lean package.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1055_toolchain_and_manifest(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    let mut violations = Vec::new();
    for pkg in &ws.packages {
        let file = pkg.manifest_path.display().to_string();
        if pkg.toolchain.is_none() {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1055".to_string(),
                file: file.clone(),
                line: 1,
                description: "Missing or empty `lean-toolchain` version pin".to_string(),
                severity: Severity::Warning,
            });
        }
        if !pkg.has_lake_manifest {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1055".to_string(),
                file,
                line: 1,
                description: "Missing `lake-manifest.json` dependency lockfile".to_string(),
                severity: Severity::Warning,
            });
        }
    }
    violations
}

fn has_lean_reservoir_opt_in(project_path: &Path) -> bool {
    let Ok(content) = fs::read_to_string(project_path.join(".pmat.toml")) else {
        return false;
    };
    let Ok(val) = toml::from_str::<toml::Value>(&content) else {
        return false;
    };
    val.get("lean")
        .and_then(|l| l.get("reservoir"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(false)
}

fn check_pkg_reservoir_fields(pkg: &LeanPackage, out: &mut Vec<CbPatternViolation>) {
    if !pkg.is_toml {
        return;
    }
    let file = pkg.manifest_path.display().to_string();
    let missing = [
        (pkg.reservoir.license.is_none(), "license"),
        (pkg.reservoir.description.is_none(), "description"),
        (pkg.reservoir.keywords.is_empty(), "keywords"),
        (pkg.reservoir.homepage.is_none(), "homepage"),
    ];
    for (is_missing, field) in missing {
        if is_missing {
            out.push(CbPatternViolation {
                pattern_id: "CB-1056".to_string(),
                file: file.clone(),
                line: 1,
                description: format!("Missing Reservoir metadata field `{field}` in lakefile.toml"),
                severity: Severity::Warning,
            });
        }
    }
}

/// CB-1056: Require Reservoir metadata on standalone root Lean repos or when
/// `[lean] reservoir = true` is configured in `.pmat.toml`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1056_reservoir_metadata(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    let opt_in = has_lean_reservoir_opt_in(project_path);
    let mut violations = Vec::new();
    for pkg in &ws.packages {
        if pkg.is_root || opt_in {
            check_pkg_reservoir_fields(pkg, &mut violations);
        }
    }
    violations
}

/// CB-1057: Ensure `.lake` build artifacts are ignored in `.gitignore` on standalone Lean repos.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1057_lake_build_hygiene(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    if !ws.is_standalone_lean_repo() {
        return Vec::new();
    }
    let gitignore_path = project_path.join(".gitignore");
    let ignores_lake = fs::read_to_string(&gitignore_path)
        .ok()
        .is_some_and(|content| {
            content.lines().any(|line| {
                let t = line.trim();
                !t.is_empty() && !t.starts_with('#') && t.contains(".lake")
            })
        });
    if ignores_lake {
        return Vec::new();
    }
    vec![CbPatternViolation {
        pattern_id: "CB-1057".to_string(),
        file: gitignore_path.display().to_string(),
        line: 1,
        description: "Standalone Lean repo `.gitignore` does not ignore `.lake` build directory"
            .to_string(),
        severity: Severity::Warning,
    }]
}

fn extract_axiom_name(trimmed: &str) -> Option<String> {
    let mut rest = trimmed;
    while rest.starts_with("@[") {
        let close = rest.find(']')?;
        rest = rest[close + 1..].trim_start();
    }
    for prefix in ["private ", "protected ", "scoped ", "local "] {
        if let Some(after) = rest.strip_prefix(prefix) {
            rest = after.trim_start();
        }
    }
    let after = rest.strip_prefix("axiom ")?;
    let name = after
        .split(|c: char| c.is_whitespace() || matches!(c, ':' | '(' | '{' | '['))
        .next()
        .unwrap_or("");
    (!name.is_empty()).then(|| name.to_string())
}

fn collect_declared_axioms(content: &str) -> Vec<(usize, String)> {
    let mut depth = 0i32;
    let mut out = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let stripped = strip_lean_comments_and_strings(line, &mut depth);
        if let Some(name) = extract_axiom_name(stripped.trim()) {
            out.push((idx + 1, name));
        }
    }
    out
}

fn check_file_axioms(
    path: &Path,
    documented_words: &BTreeSet<&str>,
    out: &mut Vec<CbPatternViolation>,
) {
    let Ok(content) = fs::read_to_string(path) else {
        return;
    };
    for (line, name) in collect_declared_axioms(&content) {
        if !documented_words.contains(name.as_str()) {
            out.push(CbPatternViolation {
                pattern_id: "CB-1058".to_string(),
                file: path.display().to_string(),
                line,
                description: format!("Custom axiom `{name}` is not accounted for in `Axioms.lean`"),
                severity: Severity::Warning,
            });
        }
    }
}

/// CB-1058: Verify custom `axiom` declarations are accounted for in `Axioms.lean`
/// (scoped to standalone root Lean repos or repos that have an `Axioms.lean` manifest).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1058_axioms_bijection(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    let files = walkdir_lean_files(project_path);
    let axioms_file = files
        .iter()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some("Axioms.lean"));

    if !ws.is_standalone_lean_repo() && axioms_file.is_none() {
        return Vec::new();
    }

    let documented_text = axioms_file
        .and_then(|p| fs::read_to_string(p).ok())
        .unwrap_or_default();
    let documented_words: BTreeSet<&str> = documented_text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.')
        .filter(|w| !w.is_empty())
        .collect();

    let mut violations = Vec::new();
    for path in &files {
        if Some(path) != axioms_file {
            check_file_axioms(path, &documented_words, &mut violations);
        }
    }
    violations
}

/// CB-1059: Flag blanket `import Mathlib` statements (prefer targeted `import Mathlib.<Module>`).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1059_proof_imports_and_hygiene(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for path in walkdir_lean_files(project_path) {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let mut depth = 0i32;
        for (idx, line) in content.lines().enumerate() {
            let stripped = strip_lean_comments_and_strings(line, &mut depth);
            if stripped.trim() == "import Mathlib" {
                violations.push(CbPatternViolation {
                    pattern_id: "CB-1059".to_string(),
                    file: path.display().to_string(),
                    line: idx + 1,
                    description:
                        "Blanket `import Mathlib` slows elaboration; use targeted `import Mathlib.<Module>`"
                            .to_string(),
                    severity: Severity::Warning,
                });
            }
        }
    }
    violations
}

fn entry_has_olean(entry: &fs::DirEntry, depth: usize, max_depth: usize) -> bool {
    let Ok(ft) = entry.file_type() else {
        return false;
    };
    let path = entry.path();
    if ft.is_file() {
        return path.extension().and_then(|e| e.to_str()) == Some("olean");
    }
    ft.is_dir() && dir_has_olean_file(&path, depth + 1, max_depth)
}

fn dir_has_olean_file(dir: &Path, depth: usize, max_depth: usize) -> bool {
    if depth > max_depth || !dir.is_dir() {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries
        .flatten()
        .any(|entry| entry_has_olean(&entry, depth, max_depth))
}

/// Fail-fast Mathlib cache guard for `--verify-lean`.
///
/// Returns `Some(error_message)` if the package depends on Mathlib and no
/// pre-built `.olean` cache exists under `.lake/packages/mathlib/.lake/build`.
#[must_use]
pub fn check_mathlib_cache_guard(pkg: &LeanPackage) -> Option<String> {
    let uses_mathlib = pkg.lake_manifest_has_mathlib
        || pkg
            .requires
            .iter()
            .any(|r| r.eq_ignore_ascii_case("mathlib"));
    if !uses_mathlib {
        return None;
    }
    let cache_dir = pkg.dir.join(".lake/packages/mathlib/.lake/build");
    if dir_has_olean_file(&cache_dir, 0, 4) {
        return None;
    }
    let label = pkg.name.as_deref().unwrap_or("lean-package");
    Some(format!(
        "Mathlib cache missing for `{label}` (no .olean in {}); run `lake exe cache get` before `--verify-lean`",
        cache_dir.display()
    ))
}

/// Execute `lake build` per discovered Lean package when `--verify-lean` is passed,
/// guarded by [`check_mathlib_cache_guard`] so missing Mathlib caches fail fast.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn verify_lean_workspace(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    let mut violations = Vec::new();
    for pkg in &ws.packages {
        let file = pkg.manifest_path.display().to_string();
        if let Some(msg) = check_mathlib_cache_guard(pkg) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1059".to_string(),
                file,
                line: 1,
                description: msg,
                severity: Severity::Error,
            });
            continue;
        }
        match Command::new("lake")
            .arg("build")
            .current_dir(&pkg.dir)
            .output()
        {
            Ok(out) if out.status.success() => {}
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let stdout = String::from_utf8_lossy(&out.stdout);
                let detail = if !stderr.trim().is_empty() {
                    stderr.trim()
                } else {
                    stdout.trim()
                };
                let snippet: String = detail.chars().take(200).collect();
                violations.push(CbPatternViolation {
                    pattern_id: "CB-1059".to_string(),
                    file,
                    line: 1,
                    description: format!("`lake build` failed: {snippet}"),
                    severity: Severity::Error,
                });
            }
            Err(e) => {
                violations.push(CbPatternViolation {
                    pattern_id: "CB-1059".to_string(),
                    file,
                    line: 1,
                    description: format!("Failed to invoke `lake build`: {e}"),
                    severity: Severity::Error,
                });
            }
        }
    }
    violations
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn f_lean_05_cb1054_flags_missing_or_true_auto_implicit_and_passes_false() {
        let bad = TempDir::new().expect("tempdir");
        fs::write(
            bad.path().join("lakefile.toml"),
            "name = \"bad\"\n[leanOptions]\nautoImplicit = true\n",
        )
        .expect("write");
        let v = detect_cb1054_auto_implicit(bad.path());
        assert_eq!(
            v.len(),
            2,
            "must flag both autoImplicit and relaxedAutoImplicit: {v:?}"
        );
        assert!(v.iter().all(|x| x.pattern_id == "CB-1054"));

        let good = TempDir::new().expect("tempdir");
        fs::write(
            good.path().join("lakefile.toml"),
            "name = \"good\"\n[leanOptions]\nautoImplicit = false\nrelaxedAutoImplicit = false\n",
        )
        .expect("write");
        assert!(detect_cb1054_auto_implicit(good.path()).is_empty());
    }

    #[test]
    fn f_lean_06_cb1055_toolchain_and_manifest_pinning() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("lakefile.toml"), "name = \"pin\"\n").expect("write");
        assert_eq!(detect_cb1055_toolchain_and_manifest(dir.path()).len(), 2);

        fs::write(
            dir.path().join("lean-toolchain"),
            "leanprover/lean4:v4.16.0\n",
        )
        .expect("tc");
        fs::write(dir.path().join("lake-manifest.json"), "{}\n").expect("manifest");
        assert!(detect_cb1055_toolchain_and_manifest(dir.path()).is_empty());
    }

    #[test]
    fn f_lean_07_cb1056_reservoir_metadata_scoped_to_root_or_opt_in() {
        let embedded = TempDir::new().expect("tempdir");
        fs::create_dir_all(embedded.path().join("contracts/lean")).expect("mkdir");
        fs::write(
            embedded.path().join("contracts/lean/lakefile.toml"),
            "name = \"sub\"\n",
        )
        .expect("write");
        assert!(
            detect_cb1056_reservoir_metadata(embedded.path()).is_empty(),
            "embedded sub-package must not require Reservoir metadata without opt-in"
        );

        let root = TempDir::new().expect("tempdir");
        fs::write(root.path().join("lakefile.toml"), "name = \"standalone\"\n").expect("write");
        assert_eq!(detect_cb1056_reservoir_metadata(root.path()).len(), 4);
    }

    #[test]
    fn f_lean_08_cb1057_lake_gitignore_hygiene() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("lakefile.toml"), "name = \"solo\"\n").expect("write");
        assert_eq!(detect_cb1057_lake_build_hygiene(dir.path()).len(), 1);

        fs::write(dir.path().join(".gitignore"), ".lake/\n").expect("gi");
        assert!(detect_cb1057_lake_build_hygiene(dir.path()).is_empty());
    }

    #[test]
    fn f_lean_09_cb1058_axioms_bijection_checks_axioms_lean() {
        let dir = TempDir::new().expect("tempdir");
        fs::create_dir_all(dir.path().join("Core")).expect("mkdir");
        fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"ax\"\n[[lean_lib]]\nname = \"Core\"\n",
        )
        .expect("write");
        fs::write(
            dir.path().join("Core/Extra.lean"),
            "axiom myCustomAxiom : Prop\n",
        )
        .expect("write");
        assert_eq!(detect_cb1058_axioms_bijection(dir.path()).len(), 1);

        fs::write(
            dir.path().join("Core/Axioms.lean"),
            "-- Documented axioms: myCustomAxiom\n",
        )
        .expect("write");
        assert!(detect_cb1058_axioms_bijection(dir.path()).is_empty());
    }

    #[test]
    fn f_lean_10_cb1059_blanket_mathlib_import_flagged() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("lakefile.toml"), "name = \"imp\"\n").expect("write");
        fs::write(
            dir.path().join("Bad.lean"),
            "import Mathlib\nimport Mathlib.Data.Nat.Basic\n",
        )
        .expect("write");
        let v = detect_cb1059_proof_imports_and_hygiene(dir.path());
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].line, 1);
    }

    #[test]
    fn f_lean_11_verify_lean_mathlib_cache_guard_fails_fast() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"ml\"\n[[require]]\nname = \"mathlib\"\n",
        )
        .expect("write");
        fs::write(
            dir.path().join("lake-manifest.json"),
            r#"{"packages":[{"name":"mathlib"}]}"#,
        )
        .expect("write");

        let v = verify_lean_workspace(dir.path());
        assert_eq!(v.len(), 1);
        assert!(
            v[0].description.contains("lake exe cache get"),
            "must fail fast with actionable cache message, got: {}",
            v[0].description
        );

        let cache = dir.path().join(".lake/packages/mathlib/.lake/build/lib");
        fs::create_dir_all(&cache).expect("mkdir");
        fs::write(cache.join("Mathlib.olean"), b"stub").expect("olean");
        let ws = LeanWorkspace::discover(dir.path());
        assert!(check_mathlib_cache_guard(&ws.packages[0]).is_none());
    }
}
