// Code quality scoring: mutation testing, build time, and orchestration

impl CodeQualityScorer {
    /// Create a new CodeQualityScorer
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self {
            name: "Code Quality".to_string(),
            max_points: 26.0,
        }
    }

    /// Score mutation testing (8pts); `None` means not measured.
    fn score_mutation(&self, project_path: &Path) -> Option<f64> {
        let ratio = super::command_runner::caught_mutants(project_path)?;
        Some(match ratio {
            r if r >= 0.80 => 8.0,
            r if r >= 0.70 => 6.0,
            r if r >= 0.60 => 4.0,
            r if r >= 0.50 => 2.0,
            _ => 0.0,
        })
    }

    /// Score build time (4pts); `None` if cargo could not start.
    fn score_build_time(&self, project_path: &Path) -> Option<f64> {
        let start = Instant::now();
        let mut build = Command::new("cargo");
        build.args(["build", "--release"]).current_dir(project_path);
        let output = crate::utils::own_cargo::output(&build).ok()?;
        let seconds = start.elapsed().as_secs();
        Some(match seconds {
            _ if !output.status.success() => 0.0,
            0..=29 => 4.0,
            30..=59 => 3.0,
            60..=119 => 2.0,
            120..=299 => 1.0,
            _ => 0.0,
        })
    }

    /// Points the Complexity check is worth when it could be measured. When no
    /// function could be measured at all they leave the denominator, the same
    /// treatment Mutation Testing and Build Time get in fast mode.
    const COMPLEXITY_POINTS: f64 = 3.0;

    /// Internal scoring logic that accepts optional cache
    fn score_internal(
        &self,
        project_path: &Path,
        mode: ScoringMode,
        cache: Option<&FileCache>,
    ) -> ScorerResult<CategoryScore> {
        if !project_path.join("Cargo.toml").exists() {
            return Err(ScorerError::InvalidProject(
                "No Cargo.toml found - not a valid Rust project".to_string(),
            ));
        }

        // Mutation Testing and Build Time are only scored when they were actually run: fast
        // mode used to award them from the presence of config files (3 to 5 of 8, 1 to 3 of
        // 4), which measures nothing about the code. A tree with no measurable function
        // scores nothing for complexity and costs nothing (#937).
        let mut tally = Tally::default();
        let complexity = self.measure_cyclomatic(project_path, cache);
        let complexity = complexity.map(score_from_cyclomatic);
        tally.add("complexity", Self::COMPLEXITY_POINTS, complexity);
        let if_full = |check: &dyn Fn() -> Option<f64>| mode.is_full().then(check)?;
        let mutation = if_full(&|| self.score_mutation(project_path));
        tally.add("mutation testing", 8.0, mutation);
        let build_time = if_full(&|| self.score_build_time(project_path));
        tally.add("build time", 4.0, build_time);
        let unsafe_code = self.score_unsafe(project_path, cache)?;
        tally.add("unsafe code", 9.0, Some(unsafe_code));
        let dead_code = self.score_dead_code(project_path, cache)?;
        tally.add("dead code", 2.0, Some(dead_code));
        Ok(tally.score(self.max_points))
    }
}

#[cfg(test)]
mod fast_mode_not_measured_tests {
    use super::*;
    use tempfile::TempDir;

    fn trivial_project() -> TempDir {
        let temp = TempDir::new().unwrap();
        std::fs::create_dir_all(temp.path().join("src")).unwrap();
        std::fs::write(
            temp.path().join("Cargo.toml"),
            "[package]\nname = \"test\"\n",
        )
        .unwrap();
        std::fs::write(temp.path().join("src/lib.rs"), "pub fn f() {}\n").unwrap();
        temp
    }

    /// Fast mode scored two checks it never ran — Mutation Testing (8pts) and
    /// Build Time (4pts) — with heuristics that measure no code at all, so the
    /// same fixture reported Code Quality 69.2% fast and 100.0% under `--full`.
    /// A check that did not run leaves the denominator.
    #[test]
    fn fast_mode_excludes_the_checks_it_never_ran() {
        let temp = trivial_project();
        let scorer = CodeQualityScorer::new();
        let result = scorer
            .score_internal(temp.path(), ScoringMode::Fast, None)
            .expect("fast score");

        assert_eq!(
            result.max, 14.0,
            "Mutation Testing (8) + Build Time (4) must leave the fast-mode maximum"
        );
        assert!(
            result.earned <= result.max,
            "earned {} exceeds the measured maximum {}",
            result.earned,
            result.max
        );
        // A project with nothing wrong in the three checks fast mode CAN run
        // must read 100%, not the 69.2% the invented partial credit produced.
        assert!(
            (result.percentage() - 100.0).abs() < 0.01,
            "expected 100% of the measured checks, got {}% ({} / {})",
            result.percentage(),
            result.earned,
            result.max
        );
    }

    /// The heuristics are gone, so no filesystem trinket can move the score:
    /// a mutants.toml and a Makefile mutation target used to be worth 2 points
    /// each way without a single mutant ever being run.
    #[test]
    fn mutation_infrastructure_files_do_not_move_the_fast_score() {
        let bare = trivial_project();
        let dressed = trivial_project();
        std::fs::write(dressed.path().join("mutants.toml"), "exclude = []\n").unwrap();
        std::fs::write(dressed.path().join("Makefile"), "mutation:\n\tcargo mutants\n").unwrap();

        let scorer = CodeQualityScorer::new();
        let bare_score = scorer
            .score_internal(bare.path(), ScoringMode::Fast, None)
            .expect("bare");
        let dressed_score = scorer
            .score_internal(dressed.path(), ScoringMode::Fast, None)
            .expect("dressed");

        assert_eq!(bare_score.earned, dressed_score.earned);
        assert_eq!(bare_score.max, dressed_score.max);
    }
}
