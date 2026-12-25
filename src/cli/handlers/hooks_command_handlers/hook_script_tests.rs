//! The generated hooks, run against stand-ins for `pmat` and `bashrs`.
//!
//! The status of `pmat … | sed` is that of `sed`: a `pmat` that failed was a passed check.

use super::command_dispatch::{cache_with, pmat_settings, run_verdict, update_hooks_cache};
use super::tdg_hooks::{install_tdg_post_commit_hook, install_tdg_pre_commit_hook};
use super::types::HookRunResult;
use super::HooksCommand;
use crate::services::agent_context::function_index::GIT_DISCOVERY_ENV;
use crate::tdg::hooks_cache::{CacheCheckResult, CacheResult, HooksCacheManager};
use crate::tdg::hooks_config::{EnforcementMode, TdgHooksConfig};
use std::path::Path;
use std::process::Command;

/// Logs its arguments. The command that `FAIL` names says `SAYS` and fails.
const PMAT: &str = r#"#!/bin/sh
printf "%s\n" "$*" >> "$PMAT_LOG"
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

/// `bash` in `dir`. A git hook that runs the tests names its own repository in the environment.
fn bash_in(dir: &Path) -> Command {
    let mut bash = Command::new("bash");
    for var in GIT_DISCOVERY_ENV {
        bash.env_remove(var);
    }
    bash.current_dir(dir);
    bash
}

fn sh(dir: &Path, script: &str) {
    let mut bash = bash_in(dir);
    bash.args(["-c", script]);
    assert!(bash.status().expect("bash").success(), "{script}");
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).expect(name);
}

/// What rustup runs as `rustfmt` and `cargo` without the component: nothing is checked.
const NO_RUSTFMT: &str = "#!/bin/sh\necho \"error: 'cargo-fmt' is not installed\" >&2\nexit 1\n";

/// Installs a program. The shell writes it: one that this process wrote can be busy.
fn install(dir: &Path, name: &str, text: &str) {
    write(dir, "program", text);
    sh(
        dir,
        &format!("cp program bin/{name} && chmod +x bin/{name} && rm program"),
    );
}

/// A commit. The developer may sign every commit, or have hooks for every repository.
const COMMIT: &str = "git -c user.name=t -c user.email=t@example.com -c commit.gpgsign=false \
                      -c core.hooksPath=.git/hooks commit -q -m base";

/// A project with one committed Python file and those stand-ins; nothing is staged.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(dir.path().join("bin")).expect("bin");
    install(dir.path(), "pmat", PMAT);
    install(dir.path(), "bashrs", BASHRS);
    write(dir.path(), "a.py", "x = 1\n");
    let repo = format!("git init -q --template= && git add a.py && {COMMIT}");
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

/// `PATH` without the folders that hold `tool`.
fn path_without(tool: &str) -> String {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let folders = std::env::split_paths(&path).filter(|folder| !folder.join(tool).exists());
    let path = std::env::join_paths(folders).expect("PATH");
    path.to_string_lossy().into_owned()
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
    let hook = bash_in(dir)
        .arg("pre-commit")
        .env_remove("PMAT_HOOKS_STRICT")
        .env_remove("PMAT_HOOKS_ALL_FILES")
        .env_remove("PMAT_PRECOMMIT_EXCLUDE_DIRS")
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
    for (mode, code, judged) in [
        (EnforcementMode::Strict, 1, CacheResult::Fail),
        (EnforcementMode::Warning, 0, CacheResult::Warn),
    ] {
        let dir = project_with_tdg_hook(mode);
        let (passed, text, _) = run(dir.path(), &[]);
        assert_eq!(passed, Some(0));
        assert!(text.contains(PASSED), "{text}");
        assert_eq!(verdict(passed, &text), CacheResult::Pass, "{text}");

        for (command, finding) in findings {
            let (found, text, _) = run(dir.path(), &[("FAIL", command), ("SAYS", finding)]);
            assert_eq!(found, Some(code), "{text}");
            assert!(text.contains(&format!("{finding} - commit")), "{text}");
            assert!(!text.contains(PASSED), "{text}");
            assert_eq!(verdict(found, &text), judged, "{text}");

            let (failed, text, _) = run(dir.path(), &[("FAIL", command)]);
            assert_eq!(failed, Some(code), "{text}");
            assert!(
                text.contains("could not check this (exit code 5)"),
                "{text}"
            );
            assert!(!text.contains(PASSED), "{text}");
            assert_eq!(verdict(failed, &text), judged, "{text}");
        }
    }
}

