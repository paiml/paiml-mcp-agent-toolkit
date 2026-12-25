// Counting and detection methods for FormalVerificationScorer
// Included by formal_verification_scorer.rs — shares parent module scope

impl FormalVerificationScorer {
    /// Check if Miri is available (stable or nightly toolchain)
    fn is_miri_available(&self) -> bool {
        // Try stable first
        if Command::new("cargo")
            .args(["miri", "--version"])
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
        {
            return true;
        }
        // Miri requires nightly — try with RUSTUP_TOOLCHAIN override
        Command::new("cargo")
            .args(["miri", "--version"])
            .env("RUSTUP_TOOLCHAIN", "nightly")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }

    /// Check if Kani is available
    fn is_kani_available(&self) -> bool {
        Command::new("cargo")
            .args(["kani", "--version"])
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }


    /// How often `pattern` occurs in the Rust files under `src/`, read from the cache when there is one.
    #[provable_contracts_macros::contract("counting-v1.yaml", equation = "counts_add_up")]
    fn count_matches(pattern: &Regex, project_path: &Path, cache: Option<&FileCache>) -> usize {
        let src_path = project_path.join("src");
        if let Some(file_cache) = cache {
            return file_cache
                .get_rust_files_in_dir(&src_path)
                .iter()
                .map(|(_, content)| pattern.find_iter(content).count())
                .sum();
        }
        walkdir::WalkDir::new(&src_path)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "rs"))
            .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
            .map(|content| pattern.find_iter(&content).count())
            .sum()
    }

    /// Count unsafe blocks in the project
    fn count_unsafe_blocks(&self, project_path: &Path, cache: Option<&FileCache>) -> usize {
        let unsafe_pattern = Regex::new(r"\bunsafe\s*\{").expect("internal error");
        Self::count_matches(&unsafe_pattern, project_path, cache)
    }

    /// Check for Kani proofs in the project
    fn count_kani_proofs(&self, project_path: &Path, cache: Option<&FileCache>) -> usize {
        // Look for #[kani::proof] attributes
        let proof_pattern = Regex::new(r"#\[kani::proof\]").expect("internal error");
        Self::count_matches(&proof_pattern, project_path, cache)
    }

    /// Count Verus specification attributes in the project.
    ///
    /// Only counts REAL Verus specs (`decreases`, `recommends`, `proof fn`,
    /// `spec fn`). Does NOT count `#[requires]`/`#[ensures]` — those are
    /// provable-contracts macros, scored separately under contract coverage.
    fn count_verus_specs(&self, project_path: &Path, cache: Option<&FileCache>) -> usize {
        // Only count Verus-specific constructs, NOT provable-contracts macros
        let spec_pattern = Regex::new(r"#\[(decreases|recommends)\s*\(|(?:proof|spec)\s+fn\s")
            .expect("internal error");
        Self::count_matches(&spec_pattern, project_path, cache)
    }

    /// Count `#[contract("yaml", equation = "eq")]` annotations.
    /// These represent provable-contracts enforcement — YAML-driven
    /// assertions backed by Lean proofs and Kani harnesses.
    fn count_contract_macros(&self, project_path: &Path, cache: Option<&FileCache>) -> usize {
        let pattern = Regex::new(r#"#\[(?:provable_contracts_macros::)?contract\("#)
            .expect("internal error");
        Self::count_matches(&pattern, project_path, cache)
    }

}

/// Only tests need these.
#[cfg(test)]
impl FormalVerificationScorer {
    /// Check for vstd dependency in Cargo.toml (indicates Verus project)
    fn has_vstd_dependency(&self, project_path: &Path) -> bool {
        let cargo_toml = project_path.join("Cargo.toml");
        if let Ok(content) = std::fs::read_to_string(cargo_toml) {
            // Check for vstd or builtin dependencies (Verus standard library)
            content.contains("vstd") || content.contains("builtin")
        } else {
            false
        }
    }
}
