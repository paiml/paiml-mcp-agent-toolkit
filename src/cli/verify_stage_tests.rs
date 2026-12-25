//! The stages that run cargo judge the files of their own checkout (#2767).

use super::*;

const GOOD: &str = "#[cfg(test)]\nmod t {\n    #[test]\n    fn t() {}\n}\n";

/// The verdicts of clippy and tests on a checkout. All share one target folder.
fn verdicts(root: &Path, checkout: &str) -> [bool; 2] {
    let here = root.join(checkout);
    let cargo = || {
        let mut cargo = cargo();
        let target = root.join("target");
        cargo.current_dir(&here).env("CARGO_TARGET_DIR", target);
        cargo
    };
    let args = VerifyArgs {
        format: VerifyFormat::Json,
        fix: false,
        no_fail_fast: false,
        skip: Vec::new(),
        stage: None,
    };
    let stages = [stage_clippy(&args, &here, cargo), stage_tests(&here, cargo)];
    stages.map(|stage| matches!(stage, StageResult::Ran { ok: true, .. }))
}

#[test]
fn a_green_run_elsewhere_does_not_make_a_stage_green() {
    let dir = tempfile::tempdir().expect("tempdir");
    let broken = GOOD.replace("{}", "{ let _: i32 = \"\"; }");
    for (checkout, source) in [("ours", broken.as_str()), ("other", GOOD)] {
        let src = dir.path().join(checkout).join("src");
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(src.join("lib.rs"), source).expect("write");
        let manifest = "[package]\nname = \"demo\"\nedition = \"2021\"\n\n[workspace]\n";
        std::fs::write(src.join("../Cargo.toml"), manifest).expect("write");
    }
    assert_eq!(verdicts(dir.path(), "other"), [true, true]);
    assert_eq!(verdicts(dir.path(), "ours"), [false, false]);
}
