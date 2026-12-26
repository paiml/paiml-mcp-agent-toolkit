//! Two checkouts of one project share a target folder (#2767).

use super::*;

const GOOD: &str = "#[cfg(test)]\nmod t { #[test] fn t() {} }\n";
const DOES_NOT_COMPILE: &str = "#[cfg(test)]\nmod t { #[test] fn t() { let _: i32 = \"\"; } }\n";
const FAILS: &str = "#[cfg(test)]\nmod t { #[test] fn t() { assert_eq!(1, 2) } }\n";
/// While this test runs, `other` builds its test programs. Cargo has given up the
/// lock by then. The messages of this second cargo end up in the output of the first.
const BUILDS_ELSEWHERE: &str = r#"#[test]
fn t() {
    let get = |name| std::env::var_os(name).expect("set");
    let source = std::path::Path::new(&get("OTHER")).join("src/lib.rs");
    if let Ok(text) = std::fs::read(&source) {
        std::fs::write(source, text).expect("write"); // newer than the last build
    }
    let mut build = std::process::Command::new(get("CARGO"));
    build.args(["test", "--lib", "--no-run", "--message-format=json"]);
    assert!(build.current_dir(get("OTHER")).status().expect("cargo runs").success());
}
"#;
/// Names a file that does not exist, so cargo builds the package in every run.
const BUILD_SCRIPT: &str = "fn main() { println!(\"cargo:rerun-if-changed=missing\"); }\n";

impl Run {
    fn ok(&self) -> bool {
        self.output.status.success()
    }
}

const LINT: &[&str] = &["check", "--all-targets", "--message-format=json"];
const BUILD: &[&str] = &["test", "--lib", "--no-run", "--message-format=json"];
const TEST: &[&str] = &["test", "--lib", "--message-format=json"];

fn package(root: &Path, name: &str, more: &str, source: &str) {
    std::fs::create_dir_all(root.join("src")).expect("mkdir");
    let head = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    std::fs::write(root.join("Cargo.toml"), head + more).expect("write");
    std::fs::write(root.join("src/lib.rs"), source).expect("write");
}

/// Checkouts `ours` and `other` of the package `demo`; `ours` has the older files.
fn checkouts(ours: &str, other: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    for (name, source) in [("ours", ours), ("other", other)] {
        package(&dir.path().join(name), "demo", "\n[workspace]\n", source);
    }
    dir
}

fn cargo(dir: &Path, checkout: &str, args: &[&str]) -> Run {
    // The cargo that runs this test, not a wrapper with rules of its own.
    let program = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    super::cargo(
        Command::new(program)
            .args(args)
            .current_dir(dir.join(checkout))
            .env("OTHER", dir.join("other"))
            .env("CARGO_TARGET_DIR", dir.join("target")),
    )
    .expect("cargo runs")
}

/// The verdict on a checkout, and how often cargo ran for it.
fn verdict(dir: &tempfile::TempDir, checkout: &str, args: &[&str]) -> (bool, usize) {
    let mut runs = 0;
    let project = dir.path().join(checkout);
    let (ok, _) = OwnResults::of(&project).judge(|| {
        runs += 1;
        Ok(cargo(dir.path(), checkout, args))
    });
    (ok, runs)
}

#[test]
fn code_that_does_not_compile_is_red_after_a_green_build_elsewhere() {
    let dir = checkouts(DOES_NOT_COMPILE, GOOD);
    assert!(cargo(dir.path(), "other", LINT).ok());
    assert!(
        cargo(dir.path(), "ours", LINT).ok(),
        "cargo no longer does this"
    );
    assert!(!verdict(&dir, "ours", LINT).0);
}

#[test]
fn a_failing_test_is_red_after_a_green_run_elsewhere() {
    let dir = checkouts(FAILS, GOOD);
    assert!(cargo(dir.path(), "other", TEST).ok());
    assert!(verdict(&dir, "ours", BUILD).0);
    assert!(!verdict(&dir, "ours", TEST).0);
}

/// The second run takes the own result; after a build elsewhere it does not.
#[test]
fn an_own_result_is_built_only_once() {
    let dir = checkouts(GOOD, GOOD);
    let runs = |checkout: &str| verdict(&dir, checkout, LINT);
    assert_eq!([runs("ours"), runs("ours")], [(true, 1), (true, 1)]);
    assert_eq!([runs("other"), runs("ours")], [(true, 2), (true, 2)]);
    assert_eq!(runs("ours"), (true, 1));
}

