//! Regression tests: TDG must not depend on the caller's working directory.
//!
//! Round-3 defect: `is_file_git_tracked` ran `git log --oneline -1 -- <path>`
//! with no `-C`, so git resolved the repository from the PROCESS CWD. Running
//! `pmat analyze tdg -p <repo>` from anywhere outside `<repo>` made git exit
//! 128, the committed file was classified as untracked, and the
//! Known-Defects-v2.1 auto-fail was silently disabled. Same file, same commit:
//! 0.0 / grade F from inside the repo vs 100.0 / grade A+ from `/tmp`.

use super::*;
// The git tri-state moved to the shared Known-Defects gate, which is now the
// single place both analyzers consult; the behaviour pinned here is unchanged.
use crate::tdg::critical_defect_gate::is_file_git_tracked;
use std::process::Command;

/// Returns true when a usable `git` binary is present.
fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Create a git repository containing one committed file; returns its path.
fn init_repo_with_commit(dir: &Path) -> PathBuf {
    let file = dir.join("tracked.rs");
    fs::write(&file, "pub fn f() -> i32 { 1 }\n").expect("write fixture");
    let run = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("git must run");
    };
    run(&["init", "-q"]);
    run(&["config", "user.email", "t@example.com"]);
    run(&["config", "user.name", "t"]);
    run(&["add", "-A"]);
    run(&["commit", "-qm", "init", "--no-verify"]);
    file
}

#[test]
fn test_git_tracked_does_not_depend_on_process_cwd() {
    if !git_available() {
        return;
    }
    let temp = tempfile::tempdir().expect("tempdir");
    let file = init_repo_with_commit(temp.path());

    // The test process CWD is the pmat repo, i.e. a DIFFERENT repository from
    // the fixture. Pre-fix this returned false (git: "not a git repository" /
    // "outside repository"), which is exactly how the grade came to depend on
    // the caller's CWD.
    assert!(
        is_file_git_tracked(&file),
        "a committed file must read as tracked no matter which directory pmat was invoked from"
    );
}

#[test]
fn test_untracked_file_still_reads_as_untracked() {
    if !git_available() {
        return;
    }
    let temp = tempfile::tempdir().expect("tempdir");
    init_repo_with_commit(temp.path());

    // Issue #279's escape hatch must survive the fix: a brand-new file with no
    // commit is still "untracked" so it is not auto-failed.
    let fresh = temp.path().join("fresh.rs");
    fs::write(&fresh, "pub fn g() -> i32 { 2 }\n").expect("write fixture");
    assert!(
        !is_file_git_tracked(&fresh),
        "an uncommitted file must still read as untracked (issue #279)"
    );
}

#[test]
fn test_critical_defect_grade_is_cwd_independent() {
    if !git_available() {
        return;
    }
    let temp = tempfile::tempdir().expect("tempdir");
    let dir = temp.path();
    let file = dir.join("bad.rs");
    fs::write(
        &file,
        "pub fn boom(v: Vec<i32>) -> i32 {\n    let x: Option<i32> = v.first().copied();\n    x.unwrap()\n}\n",
    )
    .expect("write fixture");
    let run = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("git must run");
    };
    run(&["init", "-q"]);
    run(&["config", "user.email", "t@example.com"]);
    run(&["config", "user.name", "t"]);
    run(&["add", "-A"]);
    run(&["commit", "-qm", "init", "--no-verify"]);

    let analyzer = TdgAnalyzerAst::new().expect("analyzer");
    let source = fs::read_to_string(&file).expect("read fixture");
    let score = analyzer
        .analyze_source(&source, Language::Rust, Some(file.clone()))
        .expect("analysis");

    // The unwrap() is a critical defect in a COMMITTED file, so it must be
    // detected and left un-waived even though the test process runs from a
    // different repository. The `0.0 / F` this used to assert was the old way
    // of expressing the auto-fail; the gate is now `CriticalDefectGate` and the
    // score carries a graduated penalty, so the CWD-independent property to pin
    // here is the DETECTION, not a particular magic score.
    assert_eq!(score.critical_defects_count, 1);
    assert!(
        score.has_critical_defects,
        "committed file with a critical defect must be flagged from any CWD"
    );
    assert!(
        score.critical_defects_suppressed.is_none(),
        "a committed file is not eligible for the #279 waiver from any CWD"
    );
    assert!(
        score.total < 70.0,
        "a critical defect must still cap the score below B-: got {}",
        score.total
    );
}

