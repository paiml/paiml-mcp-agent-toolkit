// Coverage scoring methods for TestingScorer
// Included from testing_scorer.rs - shares parent module scope

impl TestingScorer {
    /// Score test coverage (8pts); `None` means not measured.
    /// >=85% line coverage = full points
    ///
    /// Takes the saved result of an earlier run if there is one, and only measures itself in
    /// full mode.
    fn score_coverage(&self, project_path: &Path, mode: ScoringMode) -> Option<f64> {
        // Written by `make coverage` and by `pmat query --coverage`.
        let saved = [".pmat-metrics/coverage.result", ".pmat/coverage-cache.json"];
        let saved = saved.iter().find_map(|file| {
            let content = std::fs::read_to_string(project_path.join(file)).ok()?;
            self.parse_coverage_json(&content)
        });
        let measure = || {
            let mut cargo = Command::new("cargo");
            let cargo = cargo.args(["llvm-cov", "--lib", "--summary-only", "--json"]);
            let output = cargo.current_dir(project_path).output().ok()?;
            Self::parse_coverage(&String::from_utf8_lossy(&output.stdout))
        };
        let coverage = saved.or_else(|| mode.is_full().then(measure)?)?;
        Some(Self::coverage_to_score(coverage))
    }

    fn coverage_to_score(coverage: f64) -> f64 {
        match () {
            _ if coverage >= 85.0 => 8.0,
            _ if coverage >= 70.0 => 6.0,
            _ if coverage >= 50.0 => 4.0,
            _ if coverage >= 30.0 => 2.0,
            _ => 0.0,
        }
    }

    /// Parse coverage from cached JSON (e.g., .pmat-metrics/coverage.result)
    fn parse_coverage_json(&self, json_str: &str) -> Option<f64> {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(json_str) {
            // Format from `make coverage`: { "coverage_pct": 45.02, ... }
            if let Some(pct) = json.get("coverage_pct").and_then(|v| v.as_f64()) {
                return Some(pct);
            }
            // Format: { "line_coverage_percent": 94.2, ... }
            if let Some(pct) = json.get("line_coverage_percent").and_then(|v| v.as_f64()) {
                return Some(pct);
            }
            // Alternative format: { "coverage": 94.2, ... }
            if let Some(pct) = json.get("coverage").and_then(|v| v.as_f64()) {
                return Some(pct);
            }
        }
        None
    }

    /// The share of covered lines in the JSON of `cargo llvm-cov`. The first `%` of its text
    /// report was the share of regions.
    fn parse_coverage(output: &str) -> Option<f64> {
        let json = serde_json::from_str::<serde_json::Value>(output).ok()?;
        json["data"][0]["totals"]["lines"]["percent"].as_f64()
    }
}
