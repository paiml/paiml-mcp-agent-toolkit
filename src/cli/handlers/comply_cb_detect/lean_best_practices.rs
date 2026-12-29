#![cfg_attr(coverage_nightly, coverage(off))]
//! CB-1050 Series: Lean 4 Best Practices Detection
//!
//! Proof quality checks for `pmat comply check` on Lean 4 projects.
//!
//! CB-1050: Sorry count (incomplete proofs)
//! CB-1051: Axiom usage (non-standard axioms weaken trust)
//! CB-1052: Theorem coverage (ratio of theorems to sorry)
//! CB-1053: Missing doc comments on public theorems

use super::types::*;
use crate::services::lean_text::{contains_sorry_word, strip_lean_block_comments};
use std::fs;
use std::path::{Path, PathBuf};

/// Directories to skip when walking for Lean files.
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".claude",
    "node_modules",
    "target",
    ".pmat",
    "build",
    ".lake",
    "lake-packages",
];

/// Walk directory recursively for `.lean` files, skipping common non-source dirs.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn walkdir_lean_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = source_files(dir, SKIP_DIRS, &["lean"]);
    files.retain(|file| file.file_name().is_none_or(|name| name != "lakefile.lean"));
    files
}

/// CB-1050: Detect sorry usage (incomplete proofs).
/// Sorry is Lean's escape hatch for unfinished proofs — it should be zero in production.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1050_sorry_usage(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for (file, content) in lean_sources(project_path) {
        let incomplete = lean_code_lines(&content).filter(|(_, code)| contains_sorry_word(code));
        violations.extend(incomplete.map(|(i, _)| CbPatternViolation {
            pattern_id: "CB-1050".to_string(),
            file: file.clone(),
            line: i + 1,
            description: "Incomplete proof: sorry used".to_string(),
            severity: Severity::Error,
        }));
    }
    violations
}

/// Path and text of each Lean file that can be read.
fn lean_sources(project_path: &Path) -> impl Iterator<Item = (String, String)> {
    walkdir_lean_files(project_path)
        .into_iter()
        .filter_map(|path| {
            let content = fs::read_to_string(&path).ok()?;
            Some((path.display().to_string(), content))
        })
}

/// The lines outside comments: their index, and their text without block comments.
fn lean_code_lines(content: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    let mut depth = 0i32;
    content.lines().enumerate().filter_map(move |(i, line)| {
        let trimmed = line.trim();
        if trimmed.starts_with("--") {
            return None;
        }
        let code = strip_lean_block_comments(trimmed, &mut depth);
        (depth <= 0).then_some((i, code))
    })
}

fn states_a_theorem(code: &str) -> bool {
    let code = code.trim_start();
    code.starts_with("theorem ") || code.starts_with("lemma ")
}

/// CB-1051: Detect non-standard axiom usage.
/// Custom axioms weaken the trust base — flag any `axiom` declaration.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1051_axiom_usage(project_path: &Path) -> Vec<CbPatternViolation> {
    let files = walkdir_lean_files(project_path);
    let mut violations = Vec::new();

    for file_path in &files {
        let content = match fs::read_to_string(file_path) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let file = file_path.display().to_string();

        for (i, line) in content.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("axiom ") {
                violations.push(CbPatternViolation {
                    pattern_id: "CB-1051".to_string(),
                    file: file.clone(),
                    line: i + 1,
                    description: "Custom axiom declaration weakens trust base".to_string(),
                    severity: Severity::Warning,
                });
            }
        }
    }

    violations
}

/// CB-1052: Theorem coverage check.
/// Warns if sorry/theorem ratio exceeds 20% (more than 1 in 5 theorems incomplete).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1052_theorem_coverage(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut total_theorems = 0usize;
    let mut total_sorrys = 0usize;

    for (_, content) in lean_sources(project_path) {
        for (_, code) in lean_code_lines(&content) {
            total_theorems += usize::from(states_a_theorem(&code));
            total_sorrys += usize::from(contains_sorry_word(&code));
        }
    }

    if total_theorems == 0 {
        return Vec::new();
    }

    let ratio = total_sorrys as f64 / total_theorems as f64;
    if ratio > 0.2 {
        vec![CbPatternViolation {
            pattern_id: "CB-1052".to_string(),
            file: project_path.display().to_string(),
            line: 0,
            description: format!(
                "Low theorem coverage: {}/{} theorems incomplete ({:.0}% sorry ratio, threshold: 20%)",
                total_sorrys, total_theorems, ratio * 100.0
            ),
            severity: Severity::Warning,
        }]
    } else {
        Vec::new()
    }
}