/// The same independence, one layer down: TDG must not depend on the caller's
/// HOME either.
///
/// `with_storage` routes every invocation to `$HOME/.pmat/tdg-{warm,cold}.db`
/// via `TieredStorageFactory::create_default` (storage_impl_queries.rs:151),
/// regardless of which project it is analysing. Two projects share one pair of
/// SQLite files, and so do two concurrent test fixtures — the fixture isolates
/// the INPUT and not the STORE.
///
/// That is what failed `ci / coverage` on PR #1021: one of 20,394 tests died on
/// "Error code 5: The database file is locked" because the twelve
/// `sarif_format_fidelity` tests contended on a single file while each believed
/// its own `TempDir` had isolated it. Under llvm-cov the suite runs ~7x slower,
/// which widened the window enough to make it certain rather than rare.
///
/// Asserts BOTH directions: the chosen root owns the database, and a second
/// unrelated root owns its OWN. A fix that merely relocated the global file
/// would satisfy the first assertion and fail the second.
#[test]
fn storage_is_scoped_to_the_project_not_the_home_directory() {
    let a = tempfile::TempDir::new().expect("temp dir a");
    let b = tempfile::TempDir::new().expect("temp dir b");

    let _a = TdgAnalyzerAst::with_storage_at(crate::tdg::TdgConfig::default(), a.path())
        .expect("analyzer for root a");
    let _b = TdgAnalyzerAst::with_storage_at(crate::tdg::TdgConfig::default(), b.path())
        .expect("analyzer for root b");

    for root in [a.path(), b.path()] {
        assert!(
            root.join(".pmat").join("tdg-warm.db").is_file(),
            "each project root must own its cache; {} has none",
            root.display()
        );
    }
}

/// `pmat tdg -p <file>` is legal, so the cache root must resolve to a directory.
///
/// `TieredStore` joins `.pmat/tdg-warm.db` onto whatever root it is handed. Hand
/// it a FILE and the result is a path whose parent is a file, which
/// `create_dir_all` refuses — so scoping the cache to the project broke every
/// single-file invocation until the path was resolved to its container. Caught
/// by `test_tdg_command_sarif_on_a_file_is_a_sarif_document` on CI across three
/// feature legs; pinned directly here so the property has a test that names it.
#[test]
fn a_single_file_target_caches_in_its_containing_directory() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let file = dir.path().join("target.rs");
    std::fs::write(&file, "pub fn f() {}\n").expect("write target");

    TdgAnalyzerAst::with_storage_at(crate::tdg::TdgConfig::default(), &file)
        .expect("analysing a single file must not fail on cache setup");

    assert!(
        dir.path().join(".pmat").join("tdg-warm.db").is_file(),
        "cache must land beside the file, in {}",
        dir.path().display()
    );
    assert!(
        !file.join(".pmat").exists(),
        "cache must not be nested under the file itself"
    );
}

/// Comments per line of an empty file was 0/0, and `NaN.min(10.0)` is 10.0: all points for the
/// documentation, and with them 100, A+.
#[cfg(feature = "c-ast")]
#[test]
fn an_empty_c_file_gets_no_points_for_its_documentation() {
    let analyzer = TdgAnalyzerAst::new().expect("analyzer");
    for (source, points) in [("", 0.0), ("// a\n// b\n", 10.0)] {
        let score = analyzer
            .analyze_source(source, crate::tdg::Language::C, None)
            .expect("score");
        assert_eq!(score.doc_coverage, points, "{source:?}");
    }
}
