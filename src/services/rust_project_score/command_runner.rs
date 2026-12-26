#![cfg_attr(coverage_nightly, coverage(off))]
//! Runs `cargo mutants` and reads its result.

use std::path::Path;
use std::process::Command;

/// Run `cargo mutants` and return the share of mutants that a test caught. `None` if it is
/// not installed or did not finish, as when the tests fail without a mutant.
pub(crate) fn caught_mutants(project_path: &Path) -> Option<f64> {
    let mut mutants = Command::new("cargo");
    let mutants = mutants.args(["mutants", "--no-times"]);
    let output = mutants.current_dir(project_path).output().ok()?;
    share_of_caught(&String::from_utf8_lossy(&output.stdout))
}

/// Read the last line of `cargo mutants`: `14 mutants tested: 2 missed, 11 caught, 1 unviable`.
fn share_of_caught(stdout: &str) -> Option<f64> {
    let summary = |line: &&str| line.contains("mutants tested") || line.contains("mutant tested");
    let (_, counts) = stdout.lines().rev().find(summary)?.split_once(": ")?;
    let count = |outcome: &str| -> f64 {
        let mut counts = counts.split(", ").filter_map(|c| c.trim().split_once(' '));
        let found = counts.find(|(_, name)| name.starts_with(outcome));
        found.and_then(|(n, _)| n.parse().ok()).unwrap_or(0.0)
    };
    // A mutant that ran into the time limit was noticed too.
    let caught = count("caught") + count("timeout");
    let all = caught + count("missed");
    (all > 0.0).then(|| caught / all)
}

#[cfg(test)]
mod mutants_tests {
    use super::*;

    /// The number of all mutants was taken for the caught ones, and without a run there
    /// were half of the points (GH-2725).
    #[test]
    fn the_share_comes_from_the_summary() {
        let run = "Found 14 mutants to test\nMISSED a.rs:1: replace f with ()\n\
                   14 mutants tested: 2 missed, 6 caught, 6 unviable\n";
        assert_eq!(share_of_caught(run), Some(0.75));
        let timeouts = "3 mutants tested in 5s: 1 missed, 1 caught, 1 timeouts\n";
        assert_eq!(share_of_caught(timeouts), Some(2.0 / 3.0));
        assert_eq!(share_of_caught("1 mutant tested: 1 unviable\n"), None);
        assert_eq!(share_of_caught("error: no such command: `mutants`\n"), None);
    }
}
