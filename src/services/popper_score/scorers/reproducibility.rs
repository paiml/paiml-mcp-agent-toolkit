#![cfg_attr(coverage_nightly, coverage(off))]
//! Category B: Reproducibility Infrastructure (25 points)
//!
//! Independent verification requires exact environment replication.
//!
//! ## Sub-categories
//!
//! | ID | Name | Points | Description |
//! |----|------|--------|-------------|
//! | B1 | Artifact Availability | 10 | Locked dependencies, DOI/archival |
//! | B2 | Environment Reproducibility | 8 | Nix/Guix (bonus) or Docker |
//! | B3 | Result Reproduction | 7 | Single-command full reproduction |
//!
//! ## Academic Foundation
//!
//! - ACM Artifact Evaluation Badging (2020) [3]
//! - Wilkinson et al. (2016): FAIR Principles [5]
//! - Boettiger (2015): Docker for Reproducibility [8]

use crate::services::popper_score::models::{PopperCategoryScore, PopperFinding, PopperSubScore};
use crate::services::popper_score::scorer::{PopperScorer, PopperScorerResult};
use std::path::Path;

/// Scorer for Category B: Reproducibility Infrastructure (25 points)
pub struct ReproducibilityScorer;

/// The points of a sub-category and what they are for.
#[derive(Default)]
struct Score {
    earned: f64,
    reasons: Vec<String>,
}

impl Score {
    fn add(&mut self, points: f64, reason: impl Into<String>) {
        self.earned += points;
        self.reasons.push(reason.into());
    }

    fn of(mut self, id: &str, name: &str, max: f64, nothing: &str) -> PopperSubScore {
        if self.reasons.is_empty() {
            self.reasons.push(nothing.to_string());
        }
        PopperSubScore::new(
            id,
            name,
            self.earned.min(max),
            max,
            &self.reasons.join(", "),
        )
    }
}

/// The first of the files that the project has.
fn first_present<'a>(project_path: &Path, files: &[&'a str]) -> Option<&'a str> {
    let mut files = files.iter().copied();
    files.find(|file| project_path.join(file).exists())
}

/// A DOI, or an archive for research data.
fn names_an_archive(readme: &str) -> bool {
    let lower = readme.to_lowercase();
    let archives = ["doi", "zenodo", "figshare", "osf.io"];
    readme.contains("10.") && readme.contains('/')
        || archives.iter().any(|archive| lower.contains(archive))
}