/// `hooks run` said "All pre-commit checks passed" for scripts that nothing had looked at.
#[test]
fn scripts_without_bashrs_are_not_checked_and_that_is_said() {
    let dir = project_with_tdg_hook(EnforcementMode::Strict);
    write(dir.path(), "a.sh", "echo a\n");
    sh(dir.path(), "git add a.sh && rm bin/bashrs");
    let path = format!("{}/bin:{}", dir.path().display(), path_without("bashrs"));
    let (code, text, _) = run(dir.path(), &[("PATH", &path)]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("shell files are not checked"), "{text}");
    assert_eq!(verdict(code, &text), CacheResult::Warn, "{text}");
}

/// Every language had to have B+, whatever the settings said.
#[tokio::test]
async fn the_grades_of_the_settings_reach_the_check() {
    let dir = project();
    let install = |grades: &str| {
        let settings = format!("[quality_gates]\nrust_min_grade = 'A'\n[baseline]\nbaseline_path = 'baseline.json'\n[quality_gates.min_grades]\n{grades}\n");
        write(dir.path(), ".pmat/tdg-rules.toml", &settings);
        super::tdg_hooks::install_tdg_hooks_in(dir.path(), dir.path(), true)
    };
    std::fs::create_dir(dir.path().join(".pmat")).expect(".pmat");
    write(dir.path(), "baseline.json", "{}");
    install("python = 'B'").await.expect("installed");
    let (code, text, log) = run(dir.path(), &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(log.contains("--min-grade B+,python=B,rust=A"), "{log}");

    for wrong in ["cobol = 'B'", "python = 'E'"] {
        let refusal = install(wrong).await.expect_err(wrong);
        assert!(refusal.to_string().contains("tdg-rules.toml"), "{refusal}");
    }
}

/// Nor with the checks switched off in `.pmat/tdg-rules.toml`.
#[test]
fn a_hook_that_is_switched_off_has_checked_nothing() {
    let dir = project_with_tdg_hook(EnforcementMode::Disabled);
    let (code, text, log) = run(dir.path(), &[]);
    assert_eq!((code, log.as_str()), (Some(0), ""), "{text}");
    assert_eq!(verdict(code, &text), CacheResult::Warn, "{text}");
}

/// Without pmat nothing is checked. `[hooks] strict` let that commit through outside of Rust.
#[test]
fn without_pmat_a_strict_hook_refuses_and_the_other_says_so() {
    let dir = project_with_hook();
    sh(dir.path(), "rm bin/pmat");
    let path = path_without("pmat");
    let (code, text, _) = run(dir.path(), &[("PATH", &path)]);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(verdict(code, &text), CacheResult::Warn, "{text}");

    let strict = [("PATH", path.as_str()), ("PMAT_HOOKS_STRICT", "1")];
    let (code, text, _) = run(dir.path(), &strict);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("commit refused"), "{text}");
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

/// A name with a space fell into two that do not exist, and git writes `ö` as `\303\266`.
#[test]
fn files_with_unusual_names_are_checked_too() {
    let dir = project_with_tdg_hook(EnforcementMode::Strict);
    for name in ["my file", "größe"] {
        write(dir.path(), &format!("{name}.sh"), "echo a\n");
        sh(dir.path(), "git add '*.sh'");
        let (code, text, _) = run(dir.path(), &[("SHELL_ERRORS", "1")]);
        assert_eq!(code, Some(1), "{text}");
        assert!(text.contains(&format!("errors in {name}.sh")), "{text}");
        sh(dir.path(), "git rm -q --cached '*.sh'");

        let long = format!("{name}.rs");
        write(dir.path(), &long, &"// a line\n".repeat(501));
        sh(dir.path(), "git add '*.rs'");
        let (code, text, _) = run(dir.path(), &[]);
        assert_eq!(code, Some(1), "{text}");
        assert!(text.contains(&format!("500 lines: {long}")), "{text}");
        sh(dir.path(), "git rm -q --cached '*.rs'");
    }

    let dir = project_with_hook();
    write(dir.path(), "größe.py", "x = 1\n");
    sh(dir.path(), "git add größe.py");
    for all_files in ["0", "1"] {
        let (_, _, log) = run(dir.path(), &[("PMAT_HOOKS_ALL_FILES", all_files)]);
        assert!(log.contains("complexity --file größe.py"), "{log}");
    }
}

/// git wrote such a name in quotes, and no file has that name.
#[test]
fn files_with_a_quote_or_a_backslash_in_the_name_are_checked_too() {
    for name in ["it's \"it\"", "a\\b"] {
        let dir = project_with_tdg_hook(EnforcementMode::Strict);
        write(dir.path(), &format!("{name}.sh"), "echo a\n");
        write(
            dir.path(),
            &format!("{name}.rs"),
            &"// a line\n".repeat(501),
        );
        sh(dir.path(), "git add '*.sh' '*.rs'");
        let (code, text, _) = run(dir.path(), &[]);
        assert_eq!(code, Some(1), "{text}");
        let long = format!("500 lines: {name}.rs");
        assert!(text.contains(&long), "{text}");
        sh(dir.path(), "git rm -q --cached '*.rs'");
        let (code, text, _) = run(dir.path(), &[("SHELL_ERRORS", "1")]);
        assert_eq!(code, Some(1), "{text}");
        assert!(text.contains(&format!("errors in {name}.sh")), "{text}");

        let dir = project_with_hook();
        write(dir.path(), &format!("{name}.py"), "x = 1\n");
        sh(dir.path(), "git add '*.py'");
        let (_, _, log) = run(dir.path(), &[]);
        assert!(log.contains(&format!("--file {name}.py")), "{log}");
    }
}

/// Says what is in the folder that it runs in.
const PMAT_THAT_READS: &str = r#"#!/bin/sh
printf "%s\n" "$* sees $(cat a.py) and $(ls new.py 2>&1)" >> "$PMAT_LOG"
[ "$*" != "analyze satd" ] || echo "Total violations: 0"
"#;

/// The hooks read the files as they are in the folder: a finding that was staged and then
/// corrected got through, and a file that is not part of the commit stopped it.
#[test]
fn the_staged_version_is_checked() {
    let staged = project_with_hook();
    let tdg = project_with_tdg_hook(EnforcementMode::Strict);
    for (dir, checks) in [
        (&staged, ["analyze complexity", "analyze satd"]),
        (&tdg, ["tdg check-regression", "tdg check-quality"]),
    ] {
        install(dir.path(), "pmat", PMAT_THAT_READS);
        sh(dir.path(), "echo staged > a.py && git add a.py");
        sh(dir.path(), "echo later > a.py && echo new > new.py");
        let (code, text, log) = run(dir.path(), &[]);
        assert_eq!(code, Some(0), "{text}");
        for check in checks {
            let line = log.lines().find(|line| line.starts_with(check));
            let line = line.expect(check);
            assert!(line.contains(" sees staged and "), "{line}");
            assert!(!line.ends_with(" and new.py"), "{line}");
        }
        let left = std::fs::read_to_string(dir.path().join("a.py")).expect("read");
        assert_eq!(left, "later\n", "the hook leaves the folder alone");
    }
    let (_, _, log) = run(staged.path(), &[("PMAT_HOOKS_ALL_FILES", "1")]);
    assert!(log.contains(" sees later and new.py"), "{log}");
}

/// The baseline had files that were in no commit yet, and later they were not new.
#[test]
fn the_baseline_is_that_of_the_commit() {
    let dir = project();
    install(dir.path(), "pmat", PMAT_THAT_READS);
    let mut config = TdgHooksConfig::default();
    config.baseline.baseline_path = "baseline.json".to_string();
    install_tdg_post_commit_hook(dir.path(), &config, false).expect("hook");
    sh(dir.path(), "mv post-commit pre-commit");
    sh(
        dir.path(),
        "echo staged > a.py && git add a.py && echo b > new.py",
    );
    let (code, text, log) = run(dir.path(), &[]);
    assert_eq!(code, Some(0), "{text}");
    let baseline = dir.path().join("baseline.json");
    let update = format!("--baseline {} --path .", baseline.display());
    assert!(log.contains(&update), "{log}");
    assert!(log.contains(" sees x = 1 and "), "{log}");
    assert!(!log.contains(" and new.py"), "{log}");
    assert!(text.contains("Baseline updated"), "{text}");
}

/// The same for the checks that the TDG hook makes itself.
#[test]
fn the_tdg_hook_reads_staged_scripts_and_line_counts() {
    let dir = project_with_tdg_hook(EnforcementMode::Strict);
    install(
        dir.path(),
        "bashrs",
        "#!/bin/sh\necho \"Summary: $(grep -c bad \"$2\") error(s), 0 warning(s)\"\n",
    );
    write(dir.path(), "a.sh", "bad\n");
    sh(dir.path(), "git add a.sh && echo good > a.sh");
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("errors in a.sh"), "{text}");

    sh(dir.path(), "git add a.sh && echo bad > a.sh");
    write(dir.path(), "new.rs", &"// a line\n".repeat(501));
    sh(dir.path(), "git add new.rs && echo '// short' > new.rs");
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("500 lines: new.rs (501 lines)"), "{text}");
    sh(dir.path(), "git add new.rs");
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(0), "{text}");
}

