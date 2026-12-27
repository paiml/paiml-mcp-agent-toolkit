// Testable core of `build.rs`.
//
// #976. A build script is not part of any cargo test target: `cargo test`
// never compiles `build.rs`, so a `#[cfg(test)] mod tests` written there is
// dead text. The only honest way to test build-script logic is to move it into
// a file that *two* compilation units share — `build.rs` (via `include!`) and
// the library's test target (via `#[cfg(test)] #[path] mod`, see the bottom of
// `src/lib.rs`). This is that file.
//
// Deliberately self-contained: every path is fully qualified, because
// `build.rs` already has `use std::{env, fs, path::Path}` at its top and the
// library denies unused imports. Nothing here may be duplicated back into
// `build.rs` — one rule, one implementation.

/// GH-283: does `rustc --version` output report Rust >= 1.94?
///
/// Split out of `rustc_is_at_least_1_94` so the parse can be tested without
/// spawning a compiler. Any unparsable input returns `false`, which keeps the
/// `#![feature(coverage_attribute)]` gate in place — the safe direction, since
/// using the feature on a compiler that stabilised it is a hard error (E0554).
fn version_output_is_at_least_1_94(version_output: &str) -> bool {
    let Some(version) = version_output.split_whitespace().nth(1) else {
        return false;
    };
    let mut parts = version.split('.');
    let Some(major) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    let Some(minor) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    major > 1 || (major == 1 && minor >= 94)
}

/// Does this build name the commit it was made from?
///
/// Everything that ships or is measured does: release builds and all of CI. A development build does
/// not. To record the commit it would have to watch `HEAD`, and then every commit runs the build
/// script again and compiles the whole crate again: 29 s of clippy instead of 0.6 s, with not one
/// line of code changed.
fn records_commit(ci: bool, profile: &str) -> bool {
    ci || profile == "release"
}

/// Gzip `input` at maximum compression, or `None` if the encoder fails.
fn create_compressed_data(input: &[u8]) -> Option<Vec<u8>> {
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write as _;

    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(input).ok()?;
    encoder.finish().ok()
}

/// Read a recorded hash.
fn read_stored_hash(hash_path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(hash_path)
        .ok()
        .map(|s| s.trim().to_string())
}

/// Record a hash. `false` if it could not be stored.
fn write_hash_file(hash_path: &std::path::Path, hash: &str) -> bool {
    std::fs::write(hash_path, hash).is_ok()
}

#[cfg(test)]
mod tests {
    //! #976. These run in the *library* test target (`cargo test --lib`); the
    //! same source is `include!`d by `build.rs`, so a regression here is a
    //! regression in the build script.
    use super::*;

