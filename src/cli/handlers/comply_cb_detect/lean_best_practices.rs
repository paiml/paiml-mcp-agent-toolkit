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
use crate::services::lean_text::{
    contains_sorry_word, find_lean_escape_hatch, find_matching_bracket,
    strip_lean_comments_and_strings,
};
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

/// Return true if `dir` is a Lean 4 workspace (`lakefile.toml`, `lakefile.lean`, or `.lean` files).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn has_lean_project(dir: &Path) -> bool {
    let ws = crate::services::lean_workspace::LeanWorkspace::discover(dir);
    ws.has_lean_packages() || !walkdir_lean_files_with_ws(dir, &ws).is_empty()
}

/// Walk directory recursively for `.lean` files across discovered Lake `srcDir`
/// roots (or the workspace root if no Lake manifest is present), skipping
/// build/cache dirs.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn walkdir_lean_files(dir: &Path) -> Vec<PathBuf> {
    let ws = crate::services::lean_workspace::LeanWorkspace::discover(dir);
    walkdir_lean_files_with_ws(dir, &ws)
}

fn walkdir_lean_files_with_ws(
    dir: &Path,
    ws: &crate::services::lean_workspace::LeanWorkspace,
) -> Vec<PathBuf> {
    let mut seen = std::collections::BTreeSet::new();
    if ws.has_lean_packages() {
        for src_dir in ws.source_dirs() {
            for f in source_files(&src_dir, SKIP_DIRS, &["lean"]) {
                seen.insert(f);
            }
        }
    }
    for f in source_files(dir, SKIP_DIRS, &["lean"]) {
        seen.insert(f);
    }
    let mut files: Vec<PathBuf> = seen.into_iter().collect();
    files.retain(|file| file.file_name().is_none_or(|name| name != "lakefile.lean"));
    files
}

/// CB-1050: Detect proof escape hatches (`sorry`, `admit`, `sorryAx`, `native_decide`,
/// `unsafe`, `@[implemented_by]`, `@[extern]`), comment- and string-literal-aware.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1050_sorry_usage(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for (file, content) in lean_sources(project_path) {
        for (i, code) in lean_code_lines(&content) {
            if let Some(hatch) = find_lean_escape_hatch(&code) {
                violations.push(CbPatternViolation {
                    pattern_id: "CB-1050".to_string(),
                    file: file.clone(),
                    line: i + 1,
                    description: format!("Proof escape hatch used: {}", hatch),
                    severity: Severity::Error,
                });
            }
        }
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

/// The lines outside comments and string literals: their index and stripped code text.
fn lean_code_lines(content: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    let mut depth = 0i32;
    content.lines().enumerate().filter_map(move |(i, line)| {
        let code = strip_lean_comments_and_strings(line, &mut depth);
        let trimmed = code.trim();
        (!trimmed.is_empty()).then(|| (i, trimmed.to_string()))
    })
}

const LEAN_DECL_MODIFIERS: &[&str] = &[
    "private ",
    "scoped ",
    "local ",
    "protected ",
    "noncomputable ",
];

fn strip_one_lean_prefix(code: &str) -> Option<&str> {
    if let Some(after) = code.strip_prefix("@[") {
        if let Some(end) = find_matching_bracket(after) {
            return Some(&after[end + 1..]);
        }
    }
    LEAN_DECL_MODIFIERS
        .iter()
        .find_map(|kw| code.strip_prefix(kw))
}

fn strip_lean_decl_prefixes(mut code: &str) -> &str {
    loop {
        code = code.trim_start();
        let Some(rest) = strip_one_lean_prefix(code) else {
            return code;
        };
        code = rest;
    }
}

fn states_a_theorem(code: &str) -> bool {
    let stripped = strip_lean_decl_prefixes(code);
    stripped.starts_with("theorem ") || stripped.starts_with("lemma ")
}

fn states_a_custom_axiom(code: &str) -> bool {
    let stripped = strip_lean_decl_prefixes(code);
    stripped.starts_with("axiom ") || stripped == "axiom"
}

