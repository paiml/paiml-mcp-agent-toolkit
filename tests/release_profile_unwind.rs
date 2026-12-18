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

#[test]
fn cargo_toml_build_dependencies_has_no_http_client() {
    let cargo_toml = include_str!("../Cargo.toml");
    let build_deps_section = cargo_toml
        .split("[build-dependencies]")
        .nth(1)
        .expect("Cargo.toml must have [build-dependencies]");
    let build_deps = build_deps_section
        .split("\n[")
        .next()
        .unwrap_or(build_deps_section);

    let forbidden = ["ureq", "reqwest", "curl", "attohttpc"];
    for client in forbidden {
        for line in build_deps.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('#') || trimmed.is_empty() {
                continue;
            }
            let key = trimmed.split('=').next().unwrap_or("").trim();
            assert_ne!(
                key, client,
                "Forbidden HTTP client '{client}' found in [build-dependencies]"
            );
        }
    }
}

#[test]
fn build_rs_makes_no_network_calls() {
    let build_rs = include_str!("../build.rs");
    let forbidden_patterns = ["ureq::", "reqwest::", "http://", "https://"];
    for pattern in forbidden_patterns {
        assert!(
            !build_rs.contains(pattern),
            "Forbidden network pattern '{pattern}' found in build.rs"
        );
    }
}

#[test]
fn vendored_demo_assets_are_real_gzip_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/vendor");
    for (name, min_bytes) in [
        ("gridjs.min.js.gz", 10_000usize),
        ("gridjs-mermaid.min.css.gz", 1_000usize),
    ] {
        let bytes = fs::read(root.join(name))
            .unwrap_or_else(|e| panic!("vendored asset {name} must exist: {e}"));
        assert!(
            bytes.len() >= min_bytes,
            "vendored asset {name} is too small ({} bytes < {min_bytes})",
            bytes.len()
        );
        assert_eq!(
            &bytes[..2],
            &[0x1f, 0x8b],
            "vendored asset {name} must be a valid gzip stream"
        );
    }
}
