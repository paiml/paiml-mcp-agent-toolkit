//! Kaizen git operations: push, GitHub issue creation.

use super::{FindingSeverity, FindingSource, GithubIssueRef, KaizenFinding, Tools};
use crate::services::git_snapshot::git_command;
use anyhow::{Context, Result};
use std::path::Path;

/// Push the current branch, and return whether git did. A detached HEAD has no branch: `master`
/// was pushed instead, without the commit (GH-2710).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn push_changes(path: &Path) -> Result<bool> {
    let status = git_command(path)
        .args(["push", "origin", "HEAD"])
        .status()
        .context("Failed to run git push")?;

    Ok(status.success())
}

// ---------------------------------------------------------------------------
// GitHub issue creation
// ---------------------------------------------------------------------------

/// Create GitHub issues for unfixed findings via `gh issue create`. Also returns why some of
/// them were not created.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn create_github_issues(
    path: &Path,
    findings: &[&KaizenFinding],
    tools: Tools,
) -> (Vec<GithubIssueRef>, Option<String>) {
    let mut refs = Vec::new();
    let created = create_issues(path, findings, tools, &mut refs);
    let missing = findings.len() - refs.len();
    let problem = |e| {
        format!(
            "{missing} of {} GitHub issues were not created: {e:#}",
            findings.len()
        )
    };
    (refs, created.err().map(problem))
}

fn create_issues(
    path: &Path,
    findings: &[&KaizenFinding],
    tools: Tools,
    refs: &mut Vec<GithubIssueRef>,
) -> Result<()> {
    // `gh` refuses an issue with a label that the repository does not have (GH-2736).
    let list = [
        "label", "list", "--limit", "1000", "--json", "name", "--jq", ".[].name",
    ];
    let known = gh(path, &list, tools)?.to_lowercase();
    let mut left_out = std::collections::BTreeSet::new();

    for finding in findings {
        let title = truncate(
            &format!("kaizen: {} - {}", finding.category, finding.message),
            70,
        );
        // PMAT-900001: finding text is free text pmat did not write.
        let title = crate::services::closing_keywords::neutralise(&title);
        let body = crate::services::closing_keywords::neutralise(&format_issue_body(finding));
        let labels = severity_to_labels(finding.severity, finding.source);

        let mut args = vec!["issue", "create", "--title", &title, "--body", &body];
        for label in &labels {
            if known.lines().any(|name| name == label) {
                args.extend(["--label", label]);
            } else if left_out.insert(label.clone()) {
                eprintln!("Kaizen: the repository has no label `{label}`: issues go without it");
            }
        }

        let url = gh(path, &args, tools)?;
        refs.push(GithubIssueRef {
            number: extract_issue_number(&url),
            url,
            finding_category: finding.category.clone(),
        });
    }
    Ok(())
}

/// What `gh` prints, or the first line of its error.
fn gh(path: &Path, args: &[&str], tools: Tools) -> Result<String> {
    let output = tools("gh").args(args).current_dir(path).output();
    let output = output.context("gh not available")?;
    let error = String::from_utf8_lossy(&output.stderr);
    anyhow::ensure!(
        output.status.success(),
        "gh {} {} failed: {}",
        args[0],
        args[1],
        super::scanning::first_line(&error)
    );
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let kept: String = s.chars().take(max.saturating_sub(3)).collect();
        format!("{kept}...")
    }
}

