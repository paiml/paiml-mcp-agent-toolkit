//! Integration test ensuring `[profile.release]` does not disable unwinding
//! required by `std::panic::catch_unwind` in `src/services/mutation/fuzzing_strategy.rs`.

use std::fs;
use std::path::Path;

fn release_profile_panic_setting(toml: &str) -> Option<String> {
    let mut in_release_profile = false;
    for raw_line in toml.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_release_profile = line == "[profile.release]";
            continue;
        }
        if in_release_profile {
            if let Some((key, val)) = line.split_once('=') {
                if key.trim() == "panic" {
                    let unquoted = val.trim().trim_matches(|c| c == '"' || c == '\'');
                    return Some(unquoted.to_string());
                }
            }
        }
    }
    None
}

#[test]
fn release_profile_does_not_abort_on_panic() {
    let cargo_toml_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let contents = fs::read_to_string(&cargo_toml_path)
        .expect("Cargo.toml should be readable from CARGO_MANIFEST_DIR");

    let setting = release_profile_panic_setting(&contents);
    assert_ne!(
        setting.as_deref(),
        Some("abort"),
        "[profile.release] must not set panic = \"abort\" or 'abort' because \
         src/services/mutation/fuzzing_strategy.rs relies on std::panic::catch_unwind"
    );
}

#[test]
fn parser_handles_double_and_single_quoted_toml_strings() {
    assert_eq!(
        release_profile_panic_setting("[profile.release]\npanic = \"abort\"\n").as_deref(),
        Some("abort")
    );
    assert_eq!(
        release_profile_panic_setting("[profile.release]\npanic = 'abort'\n").as_deref(),
        Some("abort")
    );
    assert_eq!(
        release_profile_panic_setting("[profile.release]\npanic = \"unwind\" # note\n").as_deref(),
        Some("unwind")
    );
}