/// A renamed file was in no list, whatever changed in it. It is not a new file either: a long
/// one may get another name.
#[test]
fn a_renamed_file_is_compared_with_the_old_one() {
    let dir = project_with_tdg_hook(EnforcementMode::Strict);
    let lines = |n: usize| "// a line\n".repeat(n);
    write(dir.path(), "short.rs", &lines(400));
    write(dir.path(), "long.rs", &format!("// long\n{}", lines(600)));
    write(dir.path(), "a.sh", "echo a\n");
    let commit = "git -c user.name=t -c user.email=t@example.com -c commit.gpgsign=false \
                  -c core.hooksPath=.git/hooks commit -q -m files";
    sh(dir.path(), &format!("git add '*.rs' a.sh && {commit}"));

    sh(
        dir.path(),
        "git mv long.rs 'a long one.rs' && git mv a.sh b.sh",
    );
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Linting: b.sh"), "{text}");
    let (code, text, _) = run(dir.path(), &[("SHELL_ERRORS", "1")]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("errors in b.sh"), "{text}");

    sh(dir.path(), "git mv short.rs other.rs");
    write(dir.path(), "other.rs", &lines(600));
    sh(dir.path(), "git add other.rs");
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("limit: other.rs (400 → 600"), "{text}");
    assert!(!text.contains("limit: a long one.rs"), "{text}");
}

