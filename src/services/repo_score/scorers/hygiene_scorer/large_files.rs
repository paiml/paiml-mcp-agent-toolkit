// C3: No Large Files in Git History (5 points) - No files >1MB in git history

#![cfg_attr(coverage_nightly, coverage(off))]

use crate::services::repo_score::error::Result;
use crate::services::repo_score::models::*;
use crate::services::repo_score::scorers::ScorerConfig;
use std::path::Path;

use super::HygieneScorer;

impl HygieneScorer {
    fn history_not_measured(why: &str) -> SubcategoryScore {
        SubcategoryScore::not_measured("C3", "No Large Files in Git History", "Hygiene", why)
    }

    /// Score absence of large files in git history (C3: 5 points)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub(crate) async fn score_large_files(
        &self,
        repo_path: &Path,
        config: &ScorerConfig,
    ) -> Result<SubcategoryScore> {
        tracing::debug!("HygieneScorer::score_large_files START");
        let mut large_files_found = vec![];
        let mut deductions: f64 = 0.0;
        const ONE_MB: u64 = 1024 * 1024;

        // Check if this is a git repository
        tracing::debug!("score_large_files: checking if .git exists");
        if !repo_path.join(".git").exists() {
            return Ok(Self::history_not_measured("this is not a git repository"));
        }

        // PMAT-PERF-001: Default to HEAD only (fast), use --deep for full history
        // Following churn command best practices: default=fast, --deep=thorough
        // PMAT-DEADLOCK-FIX: Use piped command to avoid stdin/stdout deadlock
        // Use git rev-list | git cat-file --batch-check to stream efficiently
        // Default: HEAD only (fast, <1s even on large repos)
        // With --deep: --all (expensive, minutes on large repos)
        let rev_list_target = if config.deep { "--all" } else { "HEAD" };
        let git_command = format!(
            "git rev-list --objects {} | git cat-file --batch-check='%(objecttype) %(objectname) %(objectsize) %(rest)'",
            rev_list_target
        );
        tracing::debug!("score_large_files: running piped command: {}", git_command);

        // CRITICAL: Use shell to pipe commands, avoiding Rust subprocess deadlock
        let output = std::process::Command::new("sh")
            .arg("-c")
            .arg(&git_command)
            .current_dir(repo_path)
            .output();

        // The status is that of the second command, but without a history it lists nothing.
        let listed = output.ok().filter(|o| o.status.success());
        let Some(listed) = listed.filter(|o| !o.stdout.is_empty()) else {
            return Ok(Self::history_not_measured("git could not read the history"));
        };
        for line in String::from_utf8_lossy(&listed.stdout).lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let Some((&"blob", size)) = parts.first().zip(parts.get(2)) else {
                continue;
            };
            let size = size.parse::<u64>().unwrap_or(0);
            if parts.len() < 4 || size <= ONE_MB {
                continue;
            }
            let filename = parts[3..].join(" ");
            // #239: by default only files that still exist cost points. `--deep` asks for
            // the whole history, and there a deleted file is as large as before.
            if config.deep || repo_path.join(&filename).exists() {
                large_files_found.push((filename, size as f64 / ONE_MB as f64));
                deductions += 1.0; // 1 point per large file, max 5
            }
        }

        tracing::debug!(
            "score_large_files: found {} large files, calculating score",
            large_files_found.len()
        );
        let score = (5.0 - deductions.min(5.0)).max(0.0);
        let mut findings = vec![];

        if large_files_found.is_empty() {
            findings.push(Finding {
                severity: Severity::Success,
                category: "Hygiene".to_string(),
                message: "No large files (>1MB) detected in git history".to_string(),
                location: None,
                impact_points: 0.0,
            });
        } else {
            for (filename, size_mb) in large_files_found.iter().take(10) {
                findings.push(Finding {
                    severity: Severity::Error,
                    category: "Hygiene".to_string(),
                    message: format!("Large file in git history: {} ({:.2}MB)", filename, size_mb),
                    location: Some(filename.clone()),
                    impact_points: -1.0,
                });
            }

            if large_files_found.len() > 10 {
                findings.push(Finding {
                    severity: Severity::Warning,
                    category: "Hygiene".to_string(),
                    message: format!(
                        "... and {} more large files (total: {} files >1MB)",
                        large_files_found.len() - 10,
                        large_files_found.len()
                    ),
                    location: None,
                    impact_points: 0.0,
                });
            }
        }

        tracing::debug!(
            "HygieneScorer::score_large_files END - returning score {}",
            score
        );
        Ok(SubcategoryScore {
            id: "C3".to_string(),
            name: "No Large Files in Git History".to_string(),
            score,
            max_score: 5.0,
            findings,
        })
    }
}