/// CB-1051: Detect non-standard axiom usage (including private/scoped/local/@[...] modifiers).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1051_axiom_usage(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for (file, content) in lean_sources(project_path) {
        for (i, code) in lean_code_lines(&content) {
            if states_a_custom_axiom(&code) {
                violations.push(CbPatternViolation {
                    pattern_id: "CB-1051".to_string(),
                    file: file.clone(),
                    line: i + 1,
                    description: "Custom axiom declaration weakens trust base".to_string(),
                    severity: Severity::Error,
                });
            }
        }
    }
    violations
}

/// Read optional `[lean] max_sorrys = N` ratchet from `.pmat-gates.toml` (default: 0).
fn read_lean_max_sorrys(project_path: &Path) -> usize {
    let Ok(text) = fs::read_to_string(project_path.join(".pmat-gates.toml")) else {
        return 0;
    };
    let Ok(val) = toml::from_str::<toml::Value>(&text) else {
        return 0;
    };
    val.get("lean")
        .and_then(|t| t.get("max_sorrys"))
        .and_then(toml::Value::as_integer)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0)
}

/// CB-1052: Theorem coverage & anti-vacuity check.
/// Fails on 0 theorems in a Lean workspace and enforces `[lean] max_sorrys` (default 0).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1052_theorem_coverage(project_path: &Path) -> Vec<CbPatternViolation> {
    if !has_lean_project(project_path) {
        return Vec::new();
    }

    let mut total_theorems = 0usize;
    let mut total_sorrys = 0usize;
    for (_, content) in lean_sources(project_path) {
        for (_, code) in lean_code_lines(&content) {
            total_theorems += usize::from(states_a_theorem(&code));
            total_sorrys += usize::from(contains_sorry_word(&code));
        }
    }

    if total_theorems == 0 {
        return vec![CbPatternViolation {
            pattern_id: "CB-1052".to_string(),
            file: project_path.display().to_string(),
            line: 0,
            description: "Empty Lean workspace: 0 theorems found (anti-vacuity)".to_string(),
            severity: Severity::Error,
        }];
    }

    let max_sorrys = read_lean_max_sorrys(project_path);
    if total_sorrys > max_sorrys {
        vec![CbPatternViolation {
            pattern_id: "CB-1052".to_string(),
            file: project_path.display().to_string(),
            line: 0,
            description: format!(
                "Incomplete theorems: {}/{} sorrys exceed max_sorrys budget ({})",
                total_sorrys, total_theorems, max_sorrys
            ),
            severity: Severity::Error,
        }]
    } else {
        Vec::new()
    }
}

