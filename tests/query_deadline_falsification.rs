//! End-to-end falsifier for FS-2026-PMAT: `pmat query` hard wall-clock deadline.
//!
//! Verifies that `pmat query` enforces `--timeout` (default 60s, exit code 124)
//! even during synchronous cold indexing of a large repository.

use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};
use tempfile::TempDir;

#[test]
fn fs2026_huge_repo_query_returns_within_deadline() {
    let tmp = TempDir::new().expect("create tempdir");
    let src_dir = tmp.path().join("src");
    fs::create_dir_all(&src_dir).expect("create src/");

    // Generate a synthetic large Rust repo (3,000 files x 12 functions = 36,000 functions)
    // so a cold `--rebuild-index` always exceeds a 1-second deadline.
    for i in 0..3_000usize {
        let mut body = String::with_capacity(600);
        for j in 0..12usize {
            body.push_str(&format!(
                "pub fn synthetic_handler_{i}_{j}(x: u64) -> u64 {{ x.wrapping_add({i}).wrapping_mul({j} + 1) }}\n"
            ));
        }
        fs::write(src_dir.join(format!("mod_{i:04}.rs")), body).expect("write synthetic rs");
    }

    let pmat_bin = env!("CARGO_BIN_EXE_pmat");
    let start = Instant::now();
    let output = Command::new(pmat_bin)
        .args([
            "query",
            "synthetic_handler",
            "--project-path",
            tmp.path().to_str().expect("utf8 path"),
            "--rebuild-index",
            "--timeout",
            "1",
        ])
        .output()
        .expect("spawn pmat query");
    let elapsed = start.elapsed();

    assert!(
        elapsed < Duration::from_secs(10),
        "pmat query --timeout 1 must terminate promptly (elapsed={elapsed:?})"
    );
    assert_eq!(
        output.status.code(),
        Some(124),
        "expected exit code 124 on deadline expiry, got {:?}; stderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("exceeded 1s deadline"),
        "stderr must report deadline expiry, got: {stderr}"
    );
}