/// CB-1053: Missing doc comments on public theorems.
/// Public theorems should have doc comments (`/-- ... -/`) for maintainability.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1053_undocumented_theorems(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();

    for (file, content) in lean_sources(project_path) {
        let lines: Vec<&str> = content.lines().collect();
        for (i, code) in lean_code_lines(&content) {
            if !states_a_theorem(&code) || has_comment_above(&lines[..i]) {
                continue;
            }
            let name = code.split_whitespace().nth(1).unwrap_or("unknown");
            violations.push(CbPatternViolation {
                pattern_id: "CB-1053".to_string(),
                file: file.clone(),
                line: i + 1,
                description: format!("Public theorem '{}' missing doc comment", name),
                severity: Severity::Info,
            });
        }
    }

    violations
}

/// Whether any line above is a comment, or the start or end of one.
fn has_comment_above(above: &[&str]) -> bool {
    above.iter().any(|line| {
        let line = line.trim();
        line.ends_with("-/") || line.starts_with("--") || line.starts_with("/--")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_walkdir_lean_files_basic() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("test.lean"),
            "theorem t : True := by trivial",
        )
        .unwrap();
        fs::write(dir.path().join("lakefile.lean"), "-- lakefile").unwrap();

        let files = walkdir_lean_files(dir.path());
        assert_eq!(files.len(), 1, "Should find 1 lean file (not lakefile)");
    }

    #[test]
    fn test_detect_cb1050_sorry() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("test.lean"),
            "theorem t : True := by sorry\ntheorem t2 : True := by trivial",
        )
        .unwrap();

        let violations = detect_cb1050_sorry_usage(dir.path());
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].pattern_id, "CB-1050");
    }

    #[test]
    fn test_detect_cb1050_sorry_in_comment_ignored() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("test.lean"),
            "-- sorry this is a comment\n/- sorry in block -/\ntheorem t : True := by trivial",
        )
        .unwrap();

        let violations = detect_cb1050_sorry_usage(dir.path());
        assert_eq!(violations.len(), 0);
    }

    #[test]
    fn test_detect_cb1051_axiom() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("test.lean"),
            "axiom choice : ∀ (α : Type), Nonempty α → α",
        )
        .unwrap();

        let violations = detect_cb1051_axiom_usage(dir.path());
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].pattern_id, "CB-1051");
    }

    #[test]
    fn test_detect_cb1052_low_coverage() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("test.lean"),
            "theorem t1 : True := by sorry\ntheorem t2 : True := by sorry\ntheorem t3 : True := by trivial",
        )
        .unwrap();

        let violations = detect_cb1052_theorem_coverage(dir.path());
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].pattern_id, "CB-1052");
    }

    #[test]
    fn test_detect_cb1052_good_coverage() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("test.lean"),
            "theorem t1 : True := by trivial\ntheorem t2 : True := by trivial\ntheorem t3 : True := by trivial",
        )
        .unwrap();

        let violations = detect_cb1052_theorem_coverage(dir.path());
        assert_eq!(violations.len(), 0);
    }

    #[test]
    fn test_detect_cb1053_undocumented() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("test.lean"),
            "theorem undoc : True := by trivial\n/-- documented -/\ntheorem documented : True := by trivial",
        )
        .unwrap();

        let violations = detect_cb1053_undocumented_theorems(dir.path());
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].pattern_id, "CB-1053");
    }

    #[test]
    fn test_sorry_word_boundary() {
        assert!(!contains_sorry_word("def sorry_helper := 42"));
        assert!(contains_sorry_word("theorem t := by sorry"));
        assert!(contains_sorry_word("  sorry"));
        // Note: comment stripping is done by the caller, not contains_sorry_word
        assert!(contains_sorry_word("-- sorry")); // word boundary only, no comment logic
    }
}
