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
    assert!(cargo(dir.path(), "other", LINT).ok);
    assert!(
        cargo(dir.path(), "ours", LINT).ok,
        "cargo no longer does this"
    );
    assert!(!verdict(&dir, "ours", LINT).0);
}

#[test]
fn a_failing_test_is_red_after_a_green_run_elsewhere() {
    let dir = checkouts(FAILS, GOOD);
    assert!(cargo(dir.path(), "other", TEST).ok);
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
                ok: true,
                output: String::new(),
                built: result_in(line.as_bytes()).into_iter().collect(),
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
    assert!(cargo(dir.path(), "other", &args).ok);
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
        cargo(dir.path(), "ours", TEST).ok,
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
    assert!(cargo(dir.path(), "ours", BUILD).ok); // writes Cargo.lock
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
