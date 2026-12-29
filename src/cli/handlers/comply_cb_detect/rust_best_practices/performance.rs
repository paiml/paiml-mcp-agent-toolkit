#![cfg_attr(coverage_nightly, coverage(off))]
//! CB-500 Series: Performance-related checks and data integrity.
//!
//! - CB-517: Stale Debug Artifacts
//! - CB-518: Expensive Clone in Loop
//! - CB-519: Lossy Data Pipeline
//! - CB-520: Expensive Init in Hot Path
//! - CB-521: Format Detection Without Magic Bytes

use super::utilities::{
    classify_cb521_line, find_lossy_pair, flag_blocks, flag_lines, is_comment, is_fn_start,
    is_loop_start, is_spawn_call, is_test_fn_definition, EXPENSIVE_INIT_PATTERNS,
};
use crate::cli::handlers::comply_cb_detect::types::*;
use std::path::Path;

/// CB-517: Stale Debug Artifacts - leftover debug instrumentation in production code
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb517_stale_debug_artifacts(project_path: &Path) -> Vec<CbPatternViolation> {
    flag_lines(project_path, "CB-517", Severity::Warning, |lines, i| {
        let trimmed = lines[i].trim();
        if is_comment(trimmed) {
            return None;
        }

        // Detect static AtomicUsize/AtomicBool debug counters outside const context
        if trimmed.contains("static")
            && (trimmed.contains("AtomicUsize") || trimmed.contains("AtomicBool"))
            && !trimmed.starts_with("const ")
        {
            return Some(
                "Stale debug artifact: static Atomic counter (likely debug instrumentation)"
                    .to_string(),
            );
        }

        // Detect #[allow(unused)] on static variables (often leftover instrumentation)
        let is_silenced =
            trimmed == "#[allow(unused)]" || trimmed == format!("#[allow({})]", "dead_code");
        let mut below = lines.iter().skip(i + 1).take(2).map(|line| line.trim());
        let next = below.find(|line| !line.is_empty())?;
        (is_silenced && next.starts_with("static "))
            .then(|| "Stale debug artifact: #[allow(unused)] on static variable".to_string())
    })
}

/// CB-518: Expensive Clone in Loop - .clone() calls inside loop bodies
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb518_expensive_clone_in_loop(project_path: &Path) -> Vec<CbPatternViolation> {
    flag_blocks(
        project_path,
        "CB-518",
        Severity::Info,
        is_loop_start,
        |_, body| {
            let clones = body.iter().filter(|(_, line)| line.contains(".clone()"));
            let clone_lines: Vec<String> = clones.map(|(i, _)| (i + 1).to_string()).collect();
            if clone_lines.len() <= 3 {
                return None;
            }
            let description = format!(
                "Expensive clone in loop: {} .clone() calls (lines: {})",
                clone_lines.len(),
                clone_lines[..clone_lines.len().min(5)].join(", ")
            );
            Some((body[0].0, description))
        },
    )
}

/// CB-519: Lossy Data Pipeline - detect quantize/dequantize/encode/decode round-trip chains
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb519_lossy_data_pipeline(project_path: &Path) -> Vec<CbPatternViolation> {
    flag_blocks(
        project_path,
        "CB-519",
        Severity::Warning,
        is_fn_start,
        |source, body| {
            let (start, signature) = body[0];
            if is_test_fn_definition(signature, start, source.lines) {
                return None;
            }
            let text: String = body.iter().flat_map(|(_, line)| [*line, "\n"]).collect();
            let (fwd, rev) = find_lossy_pair(&text, source.file)?;
            let description = format!(
            "Lossy data pipeline: both {fwd}() and {rev}() in same function — possible round-trip data corruption"
        );
            Some((start, description))
        },
    )
}

/// The expensive calls in the body of a loop, without those in a closure that is
/// handed to `spawn`: a constructor there runs once for each thread.
fn expensive_inits(body: &[(usize, &str)]) -> Vec<&'static str> {
    let mut spawn_depth = 0usize;
    let mut found = Vec::new();
    for (_, line) in body.iter().filter(|(_, line)| !is_comment(line)) {
        if is_spawn_call(line) {
            spawn_depth += line.matches('{').count();
        }
        spawn_depth = spawn_depth.saturating_sub(line.matches('}').count());
        if spawn_depth == 0 {
            let pattern = EXPENSIVE_INIT_PATTERNS.iter().find(|p| line.contains(**p));
            found.extend(pattern.map(|p| p.trim_start_matches("::")));
        }
    }
    found
}

/// CB-520: Expensive Init in Hot Path - constructor/load/open calls inside loops
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb520_expensive_init_in_loop(project_path: &Path) -> Vec<CbPatternViolation> {
    flag_blocks(
        project_path,
        "CB-520",
        Severity::Warning,
        is_loop_start,
        |_, body| {
            let inits = expensive_inits(body);
            let description = format!(
                "Expensive initialization in loop: {} constructor/load calls ({})",
                inits.len(),
                inits[..inits.len().min(3)].join(", ")
            );
            (inits.len() >= 2).then_some((body[0].0, description))
        },
    )
}

