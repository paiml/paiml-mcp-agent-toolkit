#![cfg_attr(coverage_nightly, coverage(off))]
// PmatScorer - Category F: PMAT Compliance (5 points)
//
// Scores based on:
// - F1: PMAT Configuration Present (2.5 points) - .pmat-gates.toml exists
// - F2: No PMAT Violations (2.5 points) - Not measured: the gates do not run here

use super::{Scorer, ScorerConfig};
use crate::services::repo_score::error::Result;
use crate::services::repo_score::models::*;
use async_trait::async_trait;
use std::path::Path;

/// Pmat scorer.
pub struct PmatScorer;

impl PmatScorer {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self
    }

    /// Score PMAT configuration presence (F1: 2.5 points)
    async fn score_configuration(&self, repo_path: &Path) -> Result<SubcategoryScore> {
        let pmat_gates_path = repo_path.join(".pmat-gates.toml");

        if !pmat_gates_path.exists() {
            return Ok(SubcategoryScore {
                id: "F1".to_string(),
                name: "PMAT Configuration Present".to_string(),
                score: 0.0,
                max_score: 2.5,
                findings: vec![Finding {
                    severity: Severity::Warning,
                    category: "PMAT".to_string(),
                    message: ".pmat-gates.toml not found".to_string(),
                    location: Some(pmat_gates_path.display().to_string()),
                    impact_points: -2.5,
                }],
            });
        }

        // Check if file is not empty
        let content = tokio::fs::read_to_string(&pmat_gates_path).await?;
        if content.trim().is_empty() {
            return Ok(SubcategoryScore {
                id: "F1".to_string(),
                name: "PMAT Configuration Present".to_string(),
                score: 0.0,
                max_score: 2.5,
                findings: vec![Finding {
                    severity: Severity::Error,
                    category: "PMAT".to_string(),
                    message: ".pmat-gates.toml is empty".to_string(),
                    location: Some(pmat_gates_path.display().to_string()),
                    impact_points: -2.5,
                }],
            });
        }

        // Try to parse as TOML
        match toml::from_str::<toml::Value>(&content) {
            Ok(_) => Ok(SubcategoryScore {
                id: "F1".to_string(),
                name: "PMAT Configuration Present".to_string(),
                score: 2.5,
                max_score: 2.5,
                findings: vec![Finding {
                    severity: Severity::Success,
                    category: "PMAT".to_string(),
                    message: ".pmat-gates.toml present and valid".to_string(),
                    location: Some(pmat_gates_path.display().to_string()),
                    impact_points: 0.0,
                }],
            }),
            Err(e) => Ok(SubcategoryScore {
                id: "F1".to_string(),
                name: "PMAT Configuration Present".to_string(),
                score: 0.5, // Partial credit for having file
                max_score: 2.5,
                findings: vec![Finding {
                    severity: Severity::Error,
                    category: "PMAT".to_string(),
                    message: format!(".pmat-gates.toml invalid TOML: {}", e),
                    location: Some(pmat_gates_path.display().to_string()),
                    impact_points: -2.0,
                }],
            }),
        }
    }

    /// F2 (2.5 points) had full marks for each file with a table in it, and also without a
    /// file, although nothing ran (GH-2725).
    fn score_violations() -> SubcategoryScore {
        let why = "the gates do not run here, `pmat quality-gate` runs them";
        SubcategoryScore::not_measured("F2", "No PMAT Violations", "PMAT", why)
    }
}

#[async_trait]
impl Scorer for PmatScorer {
    fn category_name(&self) -> &str {
        "PMAT Compliance"
    }

    fn max_score(&self) -> f64 {
        5.0
    }

    async fn score(&self, repo_path: &Path, _config: &ScorerConfig) -> Result<CategoryScore> {
        let f1 = self.score_configuration(repo_path).await?;
        let f2 = Self::score_violations();

        Ok(CategoryScore::of(vec![f1, f2]))
    }
}