fn format_issue_body(finding: &KaizenFinding) -> String {
    let mut body = String::new();
    body.push_str(&format!("**Severity**: {:?}\n", finding.severity));
    body.push_str(&format!("**Source**: {:?}\n", finding.source));
    body.push_str(&format!("**Category**: `{}`\n", finding.category));
    if let Some(file) = &finding.file {
        body.push_str(&format!("**File**: `{}`\n", file));
    }
    body.push_str(&format!("\n## Details\n\n{}\n", finding.message));
    if let Some(prompt) = &finding.agent_prompt {
        body.push_str(&format!("\n## Suggested Fix\n\n{}\n", prompt));
    }
    body.push_str("\n---\n*Filed automatically by `pmat kaizen`*\n");
    body
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn severity_to_labels(severity: FindingSeverity, source: FindingSource) -> Vec<String> {
    let mut labels = vec!["kaizen".to_string()];
    labels.push(match severity {
        FindingSeverity::Critical => "priority:critical".to_string(),
        FindingSeverity::High => "priority:high".to_string(),
        FindingSeverity::Medium => "priority:medium".to_string(),
        FindingSeverity::Low => "priority:low".to_string(),
    });
    labels.push(match source {
        FindingSource::Clippy => "clippy".to_string(),
        FindingSource::Rustfmt => "rustfmt".to_string(),
        FindingSource::Comply => "comply".to_string(),
        FindingSource::Defects => "defect".to_string(),
        FindingSource::CoverageGap => "coverage".to_string(),
        FindingSource::GitHubIssue => "triage".to_string(),
    });
    labels
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn extract_issue_number(url: &str) -> u64 {
    // URL format: https://github.com/org/repo/issues/123
    url.rsplit('/')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn finding() -> KaizenFinding {
        KaizenFinding {
            source: FindingSource::Comply,
            severity: FindingSeverity::High,
            category: "comply::CB-200".to_string(),
            message: "TDG grade below A".to_string(),
            file: Some("src/lib.rs".to_string()),
            auto_fixable: false,
            agent_fixable: true,
            fix_applied: false,
            agent_prompt: Some("Improve function quality".to_string()),
            suspiciousness_score: None,
            crate_name: None,
        }
    }

    /// GH-2736: `gh` refuses unknown labels, and then no issue was created and nothing failed.
    #[cfg(unix)]
    #[test]
    fn issues_get_only_labels_that_the_repository_has() {
        let folder = tempfile::tempdir().expect("folder");
        let script = folder.path().join("gh.sh");
        std::fs::write(
            &script,
            "case \"$1\" in label) printf 'Kaizen\\nbug\\n';; *) echo \"$*\" >> calls; \
             echo >> count; [ $(wc -l < count) -lt 3 ] || { echo 'no more' >&2; exit 1; }; echo https://x/issues/7;; esac",
        )
        .expect("write");
        let gh = |_: &str| {
            let mut command = Command::new("sh");
            command.arg(&script);
            command
        };
        let finding = finding();
        let (refs, problem) = create_github_issues(folder.path(), &[&finding; 2], &gh);
        assert_eq!((refs.len(), refs[0].number, problem), (2, 7, None));
        let calls = std::fs::read_to_string(folder.path().join("calls")).expect("calls");
        assert!(
            calls.contains("--label kaizen") && !calls.contains("priority:"),
            "{calls}"
        );

        let (refs, problem) = create_github_issues(folder.path(), &[&finding; 2], &gh);
        assert!(refs.is_empty());
        let expected = "2 of 2 GitHub issues were not created: gh issue create failed: no more";
        assert_eq!(problem.as_deref(), Some(expected));
    }

    #[test]
    fn only_the_current_branch_is_pushed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (origin, work) = (dir.path().join("origin.git"), dir.path().join("work"));
        let git = |repo: &std::path::Path, args: &[&str]| {
            let git = git_command(repo).args(args).output().expect("git");
            assert!(git.status.success(), "git {args:?}: {git:?}");
            String::from_utf8_lossy(&git.stdout).trim().to_string()
        };
        git(
            dir.path(),
            &["init", "-q", "--bare", "--template=", "origin.git"],
        );
        git(&origin, &["config", "core.hooksPath", "hooks"]);
        git(dir.path(), &["init", "-q", "--template=", "work"]);
        for args in [
            &["symbolic-ref", "HEAD", "refs/heads/master"][..],
            &["config", "user.name", "t"],
            &["config", "user.email", "t@example.invalid"],
            &["config", "commit.gpgsign", "false"],
            &["config", "core.hooksPath", ".git/hooks"],
            &["remote", "add", "origin", "../origin.git"],
            &["commit", "-q", "--allow-empty", "-m", "first"],
            &["checkout", "-q", "--detach"],
        ] {
            git(&work, args);
        }
        let pushed = || git(&origin, &["for-each-ref", "--format=%(refname:short)"]);

        assert!(!push_changes(&work).expect("git runs"));
        assert_eq!(pushed(), "");
        git(&work, &["checkout", "-q", "-b", "topic"]);
        assert!(push_changes(&work).expect("git runs"));
        assert_eq!(pushed(), "topic");
    }

    #[test]
    fn test_truncate() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("exactly_ten", 11), "exactly_ten");
        assert_eq!(
            truncate("this is a long string that exceeds the limit", 20),
            "this is a long st..."
        );
        assert_eq!(
            truncate("— — — — —", 6),
            "— —...",
            "no cut inside a character"
        );
    }

    #[test]
    fn test_extract_issue_number() {
        assert_eq!(
            extract_issue_number("https://github.com/org/repo/issues/42"),
            42
        );
        assert_eq!(
            extract_issue_number("https://github.com/org/repo/issues/1234"),
            1234
        );
        assert_eq!(extract_issue_number("not-a-url"), 0);
        assert_eq!(extract_issue_number(""), 0);
    }

    #[test]
    fn test_severity_to_labels() {
        let labels = severity_to_labels(FindingSeverity::Critical, FindingSource::Clippy);
        assert!(labels.contains(&"kaizen".to_string()));
        assert!(labels.contains(&"priority:critical".to_string()));
        assert!(labels.contains(&"clippy".to_string()));

        let labels = severity_to_labels(FindingSeverity::Low, FindingSource::Defects);
        assert!(labels.contains(&"priority:low".to_string()));
        assert!(labels.contains(&"defect".to_string()));
    }

    #[test]
    fn test_format_issue_body() {
        let finding = finding();
        let body = format_issue_body(&finding);
        assert!(body.contains("**Severity**: High"));
        assert!(body.contains("**File**: `src/lib.rs`"));
        assert!(body.contains("TDG grade below A"));
        assert!(body.contains("Improve function quality"));
        assert!(body.contains("pmat kaizen"));
    }
}
