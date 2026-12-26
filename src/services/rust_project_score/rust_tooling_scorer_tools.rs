// Tool-based scoring: clippy, rustfmt, cargo-audit, cargo-deny
// Included into rust_tooling_scorer.rs

impl RustToolingScorer {
    /// Points each tool check is worth, so a check that did not run can leave
    /// the DENOMINATOR by exactly what it would have contributed.
    ///
    /// #1035: all three used to award invented partial credit instead —
    /// `Ok(5.0) // Fast mode: moderate credit`, `Ok(3.5) // Fast mode`,
    /// `Err(ToolNotFound(_)) => Ok(2.5)`. In fast mode, which is the default
    /// (`pmat rust-project-score` without `--full`), that is 22 of this
    /// category's 130 points handed out with no measurement taken: a project
    /// with twenty critical advisories and one with none scored the same 3.5/7
    /// for "cargo-audit (security)", and `score_audit_by_mode` in fast mode
    /// returned before it could look at the project at all — a check that
    /// could not fail.
    ///
    /// rustfmt's fast branch was worse than flat: it paid 3.0 rather than 2.5
    /// for the mere PRESENCE of a `rustfmt.toml`, so a config file nobody ran
    /// moved the score. That is the same "filesystem trinket" this repository
    /// already deleted from Code Quality's mutation heuristic.
    ///
    /// The counter-measure is the one Code Quality already uses
    /// (`code_quality_scoring_methods.rs`, `UNMEASURED_IN_FAST_MODE`): N/A, not
    /// half marks. A project scoring 100% of what was measured, over a smaller
    /// denominator, is an honest report; 50% of a check that never ran is not.
    pub(super) const CLIPPY_POINTS: f64 = 10.0;
    pub(super) const RUSTFMT_POINTS: f64 = 5.0;
    pub(super) const AUDIT_POINTS: f64 = 7.0;

    /// Run clippy: 10 points without a warning, 8 with some, and none for code that does
    /// not compile or that breaks a lint which is an error by default.
    pub(crate) fn score_clippy(&self, project_path: &Path) -> ScorerResult<f64> {
        if !project_path.join("Cargo.toml").exists() {
            return Err(ScorerError::InvalidProject(
                "No Cargo.toml found".to_string(),
            ));
        }
        // Without `-D warnings`, a failure is an error in the code and not just a warning.
        let mut clippy = Command::new("cargo");
        clippy
            .args(["clippy", "--all-targets"])
            .current_dir(project_path);
        let output = crate::utils::own_cargo::output(&clippy);
        let output = ran_or_missing(output, "cargo clippy")?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        let summary = |line: &str| line.starts_with("warning: `") && line.contains(" generated ");
        Ok(match output.status.success() {
            false => 0.0,
            true if stderr.lines().any(summary) => 8.0,
            true => 10.0,
        })
    }

    /// Run rustfmt check and calculate score
    pub(super) fn score_rustfmt(&self, project_path: &Path) -> ScorerResult<f64> {
        // Run rustfmt in check mode (doesn't modify files)
        let output = Command::new("cargo")
            .args(["fmt", "--", "--check"])
            .current_dir(project_path)
            .output();
        let output = ran_or_missing(output, "cargo fmt")?;
        Ok(if output.status.success() { 5.0 } else { 0.0 })
    }

    /// Run cargo-audit and calculate risk-based score
    pub(super) fn score_cargo_audit(&self, project_path: &Path) -> ScorerResult<f64> {
        let output = Command::new("cargo")
            .args(["audit", "--json"])
            .current_dir(project_path)
            .output();
        let output = ran_or_missing(output, "cargo audit")?;
        // The exit code is 1 for a finding and also for a failure. Only a report counts:
        // without one, 7 of 7 points went to projects that nobody had audited (GH-2725).
        let stdout = String::from_utf8_lossy(&output.stdout);
        let Some(vuln_counts) = self.parse_audit_json(&stdout) else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let why = stderr.lines().last().unwrap_or("no report").to_string();
            return Err(ScorerError::CommandError(why));
        };

