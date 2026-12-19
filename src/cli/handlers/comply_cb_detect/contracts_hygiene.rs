#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! CB-1215: `contracts/` Folder Hygiene (Rattle `_check_proofs_folder()` transfer, #2569).
//!
//! Scoped exclusively to `pv`-aware repositories (those containing `contracts/binding.yaml`)
//! so Solidity or other non-`pv` repositories with a `contracts/` directory never false-positive.
//! Flags executable scripts (`#!/`, `fn main(`, or `.sh`/`.bash`/`.zsh`/`.py`/`.pl`/`.rb`/`.js`).

use super::types::*;
use std::fs;
use std::path::{Path, PathBuf};

const FORBIDDEN_SCRIPT_EXTS: &[&str] = &["sh", "bash", "zsh", "py", "pl", "rb", "js", "mjs", "cjs"];

fn is_forbidden_script_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| FORBIDDEN_SCRIPT_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

fn inspect_contract_file(path: &Path, root: &Path) -> Option<CbPatternViolation> {
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string();
    if is_forbidden_script_ext(path) {
        return Some(CbPatternViolation {
            pattern_id: "CB-1215".to_string(),
            file: rel,
            line: 1,
            description: "Executable script file inside pv contracts/ directory".to_string(),
            severity: Severity::Warning,
        });
    }
    let content = fs::read_to_string(path).ok()?;
    if content.starts_with("#!") {
        return Some(CbPatternViolation {
            pattern_id: "CB-1215".to_string(),
            file: rel,
            line: 1,
            description: "Shebang (`#!`) executable inside pv contracts/ directory".to_string(),
            severity: Severity::Warning,
        });
    }
    if content.contains("fn main(") {
        return Some(CbPatternViolation {
            pattern_id: "CB-1215".to_string(),
            file: rel,
            line: 1,
            description: "Executable `fn main(` entry point inside pv contracts/ directory"
                .to_string(),
            severity: Severity::Warning,
        });
    }
    None
}

fn walk_contracts_dir(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_contracts_dir(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

/// CB-1215: Verify `pv`-aware `contracts/` directory contains only declarative specs.
#[provable_contracts_macros::contract(
    "index-workspace-integrity-v1.yaml",
    equation = "detect_cb1215_contracts_hygiene"
)]
pub fn detect_cb1215_contracts_hygiene(project_path: &Path) -> Vec<CbPatternViolation> {
    let contracts_dir = project_path.join("contracts");
    if !contracts_dir.join("binding.yaml").is_file() {
        return Vec::new();
    }
    let mut files = Vec::new();
    walk_contracts_dir(&contracts_dir, &mut files);
    files
        .iter()
        .filter_map(|p| inspect_contract_file(p, project_path))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_cb1215_flags_scripts_and_skips_solidity() {
        // 1. Solidity repo (no binding.yaml) -> 0 findings even with .js/.sh
        let sol = TempDir::new().expect("tempdir");
        let sol_c = sol.path().join("contracts");
        fs::create_dir_all(&sol_c).expect("mkdir");
        fs::write(sol_c.join("Token.sol"), "pragma solidity ^0.8.0;\n").expect("write");
        fs::write(sol_c.join("deploy.sh"), "#!/bin/sh\necho hi\n").expect("write");
        assert!(detect_cb1215_contracts_hygiene(sol.path()).is_empty());

        // 2. pv-aware repo (has binding.yaml) -> flags script, shebang, and fn main()
        let pv = TempDir::new().expect("tempdir");
        let pv_c = pv.path().join("contracts");
        fs::create_dir_all(&pv_c).expect("mkdir");
        fs::write(pv_c.join("binding.yaml"), "version: 1.0.0\nbindings: []\n").expect("write");
        fs::write(pv_c.join("spec.yaml"), "metadata:\n  version: '1.0.0'\n").expect("write");
        fs::write(pv_c.join("run.sh"), "#!/bin/bash\n").expect("write");
        fs::write(pv_c.join("sneaky.txt"), "#!/usr/bin/env python3\n").expect("write");
        fs::write(pv_c.join("tool.rs"), "fn main() {}\n").expect("write");
        let v = detect_cb1215_contracts_hygiene(pv.path());
        assert_eq!(v.len(), 3);
        assert!(v.iter().all(|x| x.pattern_id == "CB-1215"));
    }
}
