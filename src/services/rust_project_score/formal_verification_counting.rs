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

    /// Count unsafe blocks in the project
    fn count_unsafe_blocks(&self, project_path: &Path, cache: Option<&FileCache>) -> usize {
        count_in_sources(r"\bunsafe\s*\{", project_path, cache)
    }

    /// Check for Kani proofs in the project
    fn count_kani_proofs(&self, project_path: &Path, cache: Option<&FileCache>) -> usize {
        count_in_sources(r"#\[kani::proof\]", project_path, cache)
    }

    /// Count Verus specification attributes in the project.
    ///
    /// Only counts REAL Verus specs (`decreases`, `recommends`, `proof fn`,
    /// `spec fn`). Does NOT count `#[requires]`/`#[ensures]` — those are
    /// provable-contracts macros, scored separately under contract coverage.
    fn count_verus_specs(&self, project_path: &Path, cache: Option<&FileCache>) -> usize {
        count_in_sources(r"#\[(decreases|recommends)\s*\(|(?:proof|spec)\s+fn\s", project_path, cache)
    }

    /// Count `#[contract("yaml", equation = "eq")]` annotations.
    /// These represent provable-contracts enforcement — YAML-driven
    /// assertions backed by Lean proofs and Kani harnesses.
    fn count_contract_macros(&self, project_path: &Path, cache: Option<&FileCache>) -> usize {
        count_in_sources(r#"#\[(?:provable_contracts_macros::)?contract\("#, project_path, cache)
    }

}

/// How often `pattern` stands in the Rust files below `src`.
fn count_in_sources(pattern: &str, project_path: &Path, cache: Option<&FileCache>) -> usize {
    let pattern = Regex::new(pattern).expect("internal error");
    let src_path = project_path.join("src");
    if let Some(file_cache) = cache {
        return file_cache
            .get_rust_files_in_dir(&src_path)
            .into_iter()
            .map(|(_path, content)| pattern.find_iter(content).count())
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
