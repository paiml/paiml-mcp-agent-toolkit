//! Hooks in a folder that several repositories share, `core.hooksPath` (GH-2729).

use super::*;

const OWN: &str = "#!/bin/sh\n# runs before PMAT does\nexit 0\n";

/// GH-2729: the scores joined `.git/hooks`, found nothing and took points off.
#[tokio::test]
async fn the_scores_find_the_hooks_that_git_runs() {
    use crate::services::popper_score::scorers::HistoricalIntegrityScorer;
    use crate::services::popper_score::PopperScorer;
    use crate::services::repo_score::scorers::{PrecommitScorer, Scorer, ScorerConfig};

    let (_tmp, projects, shared) = repo_with_shared_hooks();
    let mut before = Vec::new();
    for hooked in [false, true] {
        if hooked {
            for name in ["pre-commit", "commit-msg"] {
                write_hook(&shared.join(name), OWN, false).expect("a hook");
            }
        }
        for project in &projects {
            let config = ScorerConfig::default();
            let repo = PrecommitScorer::new().score(project, &config).await;
            let popper = HistoricalIntegrityScorer::new().score(project);
            before.push((
                repo.expect("a score").score,
                popper.expect("a score").earned,
            ));
        }
    }
    for (without, with) in [(before[0], before[2]), (before[1], before[3])] {
        assert_eq!(with.0, without.0 + 10.0, "repo-score: the hook is there");
        assert_eq!(with.1, without.1 + 1.0, "popper-score: commits are linted");
    }
}

#[test]
fn pmat_says_when_git_does_not_run_its_hooks() {
    let (_tmp, [main, linked], shared) = repo_with_shared_hooks();
    for project in [&main, &linked] {
        let note = unused_by_git(project).expect("git uses another folder");
        assert!(note.contains(&shared.display().to_string()), "{note}");
    }
    let own = main.join(".git").join("hooks").display().to_string();
    let git = super::super::git_snapshot::git_command(&main)
        .args(["config", "core.hooksPath", &own])
        .status();
    assert!(git.expect("git runs").success());
    assert_eq!(unused_by_git(&main), None);
    assert_eq!(unused_by_git(&linked), None);
}

#[test]
fn a_folder_inside_a_repository_has_no_hooks_of_its_own() {
    let (_tmp, [main, _], _) = repo_with_shared_hooks();
    let inner = main.join("inner");
    fs::create_dir(&inner).expect("mkdir");
    assert_eq!(active_hooks_dir(&inner), None);
    assert_eq!(unused_by_git(&inner), None);
}