impl ReproducibilityScorer {
    /// Create a new reproducibility scorer
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self
    }

    /// B1: Artifact Availability (10 points)
    ///
    /// Checks for:
    /// - Lock files for dependencies (5 points)
    /// - DOI or archival reference (3 points)
    /// - Release artifacts (2 points)
    fn score_artifact_availability(&self, project_path: &Path) -> PopperSubScore {
        let mut score = Score::default();

        // Check for lock files (5 points)
        let lock_files = [
            "Cargo.lock",
            "package-lock.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "poetry.lock",
            "Pipfile.lock",
            "Gemfile.lock",
            "go.sum",
            "flake.lock",
            "uv.lock",
        ];
        if let Some(file) = first_present(project_path, &lock_files) {
            score.add(5.0, format!("{file} found"));
        }

        // Check for DOI or archival (3 points)
        let readme = std::fs::read_to_string(project_path.join("README.md"));
        if readme.is_ok_and(|readme| names_an_archive(&readme)) {
            score.add(3.0, "DOI/archival reference found");
        }

        // Check CITATION.cff (2 points)
        if project_path.join("CITATION.cff").exists() {
            score.add(2.0, "CITATION.cff found");
        } else if project_path.join("CITATION").exists() {
            score.add(1.0, "CITATION file found");
        }

        let nothing = "no lock files or archival references";
        score.of("B1", "Artifact Availability", 10.0, nothing)
    }

    /// B2: Environment Reproducibility (8 points)
    ///
    /// Checks for:
    /// - Nix/Guix flake (5 points - BONUS over Docker)
    /// - Docker/Containerfile (3 points)
    /// - Dev container config (2 points)
    fn score_environment_reproducibility(&self, project_path: &Path) -> PopperSubScore {
        let present = |files: &[&'static str]| first_present(project_path, files);
        let mut score = Score::default();

        // Nix/Guix hermetic builds (5 points - preferred per Heijunka)
        let nix = present(&["flake.nix", "shell.nix", "default.nix"]);
        let hermetic: Vec<&str> = nix.into_iter().chain(present(&["guix.scm"])).collect();
        for file in &hermetic {
            score.add(0.0, format!("{file} found (hermetic)"));
        }

        // Docker (3 points - less preferred)
        let docker = present(&["Dockerfile", "docker-compose.yml", "docker-compose.yaml"]);
        let containers: Vec<&str> = docker
            .into_iter()
            .chain(present(&["Containerfile"]))
            .collect();
        if !hermetic.is_empty() {
            score.earned = 5.0;
        } else if !containers.is_empty() {
            score.earned = 3.0;
            for file in &containers {
                score.add(0.0, format!("{file} found"));
            }
        }

        // Dev container (2 points)
        if present(&[".devcontainer/devcontainer.json", ".devcontainer.json"]).is_some() {
            score.add(2.0, "devcontainer config found");
        }

        let nothing = "no environment reproducibility config";
        score.of("B2", "Environment Reproducibility", 8.0, nothing)
    }

    /// B3: Result Reproduction (7 points)
    ///
    /// Checks for:
    /// - Single-command build (2 points)
    /// - Single-command test (2 points)
    /// - Makefile/justfile with documented targets (2 points)
    /// - Documented reproduction steps (1 point)
    fn score_result_reproduction(&self, project_path: &Path) -> PopperSubScore {
        let mut score = Score::default();

        // Check for Makefile/justfile (2 points)
        if let Some(file) = first_present(project_path, &["Makefile", "justfile"]) {
            score.add(2.0, format!("{file} found"));
        }

        // Check for standard build commands (2 points)
        let build_files = ["Cargo.toml", "package.json", "pyproject.toml"];
        if first_present(project_path, &build_files).is_some() {
            score.add(2.0, "standard build config found");
        }

        // Check README for reproduction steps (2 points) and usage (1 point)
        let readme = std::fs::read_to_string(project_path.join("README.md"));
        let readme = readme.unwrap_or_default().to_lowercase();
        let names = |words: &[&str]| words.iter().any(|word| readme.contains(word));
        if names(&[
            "## install",
            "## build",
            "## getting started",
            "```bash",
            "```shell",
        ]) {
            score.add(2.0, "installation instructions found");
        }
        if names(&["## usage", "## reproduce", "## quickstart"]) {
            score.add(1.0, "usage documentation found");
        }

        let nothing = "no reproduction infrastructure";
        score.of("B3", "Result Reproduction", 7.0, nothing)
    }
}

impl Default for ReproducibilityScorer {
    fn default() -> Self {
        Self::new()
    }
}

impl PopperScorer for ReproducibilityScorer {
    fn name(&self) -> &str {
        "Reproducibility Infrastructure"
    }

    fn category_id(&self) -> char {
        'B'
    }

    fn max_points(&self) -> f64 {
        25.0
    }