/// CB-521: Format Detection Without Magic Bytes - binary parsing without header validation
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb521_format_without_magic_bytes(project_path: &Path) -> Vec<CbPatternViolation> {
    flag_blocks(
        project_path,
        "CB-521",
        Severity::Warning,
        is_fn_start,
        |_, body| {
            let mut binary_line = None;
            let mut has_magic_check = false;
            let mut has_io_context = false;
            for (i, line) in body.iter().filter(|(_, line)| !line.starts_with("//")) {
                let (binary, magic, io) = classify_cb521_line(line);
                binary_line = binary_line.or(binary.then_some(*i));
                has_magic_check |= magic;
                has_io_context |= io;
            }
            // Only flag if actual I/O context is present -- pure byte math
            // (hash functions, quantized matvec) is not binary format parsing
            let description = "Binary format parsing without magic byte/header validation";
            (has_io_context && !has_magic_check).then_some((binary_line?, description.to_string()))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write_rs(dir: &Path, name: &str, text: &str) {
        crate::test_support::write_file(dir, &format!("src/{name}"), text);
    }

    // ── CB-517: Stale Debug Artifacts ───────────────────────────────────────

    #[test]
    fn test_cb517_no_src_dir_returns_empty() {
        let tmp = TempDir::new().unwrap();
        // No `src/` subdir → walkdir errors → empty
        assert!(detect_cb517_stale_debug_artifacts(tmp.path()).is_empty());
    }

    #[test]
    fn test_cb517_atomic_static_flagged() {
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "use std::sync::atomic::AtomicUsize;\nstatic COUNTER: AtomicUsize = AtomicUsize::new(0);\n",
        );
        let v = detect_cb517_stale_debug_artifacts(tmp.path());
        assert!(!v.is_empty());
        assert_eq!(v[0].pattern_id, "CB-517");
    }

    #[test]
    fn test_cb517_atomic_bool_static_flagged() {
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "use std::sync::atomic::AtomicBool;\nstatic FLAG: AtomicBool = AtomicBool::new(false);\n",
        );
        let v = detect_cb517_stale_debug_artifacts(tmp.path());
        assert!(!v.is_empty());
    }

    fn check_cb517_skipped(content: &str) {
        let tmp = TempDir::new().unwrap();
        write_rs(tmp.path(), "lib.rs", content);
        assert!(detect_cb517_stale_debug_artifacts(tmp.path()).is_empty());
    }

    #[test]
    fn test_cb517_const_atomic_skipped() {
        // const-prefixed → skipped
        check_cb517_skipped("const FOO: AtomicUsize = AtomicUsize::new(0);\n");
    }

    #[test]
    fn test_cb517_allow_unused_on_static_flagged() {
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "#[allow(unused)]\nstatic LEFTOVER: usize = 0;\n",
        );
        let v = detect_cb517_stale_debug_artifacts(tmp.path());
        assert!(!v.is_empty());
        assert!(v[0].description.contains("allow(unused)"));
    }

    #[test]
    fn test_cb517_comment_lines_skipped() {
        check_cb517_skipped("// static FOO: AtomicUsize = AtomicUsize::new(0);\n");
    }

    // ── CB-518: Expensive Clone in Loop ─────────────────────────────────────

    #[test]
    fn test_cb518_no_src_dir_returns_empty() {
        let tmp = TempDir::new().unwrap();
        assert!(detect_cb518_expensive_clone_in_loop(tmp.path()).is_empty());
    }

    fn check_cb518_clones_clean(content: &str) {
        let tmp = TempDir::new().unwrap();
        write_rs(tmp.path(), "lib.rs", content);
        assert!(detect_cb518_expensive_clone_in_loop(tmp.path()).is_empty());
    }

    #[test]
    fn test_cb518_zero_clones_clean() {
        check_cb518_clones_clean(
            "fn f() {\n  for x in 0..10 {\n    println!(\"{}\", x);\n  }\n}\n",
        );
    }

    #[test]
    fn test_cb518_three_or_fewer_clones_clean() {
        // Threshold is > 3 → 3 clones still clean
        check_cb518_clones_clean("fn f() {\n  for x in v {\n    let a = x.clone();\n    let b = x.clone();\n    let c = x.clone();\n  }\n}\n");
    }

    #[test]
    fn test_cb518_four_clones_flagged() {
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "fn f() {\n  for x in v {\n    let a = x.clone();\n    let b = x.clone();\n    let c = x.clone();\n    let d = x.clone();\n  }\n}\n",
        );
        let v = detect_cb518_expensive_clone_in_loop(tmp.path());
        assert!(!v.is_empty());
        assert_eq!(v[0].pattern_id, "CB-518");
    }

    #[test]
    fn test_cb518_while_loop_also_tracked() {
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "fn f() {\n  while cond {\n    let a = x.clone();\n    let b = x.clone();\n    let c = x.clone();\n    let d = x.clone();\n  }\n}\n",
        );
        let v = detect_cb518_expensive_clone_in_loop(tmp.path());
        assert!(!v.is_empty());
    }

    // ── CB-519: Lossy Data Pipeline ─────────────────────────────────────────

    #[test]
    fn test_cb519_no_src_dir_returns_empty() {
        let tmp = TempDir::new().unwrap();
        assert!(detect_cb519_lossy_data_pipeline(tmp.path()).is_empty());
    }

    #[test]
    fn test_cb519_no_lossy_pair_clean() {
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "fn f() {\n  let x = 1;\n  let y = 2;\n}\n",
        );
        assert!(detect_cb519_lossy_data_pipeline(tmp.path()).is_empty());
    }

    #[test]
    fn test_cb519_quantize_dequantize_pair_flagged() {
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "fn f() {\n  let q = quantize(input);\n  let d = dequantize(q);\n}\n",
        );
        let v = detect_cb519_lossy_data_pipeline(tmp.path());
        assert!(!v.is_empty());
        assert_eq!(v[0].pattern_id, "CB-519");
    }

    // ── CB-520: Expensive Init in Loop (via scan_cb520_file) ────────────────

    #[test]
    fn test_cb520_no_src_dir_returns_empty() {
        let tmp = TempDir::new().unwrap();
        assert!(detect_cb520_expensive_init_in_loop(tmp.path()).is_empty());
    }

    #[test]
    fn test_cb520_zero_inits_clean() {
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "fn f() {\n  for x in 0..10 {\n    println!(\"{}\", x);\n  }\n}\n",
        );
        assert!(detect_cb520_expensive_init_in_loop(tmp.path()).is_empty());
    }

    #[test]
    fn test_cb520_two_or_more_inits_flagged() {
        // Two HashMap::new() calls in loop → flagged
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "use std::collections::HashMap;\nfn f() {\n  for _ in 0..10 {\n    let m1 = HashMap::new();\n    let m2 = HashMap::new();\n  }\n}\n",
        );
        let v = detect_cb520_expensive_init_in_loop(tmp.path());
        assert!(!v.is_empty());
        assert_eq!(v[0].pattern_id, "CB-520");
    }

    #[test]
    fn test_cb520_inits_in_spawn_closure_skipped() {
        // Init inside spawn() closure is per-thread — should not be flagged
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "use std::collections::HashMap;\nfn f() {\n  for _ in 0..10 {\n    std::thread::spawn(|| {\n      let m1 = HashMap::new();\n      let m2 = HashMap::new();\n    });\n  }\n}\n",
        );
        // Inside a spawn closure → should not flag
        let v = detect_cb520_expensive_init_in_loop(tmp.path());
        assert!(v.is_empty());
    }

    // ── CB-521: Format Detection Without Magic Bytes ────────────────────────

    #[test]
    fn test_cb521_no_src_dir_returns_empty() {
        let tmp = TempDir::new().unwrap();
        assert!(detect_cb521_format_without_magic_bytes(tmp.path()).is_empty());
    }

    #[test]
    fn test_cb521_no_binary_read_clean() {
        let tmp = TempDir::new().unwrap();
        write_rs(
            tmp.path(),
            "lib.rs",
            "fn f() {\n  let x = 1;\n  let y = x + 1;\n}\n",
        );
        assert!(detect_cb521_format_without_magic_bytes(tmp.path()).is_empty());
    }

    // ── test-file skipping (shared across detectors) ────────────────────────

    #[test]
    fn test_cb517_skips_test_files() {
        let tmp = TempDir::new().unwrap();
        let src_dir = tmp.path().join("src");
        fs::create_dir_all(&src_dir).unwrap();
        // is_test_file matches *_test.rs / *_tests.rs / file in /tests/
        fs::write(
            src_dir.join("foo_test.rs"),
            "static COUNTER: AtomicUsize = AtomicUsize::new(0);\n",
        )
        .unwrap();
        // Test files are skipped → no violations even though pattern matches
        assert!(detect_cb517_stale_debug_artifacts(tmp.path()).is_empty());
    }

    #[test]
    fn test_cb518_skips_test_files() {
        let tmp = TempDir::new().unwrap();
        let src_dir = tmp.path().join("src");
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(
            src_dir.join("foo_test.rs"),
            "fn t() {\n  for _ in 0..10 {\n    let a = x.clone();\n    let b = x.clone();\n    let c = x.clone();\n    let d = x.clone();\n  }\n}\n",
        )
        .unwrap();
        assert!(detect_cb518_expensive_clone_in_loop(tmp.path()).is_empty());
    }
}