impl Default for PmatScorer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn create_temp_repo() -> TempDir {
        TempDir::new().unwrap()
    }

    fn create_pmat_gates(repo_path: &Path, content: &str) {
        let gates_path = repo_path.join(".pmat-gates.toml");
        fs::write(gates_path, content).unwrap();
    }

    const VALID_PMAT_GATES: &str = r#"
[complexity]
max_complexity = 10
warn_complexity = 7

[coverage]
minimum_coverage = 80.0
"#;

    #[tokio::test]
    async fn test_pmat_scorer_no_config() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        let scorer = PmatScorer::new();
        let config = ScorerConfig::default();

        let result = scorer.score(repo_path, &config).await.unwrap();

        // F1: 0 of 2.5 (no config), F2: not measured
        assert_eq!((result.score, result.max_score), (0.0, 2.5));
        assert!(result
            .findings
            .iter()
            .any(|f| f.message.contains(".pmat-gates.toml not found")));
    }

    #[tokio::test]
    async fn test_pmat_scorer_valid_config() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        create_pmat_gates(repo_path, VALID_PMAT_GATES);

        let scorer = PmatScorer::new();
        let config = ScorerConfig::default();

        let result = scorer.score(repo_path, &config).await.unwrap();

        // F1: 2.5 (valid config), F2: not measured
        assert_eq!((result.score, result.max_score), (2.5, 2.5));
        assert_eq!(result.percentage, 100.0);
        assert_eq!(result.status, ScoreStatus::Pass);
    }

    #[tokio::test]
    async fn test_pmat_scorer_empty_config() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        create_pmat_gates(repo_path, "");

        let scorer = PmatScorer::new();
        let config = ScorerConfig::default();

        let result = scorer.score(repo_path, &config).await.unwrap();

        // F1: 0 (empty file), F2: not measured = 0 total
        assert_eq!(result.score, 0.0);
        assert!(result.findings.iter().any(|f| f.message.contains("empty")));
    }

    #[tokio::test]
    async fn test_pmat_scorer_invalid_toml() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        create_pmat_gates(repo_path, "invalid toml {{[[");

        let scorer = PmatScorer::new();
        let config = ScorerConfig::default();

        let result = scorer.score(repo_path, &config).await.unwrap();

        // F1: 0.5 (partial credit), F2: not measured = 0.5 total
        assert!(result.score >= 0.0 && result.score <= 1.0);
        assert!(result
            .findings
            .iter()
            .any(|f| f.message.contains("invalid TOML")));
    }

    #[tokio::test]
    async fn test_pmat_configuration_subcategory() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        create_pmat_gates(repo_path, VALID_PMAT_GATES);

        let scorer = PmatScorer::new();
        let config = ScorerConfig::default();

        let result = scorer.score(repo_path, &config).await.unwrap();

        let f1 = result.subcategories.iter().find(|s| s.id == "F1").unwrap();
        assert_eq!(f1.name, "PMAT Configuration Present");
        assert_eq!(f1.score, 2.5);
        assert_eq!(f1.max_score, 2.5);
    }

    #[tokio::test]
    async fn test_pmat_violations_subcategory() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        create_pmat_gates(repo_path, VALID_PMAT_GATES);

        let scorer = PmatScorer::new();
        let config = ScorerConfig::default();

        let result = scorer.score(repo_path, &config).await.unwrap();

        let f2 = result.subcategories.iter().find(|s| s.id == "F2").unwrap();
        assert_eq!(f2.name, "No PMAT Violations");
        assert_eq!((f2.score, f2.max_score), (0.0, 0.0));
        assert!(f2.findings[0].message.starts_with("Not measured"));
    }

    #[tokio::test]
    async fn test_pmat_category_name() {
        let scorer = PmatScorer::new();
        assert_eq!(scorer.category_name(), "PMAT Compliance");
        assert_eq!(scorer.max_score(), 5.0);
    }
}