/// Also when cargo's message lacks what we need to know.
#[test]
fn a_result_that_stays_foreign_is_not_a_pass() {
    let dir = tempfile::tempdir().expect("tempdir");
    let foreign = r#"{"reason":"compiler-artifact","package_id":"path+file:///x#demo@0.1.0","target":{"src_path":"/no/lib.rs"},"filenames":["/no/libdemo.rmeta"],"fresh":true}"#;
    let judge = |line: &str| {
        OwnResults::of(dir.path()).judge(|| {
            Ok(Run {
                output: Command::new("cargo").arg("--version").output()?,
                messages_end: 0,
                built: Vec::from_iter(Said::default().result_in(line.as_bytes())),
            })
        })
    };
    let (ok, text) = judge(foreign);
    assert!(!ok && text.contains("a result of /no/lib.rs that was not built here"));
    assert!(!judge(&foreign.replace("fresh", "new_name")).0);
    assert!(!judge(&foreign.replace("filenames", "new_name")).0);
    assert!(judge(&foreign.replace("path+file:///x", "registry+https://index")).0);
}

/// A worktree that builds into the target folder of the main checkout.
#[test]
fn a_result_in_our_own_target_folder_can_be_foreign_too() {
    let dir = checkouts(DOES_NOT_COMPILE, GOOD);
    let target = dir.path().join("ours/target");
    let target = ["--target-dir", target.to_str().expect("path")];
    let args = [LINT, &target].concat();
    assert!(cargo(dir.path(), "other", &args).ok());
    assert!(!verdict(&dir, "ours", &args).0);
}

#[test]
fn a_copy_of_the_record_proves_nothing_in_another_checkout() {
    let dir = checkouts(DOES_NOT_COMPILE, GOOD);
    assert!(verdict(&dir, "other", LINT).0);
    let record = |checkout: &str| dir.path().join(checkout).join(RECORD);
    std::fs::create_dir_all(dir.path().join("ours/.pmat")).expect("mkdir");
    std::fs::copy(record("other"), record("ours")).expect("copy");
    assert!(!verdict(&dir, "ours", LINT).0);
}

/// Cargo runs the test programs of a workspace one after the other.
#[test]
fn a_test_program_that_was_replaced_before_its_turn_does_not_count() {
    let dir = tempfile::tempdir().expect("tempdir");
    for (checkout, second) in [("ours", FAILS), ("other", GOOD)] {
        let root = dir.path().join(checkout);
        package(&root.join("a"), "a", "", BUILDS_ELSEWHERE);
        package(&root.join("b"), "b", "", second);
        std::fs::write(root.join("b/build.rs"), BUILD_SCRIPT).expect("write");
        let members = "[workspace]\nmembers = [\"a\", \"b\"]\nresolver = \"2\"\n";
        std::fs::write(root.join("Cargo.toml"), members).expect("write");
    }
    assert!(verdict(&dir, "ours", BUILD).0);
    assert!(
        cargo(dir.path(), "ours", TEST).ok(),
        "cargo no longer does this"
    );
    assert!(verdict(&dir, "ours", BUILD).0);
    assert!(!verdict(&dir, "ours", TEST).0);
}

/// A single program has started before anybody can replace it, so the tests run once.
#[test]
fn a_build_elsewhere_does_not_disturb_the_only_test_program() {
    let dir = checkouts(BUILDS_ELSEWHERE, GOOD);
    assert!(verdict(&dir, "ours", BUILD).0);
    assert_eq!(verdict(&dir, "ours", TEST), (true, 1));
    assert_eq!(verdict(&dir, "ours", BUILD), (true, 2), "it was replaced");
}