    fn tmpdir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pmat-build-support-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create test dir");
        dir
    }

    // ---- rustc version parsing -----------------------------------------

    #[test]
    fn rustc_versions_are_compared_numerically_not_lexically() {
        assert!(version_output_is_at_least_1_94(
            "rustc 1.94.0 (e408947bf 2026-03-25)"
        ));
        assert!(version_output_is_at_least_1_94("rustc 1.101.0"));
        assert!(version_output_is_at_least_1_94("rustc 2.0.0"));
        // "1.9" > "1.94" as a string, but 9 < 94 as a number.
        assert!(!version_output_is_at_least_1_94("rustc 1.9.0"));
        assert!(!version_output_is_at_least_1_94("rustc 1.91.0 (msrv)"));
    }

    #[test]
    fn an_unparsable_rustc_version_keeps_the_feature_gate() {
        // false is the safe answer: it leaves `#![feature(coverage_attribute)]`
        // in place rather than risking E0554 on a stabilised compiler.
        assert!(!version_output_is_at_least_1_94(""));
        assert!(!version_output_is_at_least_1_94("rustc"));
        assert!(!version_output_is_at_least_1_94("rustc nightly"));
        assert!(!version_output_is_at_least_1_94("rustc 1"));
        assert!(!version_output_is_at_least_1_94("rustc x.y.z"));
    }

    // ---- publish detection ---------------------------------------------

    #[test]
    fn only_a_development_build_leaves_the_commit_out() {
        assert!(
            records_commit(false, "release"),
            "an installed pmat names its commit"
        );
        assert!(records_commit(true, "debug"), "a CI build names its commit");
        assert!(records_commit(true, "release"));
        assert!(!records_commit(false, "debug"));
    }

    // ---- compression ----------------------------------------------------

    #[test]
    fn compressed_bytes_are_a_gzip_stream_that_round_trips() {
        let input = b"pub fn hello() {}\n".repeat(64);
        let compressed = create_compressed_data(&input).expect("gzip must succeed");
        assert_eq!(
            &compressed[..2],
            &[0x1f, 0x8b],
            "output must carry the gzip magic"
        );
        assert!(
            compressed.len() < input.len(),
            "repetitive input must actually shrink: {} -> {}",
            input.len(),
            compressed.len()
        );

        use std::io::Read as _;
        let mut decoded = Vec::new();
        flate2::read::GzDecoder::new(&compressed[..])
            .read_to_end(&mut decoded)
            .expect("gunzip must succeed");
        assert_eq!(decoded, input, "compression must be lossless");
    }

    // ---- the O(1) hash cache -------------------------------------------

    #[test]
    fn read_stored_hash_trims_and_reports_a_missing_record_as_none() {
        let dir = tmpdir();
        let path = dir.join("h");
        assert_eq!(read_stored_hash(&path), None);
        assert!(write_hash_file(&path, "abc123"));
        std::fs::write(&path, "  abc123\n").expect("rewrite with whitespace");
        assert_eq!(read_stored_hash(&path), Some("abc123".to_string()));
    }

    // ---- rerun-if-changed hygiene (CRUX-06) ------------------------------

    /// Every literal `cargo:rerun-if-changed=` path in `build.rs` must sit inside
    /// `CARGO_MANIFEST_DIR` and exist there. A declared-but-missing path makes
    /// cargo mark the build script permanently stale, so the whole crate
    /// relinks on every invocation — `../assets/demo/` did exactly that from the
    /// deleted `server/` layout until 3.36.0 (55 s / 265 CPU-s per no-op
    /// release build). The shape check runs BEFORE the existence check, so
    /// materialising a sibling directory next to the checkout cannot pass it.
    #[test]
    fn rerun_if_changed_paths_exist_inside_the_tree() {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let build_rs = include_str!("build.rs");
        let literal: std::collections::BTreeSet<&str> = build_rs
            .lines()
            .filter_map(|l| l.split("cargo:rerun-if-changed=").nth(1))
            .filter_map(|rest| rest.split('"').next())
            .filter(|p| !p.contains('{') && !p.contains('$'))
            .collect();

        // Anti-vacuity: the extractor must still find the directives. A rotted
        // pattern must fail here rather than certify an empty set.
        assert!(
            literal.len() >= 4,
            "extractor found only {} distinct literal watches: {literal:?}",
            literal.len()
        );
        // The required watches, by NAME — a deleted watch cannot be padded back
        // with a duplicate of another, and the provenance watches on `.git/`
        // (which keep PMAT_GIT_SHA honest) cannot be dropped quietly.
        for req in [
            "templates/",
            "build.rs",
            "contracts/binding.yaml",
            "mcp_tool_schemas",
        ] {
            assert!(literal.contains(req), "build.rs no longer watches {req}");
        }

        let mut bad = Vec::new();
        for p in &literal {
            let path = std::path::Path::new(p);
            if path.is_absolute() || p.split('/').any(|seg| seg == "..") {
                bad.push(format!("escapes the manifest dir: {p}"));
            } else if !manifest_dir.join(path).exists() {
                bad.push(format!("missing: {p}"));
            }
        }
        assert!(
            bad.is_empty(),
            "rerun-if-changed defects in build.rs: {bad:?}"
        );

        // Exactly two interpolated directive SITES are expected: the per-file
        // schema walk, and the git provenance watches (`HEAD`, `index`) resolved
        // through `git rev-parse --git-path` so a worktree — where `.git` is a
        // file — watches a path that exists. Both interpolate `path.display()`.
        let dynamic: Vec<&str> = build_rs
            .lines()
            .filter(|l| {
                l.contains("cargo:rerun-if-changed=") && (l.contains('{') || l.contains('$'))
            })
            .collect();
        assert_eq!(
            dynamic.len(),
            2,
            "unexpected interpolated rerun-if-changed directives: {dynamic:?}"
        );
        assert!(
            dynamic.iter().all(|l| l.contains("path.display()")),
            "an interpolated directive is not the schema walk or the git watch: {dynamic:?}"
        );
        // …and the provenance watches are still emitted, through git, not
        // spelled as `.git/HEAD` (which does not exist in a worktree).
        assert!(
            build_rs.contains("git_path(name)") && build_rs.contains(r#"["HEAD", "index"]"#),
            "the git provenance watches must resolve through `git rev-parse --git-path`"
        );
        assert!(
            !build_rs.contains("rerun-if-changed=.git/"),
            "a literal `.git/…` watch is missing in every worktree checkout"
        );
    }
}