/// CB-1053: Missing doc comments on public theorems.
/// Requires an immediately preceding `/-- ... -/` doc comment (ignoring blank/attribute lines).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1053_undocumented_theorems(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();

    for (file, content) in lean_sources(project_path) {
        let lines: Vec<&str> = content.lines().collect();
        for (i, code) in lean_code_lines(&content) {
            let trimmed = code.trim_start();
            if !(trimmed.starts_with("theorem ") || trimmed.starts_with("lemma ")) {
                continue;
            }
            if has_doc_comment_above(&lines[..i]) {
                continue;
            }
            let name = trimmed.split_whitespace().nth(1).unwrap_or("unknown");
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

fn is_multiline_doc_comment(above: &[&str], end_idx: usize) -> bool {
    for line in above[..end_idx].iter().rev() {
        let prev = line.trim();
        if prev.contains("-/") {
            return false;
        }
        if prev.starts_with("/--") {
            return true;
        }
        if prev.starts_with("/-") {
            return false;
        }
    }
    false
}

/// Whether the immediately preceding non-blank, non-attribute construct is a `/-- ... -/` doc comment.
fn has_doc_comment_above(above: &[&str]) -> bool {
    for (idx, line) in above.iter().enumerate().rev() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("@[") {
            continue;
        }
        if !t.ends_with("-/") {
            return false;
        }
        if t.starts_with("/--") {
            return true;
        }
        if t.contains("/-") {
            return false;
        }
        return is_multiline_doc_comment(above, idx);
    }
    false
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

    #[test]
    fn test_f_lean_01_escape_hatches_and_strings() {
        let dir = TempDir::new().expect("tempdir");
        let code_mutants = [
            "theorem a : True := by admit",
            "theorem b : True := sorryAx True false",
            "theorem c : 1 = 1 := by native_decide",
            "unsafe def d : Nat := 0",
            "@[implemented_by foo] def e : Nat := 0",
            "@[extern \"c_fn\"] opaque f : Nat",
        ];
        fs::write(dir.path().join("mutants.lean"), code_mutants.join("\n")).expect("write mutants");
        let v = detect_cb1050_sorry_usage(dir.path());
        assert_eq!(
            v.len(),
            6,
            "F-LEAN-01: all 6 escape-hatch mutants must fail"
        );
        assert!(v.iter().all(|x| x.severity == Severity::Error));

        let clean = TempDir::new().expect("tempdir");
        fs::write(
            clean.path().join("clean.lean"),
            "/- admit sorryAx native_decide unsafe @[extern] -/\ndef msg : String := \"sorry admit native_decide\"\n-- @[implemented_by x]\ntheorem ok : True := by trivial\n",
        )
        .expect("write clean");
        assert!(detect_cb1050_sorry_usage(clean.path()).is_empty());
    }

    #[test]
    fn test_f_lean_02_custom_axioms_with_modifiers() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(
            dir.path().join("ax.lean"),
            "private axiom bad1 : False\n@[simp] axiom bad2 : True\nscoped axiom bad3 : True\nlocal axiom bad4 : True\n",
        )
        .expect("write ax");
        let v = detect_cb1051_axiom_usage(dir.path());
        assert_eq!(v.len(), 4, "F-LEAN-02: all modified axioms must fail");
        assert!(v.iter().all(|x| x.severity == Severity::Error));
    }

    #[test]
    fn test_f_lean_03_empty_lean_workspace_anti_vacuity() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("lakefile.toml"), "name = \"empty\"\n").expect("write lakefile");
        let v = detect_cb1052_theorem_coverage(dir.path());
        assert_eq!(v.len(), 1, "F-LEAN-03: 0 theorems must fail anti-vacuity");
        assert_eq!(v[0].severity, Severity::Error);
    }

    #[test]
    fn test_f_lean_04_cb1053_line0_lookback_bug() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(
            dir.path().join("lookback.lean"),
            "-- file header comment on line 1\n\ndef helper : Nat := 1\n\ntheorem foo : True := by trivial\n",
        )
        .expect("write lookback");
        let v = detect_cb1053_undocumented_theorems(dir.path());
        assert_eq!(
            v.len(),
            1,
            "F-LEAN-04: line-1 comment must not hide undoc theorem"
        );
        assert!(v[0].description.contains("foo"));
    }

    #[test]
    fn test_cb1052_max_sorrys_ratchet() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(
            dir.path().join("t.lean"),
            "theorem t1 : True := by sorry\ntheorem t2 : True := by trivial\n",
        )
        .expect("write t.lean");
        assert_eq!(detect_cb1052_theorem_coverage(dir.path()).len(), 1);
        fs::write(
            dir.path().join(".pmat-gates.toml"),
            "[lean]\nmax_sorrys = 1\n",
        )
        .expect("write gates");
        assert!(detect_cb1052_theorem_coverage(dir.path()).is_empty());
    }

    #[test]
    fn test_cb1050_cb1051_cb1053_parser_edge_cases() {
        // Block-comment token pasting must preserve word boundaries.
        let dir = TempDir::new().expect("tempdir");
        fs::write(
            dir.path().join("edge.lean"),
            "theorem t : True := by/- -/sorry\naxiom/- -/bad1 : False\n@[simp [a], implemented_by foo] def e : Nat := 0\n@[simp [a]] axiom bad2 : False\n",
        )
        .expect("write edge.lean");
        assert_eq!(detect_cb1050_sorry_usage(dir.path()).len(), 2);
        assert_eq!(detect_cb1051_axiom_usage(dir.path()).len(), 2);

        // Self-contained non-doc block comment above an undocumented theorem must not
        // scan back to an earlier doc comment.
        let doc_dir = TempDir::new().expect("tempdir");
        fs::write(
            doc_dir.path().join("doc.lean"),
            "/-- Doc for a -/\ntheorem a : True := by trivial\n\n/- regular note -/\ntheorem b : True := by trivial\n",
        )
        .expect("write doc.lean");
        let undoc = detect_cb1053_undocumented_theorems(doc_dir.path());
        assert_eq!(undoc.len(), 1);
        assert!(undoc[0].description.contains("'b'"));
    }
}