/// Nothing can be written there, so only this process knows what it built.
#[cfg(unix)]
#[test]
fn a_write_protected_checkout_can_pass() {
    use std::os::unix::fs::PermissionsExt;
    let dir = checkouts(GOOD, GOOD);
    let ours = dir.path().join("ours");
    assert!(cargo(dir.path(), "ours", BUILD).ok()); // writes Cargo.lock
    let protect = |bits: u32| {
        for (path, x) in [
            ("src/lib.rs", 0),
            ("Cargo.lock", 0),
            ("src", 0o111),
            ("", 0o111),
        ] {
            let mode = std::fs::Permissions::from_mode(bits | x);
            std::fs::set_permissions(ours.join(path), mode).expect("chmod");
        }
    };
    protect(0o444);
    let mut own = OwnResults::of(&ours);
    let first = own.judge(|| Ok(cargo(dir.path(), "ours", BUILD))).0;
    let mut runs = 0;
    let second = own.judge(|| {
        runs += 1;
        Ok(cargo(dir.path(), "ours", TEST))
    });
    let next_process = [verdict(&dir, "ours", LINT), verdict(&dir, "ours", LINT)];
    protect(0o644);
    assert!(first && second.0 && runs == 1, "{}", second.1);
    assert!(next_process.iter().all(|(ok, _)| *ok));
}

/// The verdicts of two processes, one after the other, and how often cargo ran for each.
fn two_processes(dir: &Path, cache: &Path) -> [(bool, usize); 2] {
    let project = dir.join("ours");
    [(); 2].map(|()| {
        let mut runs = 0;
        let (ok, _) = OwnResults::with_cache(&project, cache).judge(|| {
            runs += 1;
            Ok(cargo(dir, "ours", LINT))
        });
        (ok, runs)
    })
}

/// A file named `.pmat` stops everybody from writing there, `root` as well.
#[test]
fn the_record_goes_to_the_cache_when_the_project_does_not_take_it() {
    let dir = checkouts(GOOD, GOOD);
    std::fs::write(dir.path().join("ours/.pmat"), "").expect("write");
    let cache = dir.path().join("cache");
    let own = [(true, 1), (true, 1)];
    assert_eq!(two_processes(dir.path(), &cache), own);
    let record = cache
        .join("verify")
        .join(project_cache_key(&dir.path().join("ours")));
    assert!(record.is_file());
    // Neither place takes the record: the result is built once more, and still judged.
    let nowhere = dir.path().join("ours/Cargo.toml");
    std::fs::remove_file(record).expect("remove");
    assert!(two_processes(dir.path(), &nowhere)
        .iter()
        .all(|(ok, _)| *ok));
}

/// The record of another checkout in the cache proves nothing here.
#[test]
fn the_cache_does_not_vouch_for_another_checkout() {
    let dir = checkouts(DOES_NOT_COMPILE, GOOD);
    let cache = dir.path().join("cache");
    for checkout in ["ours", "other"] {
        std::fs::write(dir.path().join(checkout).join(".pmat"), "").expect("write");
    }
    let record = |c: &str| {
        cache
            .join("verify")
            .join(project_cache_key(&dir.path().join(c)))
    };
    let other = dir.path().join("other");
    let judged =
        OwnResults::with_cache(&other, &cache).judge(|| Ok(cargo(dir.path(), "other", LINT)));
    assert!(judged.0);
    std::fs::copy(record("other"), record("ours")).expect("copy");
    assert_eq!(
        two_processes(dir.path(), &cache).map(|(ok, _)| ok),
        [false; 2]
    );
}

const SCRIPT: &str = r#"
use std::{env, fs, path::Path, thread, time::Duration};
fn main() {
    println!("cargo:rerun-if-changed=text");
    if Path::new("slow").exists() {
        fs::write("started", "").expect("write");
        thread::sleep(Duration::from_secs(2));
    }
    let to = env::var("OUT_DIR").expect("set") + "/text.rs";
    fs::copy("text", to).expect("copy");
}
"#;

/// Two checkouts with a build script that writes `text` into the library.
fn checkouts_with_a_script(ours: &str, other: &str) -> tempfile::TempDir {
    let library = "include!(concat!(env!(\"OUT_DIR\"), \"/text.rs\"));\n";
    let dir = checkouts(library, library);
    for (checkout, text) in [("ours", ours), ("other", other)] {
        let root = dir.path().join(checkout);
        std::fs::write(root.join("build.rs"), SCRIPT).expect("write");
        std::fs::write(root.join("text"), text).expect("write");
    }
    dir
}