/// The commit that creates the baseline skipped the checks that need none.
#[test]
fn the_first_commit_is_checked_as_far_as_possible() {
    let dir = project_with_tdg_hook(EnforcementMode::Strict);
    sh(dir.path(), "rm baseline.json");
    let (code, text, log) = run(dir.path(), &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Initial baseline created"), "{text}");
    assert!(!log.contains("check-"), "nothing to compare with: {log}");
    assert_eq!(verdict(code, &text), CacheResult::Warn, "{text}");

    let (code, text, _) = run(dir.path(), &[("FAIL", "baseline create")]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("Failed to create baseline"), "{text}");

    write(dir.path(), "new.rs", &"// a line\n".repeat(501));
    sh(dir.path(), "git add new.rs");
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("500 lines: new.rs"), "{text}");
}

/// `hooks run --cache --all-files` passed with the result for the staged files,
/// and a hook that was changed since kept its old result.
#[test]
fn a_cached_result_counts_for_the_same_files_and_the_same_hook() {
    let dir = project();
    sh(dir.path(), "git config core.hooksPath .git/hooks");
    let hit = |all_files: bool| {
        let cache = cache_with(dir.path(), all_files, "");
        matches!(cache.check(), Ok(CacheCheckResult::Hit { .. }))
    };
    let store = |all_files: bool| {
        let cache = cache_with(dir.path(), all_files, "");
        let stored = cache.update(CacheResult::Pass, std::collections::HashMap::new());
        stored.expect("stored");
    };
    cache_with(dir.path(), false, "").init().expect("cache");
    store(false);
    assert_eq!((hit(false), hit(true)), (true, false));
    store(true);
    assert_eq!((hit(false), hit(true)), (false, true));

    let hook = "mkdir -p .git/hooks && echo 'exit 1' > .git/hooks/pre-commit";
    sh(dir.path(), hook);
    assert!(!hit(true), "the hook is another one now");
}

