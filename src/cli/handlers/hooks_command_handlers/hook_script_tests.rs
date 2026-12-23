//! The generated hooks, run against stand-ins for `pmat` and `bashrs`.
//!
//! The status of `pmat … | sed` is that of `sed`: a `pmat` that failed was a passed check.

use super::command_dispatch::run_verdict;
use super::tdg_hooks::install_tdg_pre_commit_hook;
use super::types::HookRunResult;
use super::HooksCommand;
use crate::tdg::hooks_cache::CacheResult;
use crate::tdg::hooks_config::{EnforcementMode, TdgHooksConfig};
use std::path::Path;
use std::process::Command;

/// Logs its arguments. The command that `FAIL` names says `SAYS` and fails.
const PMAT: &str = r#"#!/bin/sh
echo "$*" >> "$PMAT_LOG"
case "$*" in
    *"$FAIL"*) echo "${SAYS:-Error: cannot parse}"; exit 5 ;;
    "analyze satd") echo "Total violations: 0" ;;
esac
"#;

const BASHRS: &str = "#!/bin/sh\necho \"Summary: ${SHELL_ERRORS:-0} error(s), 0 warning(s)\"\n";

const PASSED: &str = "All quality gates passed";

/// After a blocked commit the hook recommended `tdg baseline update --output`, which is refused.
#[test]
fn the_command_that_the_hook_recommends_is_accepted() {
    let hook = include_str!("../../../../templates/hooks/pre-commit-tdg.sh");
    let advice = hook
        .lines()
        .find_map(|line| line.trim().strip_prefix("echo \"     pmat "));
    let command = advice.expect("a command").replace('\\', "");
    let refused = crate::cli::readme_commands_tests::refused_commands(&format!("`pmat {command}`"));
    assert_eq!(refused, Vec::<String>::new());
}

fn sh(dir: &Path, script: &str) {
    let mut bash = Command::new("bash");
    bash.args(["-c", script]).current_dir(dir);
    assert!(bash.status().expect("bash").success(), "{script}");
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).expect(name);
}

/// A project with one committed Python file and those stand-ins; nothing is staged.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(dir.path().join("bin")).expect("bin");
    write(dir.path(), "bin/pmat", PMAT);
    write(dir.path(), "bin/bashrs", BASHRS);
    write(dir.path(), "a.py", "x = 1\n");
    // The developer may sign every commit, or have hooks for every repository.
    let commit = "git -c user.name=t -c user.email=t@example.com -c commit.gpgsign=false \
                  -c core.hooksPath=.git/hooks commit -q -m base";
    let repo = format!("chmod +x bin/* && git init -q --template= && git add a.py && {commit}");
    sh(dir.path(), &repo);
    dir
}

/// The same with the hook of `pmat hooks install`.
fn project_with_hook() -> tempfile::TempDir {
    let dir = project();
    let hook = HooksCommand::new(dir.path().to_path_buf(), dir.path().join("pmat.toml"));
    let checks = hook.generate_quality_checks();
    let hook = format!("{}{checks}", hook.generate_hook_header());
    write(dir.path(), "pre-commit", &hook);
    dir
}

/// The same with the hook of `pmat hooks install --tdg-enforcement`.
fn project_with_tdg_hook(mode: EnforcementMode) -> tempfile::TempDir {
    let dir = project();
    let mut config = TdgHooksConfig::default();
    config.quality_gates.mode = mode;
    config.baseline.baseline_path = "baseline.json".to_string();
    write(dir.path(), "baseline.json", "{}");
    install_tdg_pre_commit_hook(dir.path(), &config, false).expect("hook");
    dir
}

/// Exit code and output of the hook, and the `pmat` commands it ran.
fn run(dir: &Path, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
    write(dir, "pmat.log", "");
    let path = std::env::var("PATH").unwrap_or_default();
    let hook = Command::new("bash")
        .arg("pre-commit")
        .current_dir(dir)
        .env("PATH", format!("{}:{path}", dir.join("bin").display()))
        .env("PMAT_LOG", dir.join("pmat.log"))
        .env("PMAT_MAX_SATD_COMMENTS", "5")
        .env("FAIL", "nothing")
        .envs(env.iter().copied())
        .output()
        .expect("hook");
    let text = String::from_utf8_lossy(&hook.stdout).into_owned();
    let log = std::fs::read_to_string(dir.join("pmat.log")).expect("log");
    (hook.status.code(), text, log)
}