/// `ours` was checked once and is broken now. `other` runs the build script again:
/// before our cargo starts, or while it waits for the lock of the target folder.
fn verdict_after_a_script_run_elsewhere(while_we_wait: bool) -> bool {
    let dir = checkouts_with_a_script(GOOD, GOOD);
    let root = dir.path();
    let put = |name: &str, text: &str| std::fs::write(root.join(name), text).expect("write");
    assert!(verdict(&dir, "ours", LINT).0);
    put("ours/text", DOES_NOT_COMPILE);
    put("other/text", "pub fn other() {}\n");
    put("other/slow", "");
    std::thread::scope(|scope| {
        // Not `check`: that would replace our library too and give the case away.
        let elsewhere = scope.spawn(|| cargo(root, "other", &["build"]).ok());
        while while_we_wait && !root.join("other/started").exists() {
            assert!(!elsewhere.is_finished());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if !while_we_wait {
            assert!(elsewhere.join().expect("cargo runs"));
        }
        verdict(&dir, "ours", LINT).0
    })
}

/// Cargo reuses the run of a build script like any other result, but does not say so.
#[test]
fn code_that_a_build_script_wrote_elsewhere_does_not_count() {
    assert!(!verdict_after_a_script_run_elsewhere(false));
}

#[test]
fn nor_does_code_that_it_wrote_while_we_waited_for_the_lock() {
    assert!(!verdict_after_a_script_run_elsewhere(true));
}

#[test]
fn an_own_run_of_a_build_script_counts_and_is_not_repeated() {
    let dir = checkouts_with_a_script(GOOD, GOOD);
    let runs = |checkout: &str| verdict(&dir, checkout, LINT);
    assert_eq!([runs("ours"), runs("ours")], [(true, 1), (true, 1)]);
    // The script runs again without being compiled again. The time of the run proves it.
    std::fs::write(dir.path().join("ours/text"), "pub fn new() {}\n").expect("write");
    assert_eq!([runs("ours"), runs("ours")], [(true, 1), (true, 1)]);
    assert!(runs("other").0 && runs("ours").0);
    assert_eq!(runs("ours"), (true, 1));
}

/// Without a file that proves the time, a run counts only right after the compilation.
#[test]
fn a_script_run_without_a_witness_counts_as_reused() {
    let reused = |script_is_fresh: bool| {
        let id = "path+file:///x#demo@0.1.0";
        let script = serde_json::json!({"reason": "compiler-artifact", "package_id": id,
            "target": {"kind": ["custom-build"], "src_path": "/x/build.rs"},
            "filenames": ["/x/script"], "fresh": script_is_fresh});
        let run = serde_json::json!({"reason": "build-script-executed", "package_id": id,
            "out_dir": "/no/out"});
        let mut said = Said::default();
        let mut built = |v: Value| said.result_in(v.to_string().as_bytes());
        [script, run].map(|v| built(v).map(|b| (b.reused, b.source)))
    };
    let both = |reused: bool| {
        [
            Some((reused, "/x/build.rs".into())),
            Some((reused, "/x/build.rs".into())),
        ]
    };
    assert_eq!([reused(false), reused(true)], [both(false), both(true)]);
}

/// GH-2812: what other commands say, by whether they found `project` in order.
type Judge = (&'static str, fn(&Path) -> bool);

fn wait<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(future)
}

fn finds_nothing(
    collector: &dyn crate::services::oracle::signal_collector::SignalCollector,
    p: &Path,
) -> bool {
    wait(collector.collect(p)).is_ok_and(|signals| signals.is_empty())
}

/// One function for each command that takes a verdict from cargo.
fn commands() -> Vec<Judge> {
    use crate::cli::handlers as h;
    use crate::quality::gates;
    use crate::services::{oracle::signal_collector as oracle, rust_project_score as score};
    vec![
        ("maintain health", |p| {
            let check = wait(h::health_handler::run_build_check(&p.to_path_buf()));
            check.expect("cargo runs").status == h::health_handler::CheckStatus::Pass
        }),
        ("quality-gates, clippy", |p| {
            let result = gates::execute_clippy(&gates::GateConfig::default(), p);
            result.expect("cargo runs").passed
        }),
        ("quality-gates, test", |p| {
            let result = gates::execute_tests(&gates::GateConfig::default(), p);
            result.expect("cargo runs").passed
        }),
        ("analyze lint-hotspot", |p| {
            let output = wait(h::lint_hotspot_handlers::clippy::execute_clippy_command(
                p,
                &[],
            ));
            output.expect("cargo runs").status.success()
        }),
        ("rust-project-score", |p| {
            let scorer = score::rust_tooling_scorer::RustToolingScorer::new();
            scorer.score_clippy(p).expect("cargo runs") > 9.0
        }),
        ("ci-local", |p| {
            wait(h::ci_local_handler::run_check("test-lib", p, false, false)).is_ok()
        }),
        ("qa-work validate", |p| {
            use h::qa_work_handler::QaCmdRunner;
            let output = h::qa_work_handler::SystemQaCmdRunner.run("cargo", &["clippy"], p);
            output.expect("cargo runs").status.success()
        }),
        ("work", |p| {
            let mut check = Command::new("cargo");
            check.args(["check", "--quiet"]).current_dir(p);
            let output = h::work_quality_handlers::gate_output(&mut check);
            output.expect("cargo runs").status.success()
        }),
        ("work falsify", |p| {
            use h::work_falsification::lint_refresh::{refresh_lint_cache, LintRefresh};
            let verdict = match refresh_lint_cache(p) {
                LintRefresh::Recorded(metric) => Ok(metric.value["passed"] == true),
                LintRefresh::Failed(why) => Err(why),
            };
            verdict.expect("a verdict")
        }),
        ("refactor auto", |p| {
            let result = wait(h::refactor_auto_handlers::validate_project_compilation(p));
            result.expect("cargo runs").success
        }),
        ("kaizen", |p| {
            let cargo = &h::kaizen_handler::system_tool;
            h::kaizen_handler::scanning::scan_clippy(p, cargo).is_ok()
        }),
        ("oracle, build", |p| {
            finds_nothing(&oracle::RustcCollector, p)
        }),
        ("oracle, clippy", |p| {
            finds_nothing(&oracle::ClippyCollector, p)
        }),
        ("MCP auto_clippy_fix", |p| {
            let path = p.to_str().expect("path");
            wait(crate::mcp_pmcp::tools::auto_clippy_fix::run_clippy_analysis(path)).is_ok()
        }),
    ]
}

#[test]
fn every_command_judges_the_files_of_its_own_checkout() {
    let good = "//! A library.\n\n/// One.\npub fn f() -> i32 {\n    1\n}\n";
    let broken = "//! A library.\n\n/// One.\npub fn f() -> i32 {\n    \"text\"\n}\n";
    for (command, passes) in commands() {
        let dir = checkouts(broken, good);
        let cargo = dir.path().join(".cargo");
        std::fs::create_dir(&cargo).expect("mkdir");
        std::fs::write(
            cargo.join("config.toml"),
            "[build]\ntarget-dir = \"target\"\n",
        )
        .expect("write");
        assert!(
            passes(&dir.path().join("other")),
            "{command}: this one is right"
        );
        assert!(
            !passes(&dir.path().join("ours")),
            "{command}: this one does not compile"
        );
    }
}

/// The output is the one that a command got before, without cargo's messages.
#[test]
fn the_output_is_the_usual_one() {
    let dir = checkouts(FAILS, GOOD);
    let run = |args: &[&str]| {
        let mut cmd = Command::new("cargo");
        cmd.args(args)
            .current_dir(dir.path().join("ours"))
            .env("CARGO_TARGET_DIR", dir.path().join("target"));
        cmd
    };
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();

    let test = output(&run(&["test", "--lib", "--", "--test-threads=1"])).expect("cargo runs");
    let stdout = text(&test.stdout);
    assert!(!test.status.success());
    assert!(stdout.contains("test t::t ... FAILED"), "{stdout}");
    assert!(!stdout.contains("\"reason\""), "{stdout}");

    // The record of the results is not a new file of the project.
    let record = dir.path().join("ours/.pmat");
    assert!(record.join("verify-results").exists());
    assert!(record.join(".gitignore").exists());

    let json = output(&run(&["check", "--message-format=json"])).expect("cargo runs");
    assert!(text(&json.stdout).contains("\"build-finished\""));

    let no_time = output_within(&run(&["check"]), Duration::ZERO).expect("cargo starts");
    assert!(no_time.is_none());
    let not_there = output(&Command::new("no-such-cargo")).expect_err("nothing to run");
    assert_eq!(not_there.kind(), ErrorKind::NotFound);
}