        // Risk-based scoring (cumulative deductions):
        // Each Critical: -3.5pts, High: -2pts, Medium: -1pt, Low: -0.5pt
        let mut deduction: f64 = 0.0;
        deduction += vuln_counts.critical as f64 * 3.5;
        deduction += vuln_counts.high as f64 * 2.0;
        deduction += vuln_counts.medium as f64 * 1.0;
        deduction += vuln_counts.low as f64 * 0.5;

        Ok((7.0 - deduction).max(0.0))
    }

    /// Count the vulnerabilities by severity. `None` if this is not a report of cargo-audit.
    fn parse_audit_json(&self, json_str: &str) -> Option<VulnerabilityCount> {
        let json = serde_json::from_str::<serde_json::Value>(json_str).ok()?;
        // cargo-audit JSON format: { "vulnerabilities": { "list": [...] } }
        let list = json.get("vulnerabilities")?.get("list")?.as_array()?;
        let mut counts = VulnerabilityCount::default();
        for vulnerability in list {
            let severity = vulnerability["advisory"]["severity"].as_str();
            match severity.unwrap_or_default().to_lowercase().as_str() {
                "critical" => counts.critical += 1,
                "medium" => counts.medium += 1,
                "low" => counts.low += 1,
                // The reports of cargo-audit itself have no `severity`. Nobody rated it, so
                // it is not a small one.
                _ => counts.high += 1,
            }
        }
        Some(counts)
    }

    /// Check for cargo-deny configuration and calculate score
    pub(super) fn score_cargo_deny(&self, project_path: &Path) -> ScorerResult<f64> {
        // Check if deny.toml exists
        if project_path.join("deny.toml").exists() {
            // Has deny.toml - give full 3 points
            Ok(3.0)
        } else {
            // No deny.toml - 0 points
            Ok(0.0)
        }
    }

    /// Score clippy based on mode (10pts)
    /// `None` means NOT MEASURED — fast mode does not run clippy, and a
    /// machine without the toolchain cannot. See [`Self::CLIPPY_POINTS`].
    pub(super) fn score_clippy_by_mode(&self, path: &Path, mode: ScoringMode) -> Option<f64> {
        mode.is_full().then(|| self.score_clippy(path).ok())?
    }

    /// Score rustfmt based on mode (5pts); `None` means not measured.
    pub(super) fn score_rustfmt_by_mode(&self, path: &Path, mode: ScoringMode) -> Option<f64> {
        mode.is_full().then(|| self.score_rustfmt(path).ok())?
    }

    /// Score cargo-audit based on mode (7pts); `None` means not measured.
    pub(super) fn score_audit_by_mode(&self, path: &Path, mode: ScoringMode) -> Option<f64> {
        mode.is_full().then(|| self.score_cargo_audit(path).ok())?
    }
}

/// The output of a cargo command that ran. Cargo itself starts also without the subcommand
/// and says then that it is not there.
fn ran_or_missing(
    output: std::io::Result<std::process::Output>,
    tool: &str,
) -> ScorerResult<std::process::Output> {
    use std::io::ErrorKind::NotFound;
    let missing = || ScorerError::ToolNotFound(tool.to_string());
    let output = output.map_err(|e| match e.kind() {
        NotFound => missing(),
        _ => ScorerError::CommandError(e.to_string()),
    })?;
    if is_missing_subcommand(&String::from_utf8_lossy(&output.stderr)) {
        return Err(missing());
    }
    Ok(output)
}

/// What cargo and rustup print for a subcommand that is not installed.
fn is_missing_subcommand(stderr: &str) -> bool {
    let rustup = |line: &str| line.starts_with("error: '") && line.contains("' is not installed");
    let says_so = |line: &str| line.starts_with("error: no such command") || rustup(line);
    stderr.lines().any(says_so)
}
