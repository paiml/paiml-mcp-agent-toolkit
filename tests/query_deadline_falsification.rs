//! End-to-end falsifier for FS-2026-PMAT: `pmat query` hard wall-clock deadline.
//!
//! Verifies that `pmat query` enforces `--timeout` (default 60s, exit code 124)
//! even during synchronous cold indexing of a large repository.

use std::fs;
use std::time::{Duration, Instant};
use tempfile::TempDir;

#[path = "support/pmat_cmd.rs"]
mod pmat_cmd;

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

    let start = Instant::now();
    let output = pmat_cmd::pmat()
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

#[test]
fn fs2026_max_files_cap_refuses_oversized_repo_and_allows_zero_override() {
    let tmp = TempDir::new().expect("create tempdir");
    let src_dir = tmp.path().join("src");
    fs::create_dir_all(&src_dir).expect("create src/");

    for i in 0..10usize {
        fs::write(
            src_dir.join(format!("mod_{i:02}.rs")),
            format!("pub fn sample_fn_{i}(x: u64) -> u64 {{ x + {i} }}\n"),
        )
        .expect("write rs file");
    }

    let path_str = tmp.path().to_str().expect("utf8 path");
    let refused = pmat_cmd::pmat()
        .args([
            "query",
            "sample_fn",
            "--project-path",
            path_str,
            "--rebuild-index",
            "--max-files",
            "5",
        ])
        .output()
        .expect("spawn pmat query --max-files 5");
    assert!(
        !refused.status.success(),
        "expected refusal when repo exceeds --max-files 5"
    );
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("refusing to index more than 5 source files"),
        "stderr must report --max-files refusal, got: {stderr}"
    );

    let allowed = pmat_cmd::pmat()
        .args([
            "query",
            "sample_fn",
            "--project-path",
            path_str,
            "--rebuild-index",
            "--max-files",
            "0",
        ])
        .env("PMAT_SQLITE_MMAP_MB", "0")
        .env("PMAT_SQLITE_CACHE_MB", "16")
        .output()
        .expect("spawn pmat query --max-files 0 with sqlite pragma env vars");
    assert!(
        allowed.status.success(),
        "--max-files 0 with PMAT_SQLITE_* env vars must succeed, stderr: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );

    // Exercise PMAT_QUERY_MAX_FILES env wiring end-to-end (refusal at 5, override at 0).
    let env_refused = pmat_cmd::pmat()
        .args([
            "query",
            "sample_fn",
            "--project-path",
            path_str,
            "--rebuild-index",
        ])
        .env("PMAT_QUERY_MAX_FILES", "5")
        .output()
        .expect("spawn pmat query with PMAT_QUERY_MAX_FILES=5");
    assert!(
        !env_refused.status.success(),
        "expected refusal when PMAT_QUERY_MAX_FILES=5 on 10-file repo"
    );
    assert!(
        String::from_utf8_lossy(&env_refused.stderr)
            .contains("refusing to index more than 5 source files"),
        "stderr must report PMAT_QUERY_MAX_FILES refusal, got: {}",
        String::from_utf8_lossy(&env_refused.stderr)
    );

    let env_allowed = pmat_cmd::pmat()
        .args(["query", "sample_fn", "--project-path", path_str])
        .env("PMAT_QUERY_MAX_FILES", "0")
        .env("PMAT_SQLITE_MMAP_MB", "0")
        .env("PMAT_SQLITE_CACHE_MB", "8")
        .output()
        .expect("spawn warm pmat query with PMAT_QUERY_MAX_FILES=0 and RO pragma env vars");
    assert!(
        env_allowed.status.success(),
        "warm query with PMAT_QUERY_MAX_FILES=0 & PMAT_SQLITE_* env vars must succeed, stderr: {}",
        String::from_utf8_lossy(&env_allowed.stderr)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn fs2026_max_rss_mb_cap_aborts_with_exit_137() {
    let tmp = TempDir::new().expect("create tempdir");
    let src_dir = tmp.path().join("src");
    fs::create_dir_all(&src_dir).expect("create src/");
    for i in 0..50usize {
        fs::write(
            src_dir.join(format!("m_{i:02}.rs")),
            format!("pub fn rss_fn_{i}(x: u64) -> u64 {{ x.wrapping_add({i}) }}\n"),
        )
        .expect("write rs file");
    }

    // 1 MiB cap is strictly below pmat's own resident footprint on Linux, so
    // `QueryDeadlineGuard::arm_with_limits` fires synchronously at arm time
    // (before any background poll) and aborts with exit code 137.
    let output = pmat_cmd::pmat()
        .args([
            "query",
            "rss_fn",
            "--project-path",
            tmp.path().to_str().expect("utf8 path"),
            "--rebuild-index",
            "--max-rss-mb",
            "1",
        ])
        .output()
        .expect("spawn pmat query --max-rss-mb 1");
    assert_eq!(
        output.status.code(),
        Some(137),
        "expected exit code 137 on RSS cap breach, got {:?}; stderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("exceeded 1 MiB RSS cap"),
        "stderr must report RSS cap breach, got: {stderr}"
    );
}