    fn score(&self, project_path: &Path) -> PopperScorerResult<PopperCategoryScore> {
        let mut category = PopperCategoryScore::new(self.name(), 0.0, self.max_points());

        // Score each sub-category
        let b1 = self.score_artifact_availability(project_path);
        let b2 = self.score_environment_reproducibility(project_path);
        let b3 = self.score_result_reproduction(project_path);

        // Add findings based on scores
        if b1.earned < 5.0 {
            category.add_finding(PopperFinding::warning(
                "Artifact availability needs improvement - add lock files and archival references",
                10.0 - b1.earned,
            ));
        } else {
            category.add_finding(PopperFinding::positive("Good artifact availability"));
        }

        if b2.earned < 3.0 {
            category.add_finding(PopperFinding::warning(
                "Consider adding Nix/Docker for environment reproducibility",
                8.0 - b2.earned,
            ));
        } else if b2.earned >= 5.0 {
            category.add_finding(PopperFinding::positive(
                "Excellent hermetic builds with Nix/Guix",
            ));
        }

        if b3.earned < 4.0 {
            category.add_finding(PopperFinding::warning(
                "Result reproduction could be easier - document build steps",
                7.0 - b3.earned,
            ));
        }

        // Add sub-scores
        category.add_sub_score(b1);
        category.add_sub_score(b2);
        category.add_sub_score(b3);

        Ok(category)
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn check_project_with(file: &str, content: &str, expected_id: &str) {
        let temp_dir = tempdir().unwrap();

        fs::write(temp_dir.path().join(file), content).unwrap();

        let scorer = ReproducibilityScorer::new();
        let result = scorer.score(temp_dir.path()).unwrap();

        let b1 = result
            .sub_scores
            .iter()
            .find(|s| s.id == expected_id)
            .unwrap();
        assert!(b1.earned >= 5.0);
    }

    #[test]
    fn test_project_with_cargo_lock() {
        // Create Cargo.lock
        // Should have earned points for lock file
        check_project_with("Cargo.lock", "# Lock file", "B1");
    }

    #[test]
    fn test_project_with_nix_flake() {
        // Create flake.nix
        // Should have earned bonus points for Nix
        check_project_with("flake.nix", "{ outputs = ... }", "B2");
    }

    #[test]
    fn test_project_with_dockerfile() {
        let temp_dir = tempdir().unwrap();

        // Create Dockerfile
        fs::write(temp_dir.path().join("Dockerfile"), "FROM rust:1.70").unwrap();

        let scorer = ReproducibilityScorer::new();
        let result = scorer.score(temp_dir.path()).unwrap();

        // Should have earned points for Docker (less than Nix)
        let b2 = result.sub_scores.iter().find(|s| s.id == "B2").unwrap();
        assert!(b2.earned >= 3.0);
        assert!(b2.earned < 5.0);
    }

    #[test]
    fn test_project_with_makefile() {
        let temp_dir = tempdir().unwrap();

        // Create Makefile
        fs::write(
            temp_dir.path().join("Makefile"),
            "build:\n\tcargo build\ntest:\n\tcargo test",
        )
        .unwrap();

        let scorer = ReproducibilityScorer::new();
        let result = scorer.score(temp_dir.path()).unwrap();

        // Should have earned points for Makefile
        let b3 = result.sub_scores.iter().find(|s| s.id == "B3").unwrap();
        assert!(b3.earned >= 2.0);
    }

    #[test]
    fn test_full_reproducibility_setup() {
        let temp_dir = tempdir().unwrap();

        // Create complete reproducibility setup
        fs::write(temp_dir.path().join("Cargo.lock"), "# Lock").unwrap();
        fs::write(temp_dir.path().join("Cargo.toml"), "[package]").unwrap();
        fs::write(temp_dir.path().join("flake.nix"), "{ }").unwrap();
        fs::write(temp_dir.path().join("Makefile"), "build:\n\t").unwrap();
        fs::write(
            temp_dir.path().join("README.md"),
            "# Project\n## Installation\n```bash\nmake build\n```\n## Usage\nRun it",
        )
        .unwrap();
        fs::write(temp_dir.path().join("CITATION.cff"), "cff-version: 1.2.0").unwrap();

        let scorer = ReproducibilityScorer::new();
        let result = scorer.score(temp_dir.path()).unwrap();

        // Should have high score
        assert!(result.earned > 15.0);
    }

    #[test]
    fn test_reproducibility_scorer_basics() {
        let scorer = ReproducibilityScorer::new();
        assert_eq!(scorer.name(), "Reproducibility Infrastructure");
        assert_eq!(scorer.category_id(), 'B');
        assert_eq!(scorer.max_points(), 25.0);
    }
}