/// What `pmat hooks run` makes of it. It said "All pre-commit checks passed" for every exit code 0.
fn verdict(code: Option<i32>, text: &str) -> CacheResult {
    run_verdict(&HookRunResult {
        success: code == Some(0),
        checks_passed: 0,
        checks_failed: text.matches("❌").count(),
        output: text.to_string(),
    })
}

#[test]
fn a_check_that_pmat_could_not_make_has_not_passed() {
    let dir = project_with_hook();
    sh(dir.path(), "echo 'x = 2' > a.py && git add a.py");
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(0));
    assert!(text.contains(PASSED), "{text}");
    assert_eq!(verdict(code, &text), CacheResult::Pass, "{text}");

    for (fail, check) in [("complexity", "Complexity"), ("satd", "SATD")] {
        let (code, text, _) = run(dir.path(), &[("FAIL", fail)]);
        assert_eq!(code, Some(0));
        let not_measured = format!("{check} check... ⚠️  not measured");
        assert!(text.contains(&not_measured), "{text}");
        assert!(text.contains("Error: cannot parse"), "{text}");
        assert!(!text.contains(PASSED), "{text}");
        assert_eq!(verdict(code, &text), CacheResult::Warn, "{text}");

        let strict = [("FAIL", fail), ("PMAT_HOOKS_STRICT", "1")];
        let (code, text, _) = run(dir.path(), &strict);
        assert_eq!(code, Some(1));
        assert_eq!(verdict(code, &text), CacheResult::Fail, "{text}");
    }
}

/// `hooks run --all-files` said "Mode: All files", and the hook looked at the staged ones.
#[test]
fn all_files_are_checked_when_asked() {
    let dir = project_with_hook();
    let (_, text, log) = run(dir.path(), &[]);
    assert!(text.contains("no source files staged"), "{text}");
    assert!(!log.contains("--file"), "{log}");

    let (code, _, log) = run(dir.path(), &[("PMAT_HOOKS_ALL_FILES", "1")]);
    assert_eq!(code, Some(0));
    assert!(
        log.contains("analyze complexity --file a.py --max-cyclomatic"),
        "{log}"
    );
}

/// In warning mode a regression was announced as "No quality regressions detected".
#[test]
fn the_tdg_hook_reports_a_finding_in_every_mode() {
    let findings = [
        ("check-regression", "Quality regression detected"),
        ("check-quality", "Quality violations detected"),
    ];
    for (mode, code) in [(EnforcementMode::Strict, 1), (EnforcementMode::Warning, 0)] {
        let dir = project_with_tdg_hook(mode);
        let (passed, text, _) = run(dir.path(), &[]);
        assert_eq!(passed, Some(0));
        assert!(text.contains(PASSED), "{text}");

        for (command, finding) in findings {
            let (found, text, _) = run(dir.path(), &[("FAIL", command), ("SAYS", finding)]);
            assert_eq!(found, Some(code), "{text}");
            assert!(text.contains(&format!("{finding} - commit")), "{text}");
            assert!(!text.contains(PASSED), "{text}");

            let (failed, text, _) = run(dir.path(), &[("FAIL", command)]);
            assert_eq!(failed, Some(code), "{text}");
            assert!(
                text.contains("could not check this (exit code 5)"),
                "{text}"
            );
            assert!(!text.contains(PASSED), "{text}");
        }
    }
}

/// A staged file is always tracked, so no file was new; and "10 error(s)" contains "0 error(s)".
#[test]
fn the_tdg_hook_refuses_a_new_file_that_is_too_long_and_a_faulty_script() {
    let dir = project_with_tdg_hook(EnforcementMode::Strict);
    write(dir.path(), "a.sh", "echo a\n");
    sh(dir.path(), "git add a.sh");
    assert_eq!(run(dir.path(), &[]).0, Some(0));
    let (code, text, _) = run(dir.path(), &[("SHELL_ERRORS", "10")]);
    assert_eq!(code, Some(1), "{text}");

    write(dir.path(), "new.rs", &"// a line\n".repeat(501));
    sh(dir.path(), "git add new.rs");
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("New file exceeds 500 lines: new.rs"),
        "{text}"
    );
}
