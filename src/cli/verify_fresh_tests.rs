//! Two checkouts of one project share a target folder (#2767).

use super::*;
use std::process::Command;

const GOOD: &str = "#[cfg(test)]\nmod t { #[test] fn t() {} }\n";
const DOES_NOT_COMPILE: &str = "#[cfg(test)]\nmod t { #[test] fn t() { let _: i32 = \"\"; } }\n";
const FAILS: &str = "#[cfg(test)]\nmod t { #[test] fn t() { assert_eq!(1, 2) } }\n";

const LINT: &[&str] = &["check", "--all-targets", "--message-format=json"];
const BUILD: &[&str] = &["test", "--lib", "--no-run", "--message-format=json"];
const TEST: &[&str] = &["test", "--lib", "--message-format=json"];

/// Checkouts `ours` and `other` of the package `demo`; `ours` has the older files.
fn checkouts(ours: &str, other: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    for (name, source) in [("ours", ours), ("other", other)] {
        let root = dir.path().join(name);
        std::fs::create_dir_all(root.join("src")).expect("mkdir");
        let manifest =
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n";
        std::fs::write(root.join("Cargo.toml"), manifest).expect("write");
        std::fs::write(root.join("src/lib.rs"), source).expect("write");
    }
    dir
}

fn cargo(dir: &Path, checkout: &str, args: &[&str]) -> (bool, String) {
    // The cargo that runs this test, not a wrapper with rules of its own.
    let program = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(program)
        .args(args)
        .current_dir(dir.join(checkout))
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .expect("cargo runs");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    (out.status.success(), text)
}

#[test]
fn code_that_does_not_compile_is_red_after_a_green_build_elsewhere() {
    let dir = checkouts(DOES_NOT_COMPILE, GOOD);
    assert!(cargo(dir.path(), "other", LINT).0);
    assert!(
        cargo(dir.path(), "ours", LINT).0,
        "cargo no longer does this"
    );
    let (ok, _) = run_here(&dir.path().join("ours"), true, || {
        cargo(dir.path(), "ours", LINT)
    });
    assert!(!ok);
}

#[test]
fn a_failing_test_is_red_after_a_green_run_elsewhere() {
    let dir = checkouts(FAILS, GOOD);
    let ours = dir.path().join("ours");
    assert!(cargo(dir.path(), "other", TEST).0);
    assert!(run_here(&ours, true, || cargo(dir.path(), "ours", BUILD)).0);
    assert!(!run_here(&ours, false, || cargo(dir.path(), "ours", TEST)).0);
}

/// The second run takes the own result; after a build elsewhere it does not.
#[test]
fn an_own_result_is_built_only_once() {
    let dir = checkouts(GOOD, GOOD);
    let runs = |checkout: &str| {
        let mut n = 0;
        let (ok, _) = run_here(&dir.path().join(checkout), true, || {
            n += 1;
            cargo(dir.path(), checkout, LINT)
        });
        assert!(ok);
        n
    };
    assert_eq!([runs("ours"), runs("ours")], [1, 1]);
    assert_eq!([runs("other"), runs("ours"), runs("ours")], [2, 2, 1]);
}

#[test]
fn a_result_that_stays_foreign_is_not_a_pass() {
    let dir = tempfile::tempdir().expect("tempdir");
    let foreign = r#"{"reason":"compiler-artifact","package_id":"path+file:///x#demo@0.1.0","target":{"src_path":"/no/lib.rs"},"filenames":["/no/libdemo.rmeta"],"fresh":true}"#;
    let (ok, text) = run_here(dir.path(), true, || (true, foreign.to_string()));
    assert!(!ok && text.starts_with("error: could not tell"));
    let dependency = foreign.replace("path+file:///x", "registry+https://index");
    assert!(run_here(dir.path(), true, || (true, dependency.clone())).0);
}

/// A worktree that builds into the target folder of the main checkout.
#[test]
fn a_result_in_our_own_target_folder_can_be_foreign_too() {
    let dir = checkouts(DOES_NOT_COMPILE, GOOD);
    let ours = dir.path().join("ours");
    let check = |checkout: &str| {
        let mut args = LINT.to_vec();
        let target = ours.join("target");
        args.extend(["--target-dir", target.to_str().expect("path")]);
        cargo(dir.path(), checkout, &args)
    };
    assert!(check("other").0);
    assert!(!run_here(&ours, true, || check("ours")).0);
}