/// The checks read the working tree. The key was the index only, so an edit that was not staged
/// and a new file got the result of the version before it.
#[test]
fn a_cached_result_is_not_for_files_that_changed_since() {
    let dir = project();
    let hit = || {
        let cache = cache_with(dir.path(), true, "");
        matches!(cache.check(), Ok(CacheCheckResult::Hit { .. }))
    };
    let store = |before: Option<String>| {
        let cache = cache_with(dir.path(), true, "");
        let before = before.or(cache.content_key());
        let time = std::time::Duration::default();
        update_hooks_cache(&cache, before, CacheResult::Pass, time, true);
    };
    cache_with(dir.path(), true, "").init().expect("cache");
    for (name, text) in [
        ("a.py", "x = 2\n"),
        ("a.py", "x = 3\n"),
        ("new.rs", "// a line\n"),
        ("new.rs", "// another line\n"),
        ("new.py", "# a line\n"),
        ("pmat.toml", "[hooks]\nstrict = true\n"),
    ] {
        store(None);
        assert!(hit(), "nothing has changed before {name}");
        write(dir.path(), name, text);
        assert!(!hit(), "{name} has another text: {text}");
    }

    let before = cache_with(dir.path(), true, "").content_key();
    write(dir.path(), "a.py", "x = 4\n");
    store(before);
    assert!(!hit(), "the file changed while the checks ran");
}

/// The hook checks what differs from the last commit. After `git reset --soft` that is more, with
/// the same index. What pmat writes in `.pmat` during a run is no change, in a repository that
/// does not ignore it either. And git does not say what changes in a repository inside this one.
#[test]
fn a_cached_result_is_for_the_same_commit_and_not_for_nested_repositories() {
    let dir = project();
    let key = || {
        cache_with(dir.path(), false, "")
            .content_key()
            .expect("key")
    };
    write(dir.path(), "new.py", "x = 1\n");
    sh(dir.path(), &format!("git add new.py && {COMMIT}"));
    let committed = key();
    sh(dir.path(), "mkdir .pmat && echo 1 > .pmat/clippy-receipt");
    assert_eq!(committed, key());
    sh(dir.path(), "git reset -q --soft HEAD~1");
    assert_ne!(committed, key());

    sh(dir.path(), "git clone -q . nested");
    assert_ne!(key(), key(), "a new repository");
    sh(
        dir.path(),
        "git add --no-warn-embedded-repo nested && echo 'x = 2' > nested/a.py",
    );
    assert_ne!(key(), key(), "a submodule with an edit");
}

/// The baseline of the TDG hook can be a file that git ignores, and a `PMAT_…` variable can make
/// the same hook strict.
#[test]
fn a_cached_result_is_for_the_same_baseline_and_settings() {
    let dir = project_with_tdg_hook(EnforcementMode::Strict);
    write(dir.path(), ".gitignore", "*\n");
    let hook = dir.path().join("pre-commit");
    let key = |settings: &str| {
        let cache = HooksCacheManager::new(dir.path()).for_run(&hook, false, settings);
        cache.content_key().expect("key")
    };
    let first = key("");
    assert_eq!(first, key(""));
    assert_ne!(first, key("PMAT_HOOKS_STRICT=1"));
    write(dir.path(), "baseline.json", "{\"files\": {}}");
    assert_ne!(first, key(""));

    let vars = [("PMAT_B", "1"), ("HOME", "/x"), ("PMAT_A", "2")];
    let settings = pmat_settings(vars.iter().map(|(name, value)| (name.into(), value.into())));
    assert_eq!(settings, "\"PMAT_A\"=\"2\"\n\"PMAT_B\"=\"1\"");
}

