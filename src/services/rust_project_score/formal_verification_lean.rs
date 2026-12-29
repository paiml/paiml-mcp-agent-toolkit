// Lean 4 analysis methods for FormalVerificationScorer
// Included by formal_verification_scorer.rs — shares parent module scope

impl FormalVerificationScorer {
    /// Check if project is a Lean 4 project (lakefile.lean or lean-toolchain at root or lean/)
    fn is_lean_project(&self, project_path: &Path) -> bool {
        project_path.join("lakefile.lean").exists()
            || project_path.join("lean-toolchain").exists()
            || project_path.join("lean").join("lakefile.lean").exists()
            || project_path.join("lean").join("lean-toolchain").exists()
    }

    /// Score Lean 4 proofs. For Lean-only projects (no Cargo.toml), Lean proofs ARE
    /// the formal verification mechanism — scale to fill available points (13pts).
    /// For mixed Rust+Lean projects, use the standard 3-point allocation.
    ///
    /// Also gives partial credit to consumer repos that reference Lean theorems
    /// via `lean_theorem:` in their contract YAML files (even without lean/ subdir).
    fn score_lean(&self, project_path: &Path) -> f64 {
        if !self.is_lean_project(project_path) {
            // Consumer repos: contracts that refer to Lean proofs, which stand in
            // provable-contracts. Partial credit: at most 80%.
            let ratio = (count_lean_references(project_path) as f64 / 10.0).min(1.0);
            return LEAN_POINTS * ratio * 0.8;
        }
        let is_rust = project_path.join("Cargo.toml").exists();
        let lean_max = if is_rust {
            LEAN_POINTS
        } else {
            MAX_POINTS - MIRI_POINTS
        };
        let theorems = self.count_lean_theorems(project_path);
        if theorems == 0 {
            return lean_max * 0.1;
        }
        let proven = theorems.saturating_sub(self.count_lean_sorrys(project_path));
        lean_max * (proven as f64 / theorems as f64)
    }

    /// Count theorems and lemmas in .lean files
    fn count_lean_theorems(&self, project_path: &Path) -> usize {
        let theorem_pattern = Regex::new(r"^\s*(theorem|lemma|private theorem|private lemma)\s+")
            .expect("internal error");
        let mut count = 0;

        for entry in walkdir::WalkDir::new(project_path)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.path().extension().is_some_and(|ext| ext == "lean") {
                if let Ok(content) = std::fs::read_to_string(entry.path()) {
                    count += content
                        .lines()
                        .filter(|line| theorem_pattern.is_match(line))
                        .count();
                }
            }
        }

        count
    }

    /// Count sorry occurrences in .lean files (incomplete proofs)
    /// Respects block comments (/- ... -/) and line comments (--)
    fn count_lean_sorrys(&self, project_path: &Path) -> usize {
        let mut total = 0;

        for entry in walkdir::WalkDir::new(project_path)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.path().extension().is_some_and(|ext| ext == "lean") {
                if let Ok(content) = std::fs::read_to_string(entry.path()) {
                    total += Self::count_sorrys_in_content(&content);
                }
            }
        }

        total
    }

    /// Count sorry occurrences in a single file's content, respecting comments
    fn count_sorrys_in_content(content: &str) -> usize {
        let mut count = 0;
        let mut in_block_comment = 0i32;

        for line in content.lines() {
            let trimmed = line.trim();

            if trimmed.starts_with("--") {
                continue;
            }

            // Strip block comments inline for same-line handling
            let cleaned =
                crate::services::lean_text::strip_lean_block_comments(trimmed, &mut in_block_comment);

            if in_block_comment > 0 {
                continue;
            }

            if crate::services::lean_text::contains_sorry_word(&cleaned) {
                count += 1;
            }
        }

        count
    }

}

/// How often the contracts in `contracts/*.yaml` name a Lean theorem.
fn count_lean_references(project_path: &Path) -> usize {
    let entries = std::fs::read_dir(project_path.join("contracts"));
    let paths = entries.into_iter().flatten().flatten().map(|entry| entry.path());
    let yamls = paths.filter(|path| path.extension().is_some_and(|e| e == "yaml"));
    let texts = yamls.filter_map(|path| std::fs::read_to_string(path).ok());
    texts.map(|text| text.matches("lean_theorem:").count()).sum()
}
