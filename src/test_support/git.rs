//! A git repository for a test.

use std::path::Path;

/// What `git args` prints in `dir`, without the last line break. A failure of git fails the test.
///
/// The identity is fixed. The developer may sign every commit or have hooks for every
/// repository, and neither may reach the test.
pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
    let mut git = crate::services::git_snapshot::git_command(dir);
    git.env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    for setting in [
        "user.name=t",
        "user.email=t@example.invalid",
        "commit.gpgsign=false",
        "core.hooksPath=.git/hooks",
    ] {
        git.args(["-c", setting]);
    }
    let out = git.args(args).output().expect("git runs");
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?} failed: {errors}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}