/// In a subfolder `hooks run --all-files` checked the files of that folder, and passed.
#[test]
fn hooks_run_starts_the_hook_at_the_root_of_the_repository() {
    let dir = project();
    let docs = dir.path().join("docs");
    std::fs::create_dir(&docs).expect("docs");
    write(
        dir.path(),
        "pre-commit",
        "echo \"all=$PMAT_HOOKS_ALL_FILES\"\npwd -P\n",
    );
    let hooks = HooksCommand::new(dir.path().to_path_buf(), dir.path().join("pmat.toml"));
    let root = dir.path().canonicalize().expect("root");
    for folder in [dir.path(), &docs] {
        let result = hooks.run_in(folder, true, false).expect("run");
        assert!(result.success, "{}", result.output);
        assert_eq!(result.output, format!("all=1\n{}\n", root.display()));
    }
}

/// `hooks refresh` does not touch the TDG hook, and was the advice for it.
#[test]
fn a_hook_without_a_mode_for_all_files_is_not_run_for_them() {
    let dir = project_with_tdg_hook(EnforcementMode::Strict);
    let hooks = HooksCommand::new(dir.path().to_path_buf(), dir.path().join("pmat.toml"));
    let advice = |hooks: &HooksCommand| {
        let result = hooks.run_in(dir.path(), true, false).expect("run");
        assert!(!result.success);
        result.output
    };
    assert!(advice(&hooks).contains("It has no mode for that"));

    write(
        dir.path(),
        "pre-commit",
        "# auto-managed by PMAT\n# DO NOT EDIT\n",
    );
    assert!(advice(&hooks).contains("pmat hooks refresh"));
}

/// Without the rustfmt component every Rust file was called badly formatted.
#[test]
fn a_file_is_only_called_badly_formatted_when_rustfmt_says_so() {
    let dir = project_with_tdg_hook(EnforcementMode::Strict);
    install(dir.path(), "rustfmt", NO_RUSTFMT);
    write(dir.path(), "new.rs", "// a line\n");
    sh(dir.path(), "git add new.rs");
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains("format of the staged files is not checked"),
        "{text}"
    );
    assert_eq!(verdict(code, &text), CacheResult::Warn, "{text}");

    let dir = project_with_hook();
    install(dir.path(), "cargo", NO_RUSTFMT);
    write(dir.path(), "Cargo.toml", "");
    write(dir.path(), "new.rs", "// a line\n");
    sh(dir.path(), "git add new.rs");
    let (code, text, _) = run(dir.path(), &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("could not check the format"), "{text}");
    assert!(text.contains("'cargo-fmt' is not installed"), "{text}");
    assert!(!text.contains("Unformatted"), "{text}");
}

/// Colours hid the line numbers of the change: no function was touched, and that is allowed.
#[test]
fn a_function_that_grew_is_found_with_colours_in_the_git_settings() {
    use crate::cli::handlers::hooks_command_handlers::hook_debt_scope;
    let small = "fn f(x: i32) -> i32 {\n    x\n}\n";
    let grown = "fn f(x: i32) -> i32 {\n    if x > 0 {\n        return 1;\n    }\n    if x > 1 {\n        return 2;\n    }\n    x\n}\n";
    let dir = crate::services::git_snapshot::repo_with_unusual_diffs("", small);
    write(dir.path(), "src/lib.rs", grown);
    sh(dir.path(), "git add -A");
    let limits = hook_debt_scope::DebtThresholds {
        max_cyclomatic: 2,
        max_cognitive: 100,
    };
    let file = Path::new("src/lib.rs");
    let verdict = hook_debt_scope::staged_verdict(dir.path(), file, limits);
    assert!(!verdict.expect("verdict").is_allowed());
}
