//! Contract/Lean 4 proof indexing, git churn, and rolling-shingle duplicate
//! code metrics for `pmat showcase --webgpu` (#2632).

use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Index of `contracts/*.yaml` and `contracts/lean/*.lean` bindings across a repository.
pub(crate) struct ContractProofIndex {
    file_to_contracts: BTreeMap<String, Vec<String>>,
    lean_contracts: BTreeSet<String>,
    lean_topics: BTreeSet<String>,
}

impl ContractProofIndex {
    pub(crate) fn scan(repo_root: &Path) -> Self {
        let mut idx = Self {
            file_to_contracts: BTreeMap::new(),
            lean_contracts: BTreeSet::new(),
            lean_topics: BTreeSet::new(),
        };
        let contracts_dir = repo_root.join("contracts");
        if contracts_dir.is_dir() {
            idx.scan_contracts_dir(&contracts_dir);
        }
        idx
    }

    fn scan_contracts_dir(&mut self, dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                self.scan_contracts_dir(&path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("yaml") {
                self.index_contract_yaml(&path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("lean") {
                self.index_lean_file(&path);
            }
        }
    }

    fn index_contract_yaml(&mut self, path: &Path) {
        let Ok(content) = std::fs::read_to_string(path) else {
            return;
        };
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("contract")
            .to_string();
        let has_lean = content.contains("lean_theorem")
            || content.contains("Theorems.")
            || content.contains(".lean");
        if has_lean {
            self.lean_contracts.insert(stem.clone());
        }
        for tok in content.split(|c: char| {
            c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']')
        }) {
            let clean = tok.split("::").next().unwrap_or(tok);
            if is_contract_source_ref(clean) {
                let list = self.file_to_contracts.entry(clean.to_string()).or_default();
                if !list.contains(&stem) {
                    list.push(stem.clone());
                }
            }
        }
    }

    fn index_lean_file(&mut self, path: &Path) {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            let low = stem.to_ascii_lowercase();
            if low != "theorems" && low.len() >= 3 {
                self.lean_topics.insert(low);
            }
        }
        if let Ok(content) = std::fs::read_to_string(path) {
            self.index_lean_imports(&content);
        }
    }

    fn index_lean_imports(&mut self, content: &str) {
        let imports = content
            .lines()
            .filter_map(|l| l.trim().strip_prefix("import Theorems."));
        for rest in imports {
            for seg in rest.split('.').map(|s| s.trim().to_ascii_lowercase()) {
                if seg.len() >= 3 {
                    self.lean_topics.insert(seg);
                }
            }
        }
    }

    pub(crate) fn resolve_for_file(
        &self,
        rel_path: &str,
        inline: &[String],
    ) -> (bool, bool, Vec<String>) {
        let mut contracts: Vec<String> = inline.to_vec();
        if let Some(yaml_list) = self.file_to_contracts.get(rel_path) {
            extend_unique(&mut contracts, yaml_list);
        }
        self.collect_prefix_contracts(rel_path, &mut contracts);
        let contract_bound = !contracts.is_empty();
        let lean_proven = self.is_lean_proven(rel_path, &contracts, contract_bound);
        (contract_bound, lean_proven, contracts)
    }

    fn collect_prefix_contracts(&self, rel_path: &str, out: &mut Vec<String>) {
        for (ref_path, yaml_list) in &self.file_to_contracts {
            if ref_path.ends_with('/') && rel_path.starts_with(ref_path.as_str()) {
                extend_unique(out, yaml_list);
            }
        }
    }

    fn is_lean_proven(&self, rel_path: &str, contracts: &[String], contract_bound: bool) -> bool {
        if contracts.iter().any(|c| self.lean_contracts.contains(c)) {
            return true;
        }
        if !contract_bound {
            return false;
        }
        let path_low = rel_path.to_ascii_lowercase();
        self.lean_topics.iter().any(|t| {
            path_low.contains(&format!("/{t}/")) || path_low.ends_with(&format!("/{t}.rs"))
        })
    }
}

fn extend_unique(dst: &mut Vec<String>, src: &[String]) {
    for c in src {
        if !dst.contains(c) {
            dst.push(c.clone());
        }
    }
}

