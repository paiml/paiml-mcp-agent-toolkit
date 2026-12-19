#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! Socio-technical code ownership signals (`#2590`, Bird'11, Rahman & Devanbu'11, Posnett'13).
//!
//! Computes minor-contributor count (`<5%` of commits to a file), top-owner share,
//! and author fragmentation over a rolling 180-day window while filtering bot
//! authors and `>20`-file mechanical commits. Auto-skips on non-git repos or
//! repos with `<3` active human authors so solo/duo repos never false-positive.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

/// Minimum active human authors required before ownership risk is evaluated.
pub const MIN_HUMAN_AUTHORS: usize = 3;

/// Commits touching strictly more than this many files are excluded as mechanical.
pub const MECHANICAL_COMMIT_FILE_LIMIT: usize = 20;

/// Fraction threshold below which an author is classified as a minor contributor (Bird'11).
pub const MINOR_CONTRIBUTOR_THRESHOLD: f64 = 0.05;

/// Default rolling history window in days.
pub const DEFAULT_OWNERSHIP_WINDOW_DAYS: u32 = 180;

/// Per-file ownership concentration & minor-contributor summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileOwnership {
    pub file: String,
    pub total_commits: usize,
    pub total_authors: usize,
    pub minor_contributors: usize,
    pub top_owner_share: f64,
    pub is_hotspot: bool,
}

/// Outcome of socio-technical ownership analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OwnershipReport {
    Skipped {
        reason: String,
        active_human_authors: usize,
    },
    Measured {
        window_days: u32,
        active_human_authors: usize,
        mechanical_commits_filtered: usize,
        bot_commits_filtered: usize,
        hotspots: Vec<FileOwnership>,
    },
}

/// Return `true` when an author name or email belongs to an automated bot.
#[must_use]
pub fn is_bot_author(author: &str) -> bool {
    let lower = author.to_ascii_lowercase();
    lower.contains("[bot]")
        || lower.contains("dependabot")
        || lower.contains("renovate")
        || lower.contains("github-actions")
}

struct AuthorCommit {
    author: String,
    files: Vec<String>,
}

fn parse_author_log(stdout: &str) -> Vec<AuthorCommit> {
    let mut commits = Vec::new();
    let mut current: Option<AuthorCommit> = None;

    for line in stdout.lines() {
        if let Some(author) = line.strip_prefix("PMAT_AUTHOR\t") {
            if let Some(c) = current.take() {
                commits.push(c);
            }
            current = Some(AuthorCommit {
                author: author.trim().to_ascii_lowercase(),
                files: Vec::new(),
            });
        } else if let Some(c) = current.as_mut() {
            let trimmed = line.trim();
            if !trimmed.is_empty() && !trimmed.ends_with("Cargo.lock") && !trimmed.ends_with(".md")
            {
                c.files.push(trimmed.to_string());
            }
        }
    }
    if let Some(c) = current {
        commits.push(c);
    }
    commits
}

/// Analyze socio-technical ownership over the last `window_days`.
pub fn analyze_ownership_signals(
    project_path: &Path,
    window_days: u32,
) -> anyhow::Result<OwnershipReport> {
    if !crate::utils::verdict_hygiene::is_git_repository(project_path) {
        return Ok(OwnershipReport::Skipped {
            reason: "not a git repository".to_string(),
            active_human_authors: 0,
        });
    }
    let head_out = Command::new("git")
        .arg("-C")
        .arg(project_path)
        .args(["log", "-1", "--format=%ct"])
        .output()?;
    if !head_out.status.success() {
        return Ok(OwnershipReport::Skipped {
            reason: "git HEAD timestamp unavailable".to_string(),
            active_human_authors: 0,
        });
    }
    let head_ts: i64 = String::from_utf8_lossy(&head_out.stdout)
        .trim()
        .parse()
        .unwrap_or(0);
    let cutoff_ts = head_ts.saturating_sub(i64::from(window_days) * 86_400);
    let since_arg = format!("--since=@{cutoff_ts}");
    let until_arg = format!("--until=@{head_ts}");
    let output = Command::new("git")
        .arg("-C")
        .arg(project_path)
        .args([
            "log",
            &since_arg,
            &until_arg,
            "--no-merges",
            "--name-only",
            "--format=PMAT_AUTHOR%x09%ae",
        ])
        .output()?;

    if !output.status.success() {
        return Ok(OwnershipReport::Skipped {
            reason: "git log unavailable".to_string(),
            active_human_authors: 0,
        });
    }

    let commits = parse_author_log(&String::from_utf8_lossy(&output.stdout));
    Ok(score_ownership(commits, window_days))
}

