//! Integration test ensuring `[profile.release]` supports `std::panic::catch_unwind`.

use std::fs;
use std::panic;
use std::path::Path;

#[test]
fn release_profile_does_not_abort_on_panic() {
    let cargo_toml_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let contents = fs::read_to_string(&cargo_toml_path)
        .expect("Cargo.toml should be readable from CARGO_MANIFEST_DIR");

    let mut in_release_profile = false;
    let mut release_panic_line: Option<String> = None;

    for raw_line in contents.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            in_release_profile = line == "[profile.release]";
            continue;
        }
        if in_release_profile && line.starts_with("panic") {
            release_panic_line = Some(line.to_string());
            break;
        }
    }

    if let Some(panic_setting) = release_panic_line {
        assert!(
            !panic_setting.contains("\"abort\""),
            "[profile.release] must not set panic = \"abort\" because \
             src/services/mutation/fuzzing_strategy.rs relies on std::panic::catch_unwind; \
             found: {panic_setting}"
        );
    }
}

#[test]
fn catch_unwind_catches_injected_panic() {
    let result = panic::catch_unwind(|| {
        panic!("injected test panic");
    });
    assert!(
        result.is_err(),
        "std::panic::catch_unwind must catch an injected panic"
    );
}