fn is_contract_source_ref(clean: &str) -> bool {
    const ROOTS: &[&str] = &["src/", "crates/", "machines/", "scripts/", "lib/"];
    const EXTS: &[&str] = &[".rs", ".sh", ".bash", ".py", ".ts", "/"];
    ROOTS.iter().any(|r| clean.starts_with(r)) && EXTS.iter().any(|e| clean.ends_with(e))
}

/// Collect real per-file commit churn counts from the last 500 git commits.
pub(crate) fn collect_git_churn(repo_path: &Path) -> BTreeMap<String, u32> {
    let mut counts = BTreeMap::new();
    let Ok(out) = std::process::Command::new("git")
        .arg("-C")
        .arg(repo_path)
        .args(["log", "--format=", "--name-only", "-n", "500"])
        .output()
    else {
        return counts;
    };
    if !out.status.success() {
        return counts;
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            *counts.entry(trimmed.to_string()).or_insert(0) += 1;
        }
    }
    counts
}

/// Compute real duplicate-code percentage (0.0..=100.0) per file via normalized
/// 4-line rolling shingles across the analyzed source set.
pub(crate) fn compute_duplicate_ratios(files: &[PathBuf]) -> Vec<f32> {
    let file_lines: Vec<Vec<String>> = files.par_iter().map(|f| normalized_code_lines(f)).collect();
    let mut shingle_counts: BTreeMap<u64, u32> = BTreeMap::new();
    for lines in &file_lines {
        for win in lines.windows(4) {
            *shingle_counts.entry(hash_shingle(win)).or_insert(0) += 1;
        }
    }
    file_lines
        .par_iter()
        .map(|lines| file_dup_pct(lines, &shingle_counts))
        .collect()
}

fn normalized_code_lines(path: &Path) -> Vec<String> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    content
        .lines()
        .map(str::trim)
        .filter(|l| l.len() >= 8 && !l.starts_with("//") && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

fn hash_shingle(win: &[String]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for line in win {
        for &b in line.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h ^= 0xff;
    }
    h
}

fn file_dup_pct(lines: &[String], counts: &BTreeMap<u64, u32>) -> f32 {
    if lines.len() < 4 {
        return 0.0;
    }
    let mut dup_mask = vec![false; lines.len()];
    for (idx, win) in lines.windows(4).enumerate() {
        if counts.get(&hash_shingle(win)).copied().unwrap_or(0) >= 2 {
            dup_mask[idx..idx + 4].fill(true);
        }
    }
    let dup_lines = dup_mask.into_iter().filter(|&b| b).count();
    ((dup_lines as f32 / lines.len() as f32) * 100.0 * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_contract_proof_index_and_duplicates() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cdir = dir.path().join("contracts");
        let ldir = cdir.join("lean/Theorems/Tdg");
        std::fs::create_dir_all(&ldir).expect("mkdir");
        std::fs::write(
            cdir.join("tdg-v1.yaml"),
            "references:\n  - src/tdg/grade.rs\n  - src/services/\nlean_theorem: Theorems.Tdg.Grade\n",
        )
        .expect("yaml");
        std::fs::write(ldir.join("Grade.lean"), "import Theorems.Tdg.Scoring\n").expect("lean");

        let idx = ContractProofIndex::scan(dir.path());
        let (cb, lp, names) = idx.resolve_for_file("src/tdg/grade.rs", &[]);
        assert!(cb && lp && names.contains(&"tdg-v1".to_string()));
        let (cb2, _, _) = idx.resolve_for_file("src/services/foo.rs", &[]);
        assert!(cb2);
        let (cb3, lp3, _) = idx.resolve_for_file("src/other.rs", &[]);
        assert!(!cb3 && !lp3);

        let f1 = dir.path().join("a.rs");
        let f2 = dir.path().join("b.rs");
        let block = "let alpha_value = compute_something(1);\nlet beta_value = compute_something(2);\nlet gamma_value = compute_something(3);\nlet delta_value = compute_something(4);\n";
        std::fs::write(&f1, block).expect("f1");
        std::fs::write(&f2, block).expect("f2");
        let dups = compute_duplicate_ratios(&[f1, f2]);
        assert!(dups[0] >= 99.0 && dups[1] >= 99.0);
        assert!(collect_git_churn(dir.path()).is_empty());
    }
}