fn score_ownership(commits: Vec<AuthorCommit>, window_days: u32) -> OwnershipReport {
    let mut human_authors: HashSet<String> = HashSet::new();
    let mut file_authors: HashMap<String, HashMap<String, usize>> = HashMap::new();
    let mut bot_filtered = 0usize;
    let mut mech_filtered = 0usize;

    for c in commits {
        if c.files.is_empty() {
            continue;
        }
        if is_bot_author(&c.author) {
            bot_filtered += 1;
            continue;
        }
        if c.files.len() > MECHANICAL_COMMIT_FILE_LIMIT {
            mech_filtered += 1;
            continue;
        }
        human_authors.insert(c.author.clone());
        for f in c.files {
            *file_authors
                .entry(f)
                .or_default()
                .entry(c.author.clone())
                .or_insert(0) += 1;
        }
    }

    if human_authors.len() < MIN_HUMAN_AUTHORS {
        return OwnershipReport::Skipped {
            reason: format!(
                "fewer than {MIN_HUMAN_AUTHORS} active human authors ({})",
                human_authors.len()
            ),
            active_human_authors: human_authors.len(),
        };
    }

    let hotspots = build_file_ownership(file_authors);
    OwnershipReport::Measured {
        window_days,
        active_human_authors: human_authors.len(),
        mechanical_commits_filtered: mech_filtered,
        bot_commits_filtered: bot_filtered,
        hotspots,
    }
}

fn build_file_ownership(
    file_authors: HashMap<String, HashMap<String, usize>>,
) -> Vec<FileOwnership> {
    let mut rows: Vec<FileOwnership> = file_authors
        .into_iter()
        .map(|(file, counts)| {
            let total: usize = counts.values().sum();
            let max_c = counts.values().copied().max().unwrap_or(0);
            let top_share = if total == 0 {
                1.0
            } else {
                max_c as f64 / total as f64
            };
            let minor = counts
                .values()
                .filter(|&&c| (c as f64 / total.max(1) as f64) < MINOR_CONTRIBUTOR_THRESHOLD)
                .count();
            let is_hotspot = minor >= 3 && top_share < 0.85;
            FileOwnership {
                file,
                total_commits: total,
                total_authors: counts.len(),
                minor_contributors: minor,
                top_owner_share: top_share,
                is_hotspot,
            }
        })
        .filter(|r| r.is_hotspot)
        .collect();
    rows.sort_by(|a, b| {
        b.minor_contributors
            .cmp(&a.minor_contributors)
            .then_with(|| a.file.cmp(&b.file))
    });
    rows.truncate(25);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_commit_as(dir: &Path, email: &str, file: &str, content: &str, msg: &str) {
        std::fs::write(dir.join(file), content).expect("write");
        let add = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["add", file])
            .status()
            .expect("git add");
        assert!(add.success());
        let commit = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                &format!("user.email={email}"),
                "-c",
                "user.name=Dev",
                "commit",
                "-q",
                "-m",
                msg,
            ])
            .status()
            .expect("git commit");
        assert!(commit.success());
    }

    #[test]
    fn solo_repo_auto_skips_ownership_check() {
        let dir = tempfile::tempdir().expect("tempdir");
        let init = Command::new("git")
            .arg("-C")
            .arg(dir.path())
            .args(["init", "-q"])
            .status()
            .expect("init");
        assert!(init.success());
        git_commit_as(dir.path(), "solo@paiml.com", "lib.rs", "fn a(){}\n", "init");

        let report = analyze_ownership_signals(dir.path(), 180).expect("analyze");
        assert!(matches!(
            report,
            OwnershipReport::Skipped {
                active_human_authors: 1,
                ..
            }
        ));
    }

    #[test]
    fn multi_author_repo_detects_minor_contributor_hotspot_and_filters_bots() {
        let dir = tempfile::tempdir().expect("tempdir");
        let init = Command::new("git")
            .arg("-C")
            .arg(dir.path())
            .args(["init", "-q"])
            .status()
            .expect("init");
        assert!(init.success());

        // 15 commits by owner + 5 by coowner + 3 minor contributors (1 commit each -> 1/23 < 5%) + 1 bot.
        for i in 0..15 {
            git_commit_as(
                dir.path(),
                "owner@paiml.com",
                "core.rs",
                &format!("pub fn v{i}() {{}}\n"),
                "feat: evolve core",
            );
        }
        for i in 0..5 {
            git_commit_as(
                dir.path(),
                "coowner@paiml.com",
                "core.rs",
                &format!("pub fn c{i}() {{}}\n"),
                "feat: coowner work",
            );
        }
        for minor in ["m1@paiml.com", "m2@paiml.com", "m3@paiml.com"] {
            git_commit_as(
                dir.path(),
                minor,
                "core.rs",
                &format!("// tweak by {minor}\n"),
                "fix: small tweak",
            );
        }
        git_commit_as(
            dir.path(),
            "dependabot[bot]@users.noreply.github.com",
            "core.rs",
            "// bot bump\n",
            "chore: bot",
        );

        let report = analyze_ownership_signals(dir.path(), 180).expect("analyze");
        match report {
            OwnershipReport::Measured {
                active_human_authors,
                bot_commits_filtered,
                hotspots,
                ..
            } => {
                assert_eq!(active_human_authors, 5);
                assert_eq!(bot_commits_filtered, 1);
                assert_eq!(hotspots.len(), 1);
                assert_eq!(hotspots[0].file, "core.rs");
                assert_eq!(hotspots[0].minor_contributors, 3);
            }
            OwnershipReport::Skipped { reason, .. } => {
                std::panic::panic_any(format!("expected Measured, got Skipped: {reason}"))
            }
        }
    }
}
