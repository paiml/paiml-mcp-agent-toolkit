//! Rattle `second-reading` differential invariance suite (`#2571`).
//!
//! Verifies that `pmat quality-gate --canonical --report-only --quiet` produces
//! byte-identical canonical JSON across:
//! 1. Forward vs reverse file creation order,
//! 2. `RAYON_NUM_THREADS=1` vs default parallelism,
//! 3. Cold vs warm consecutive runs.
//!
//! Includes an explicit negative control that mutates a real defect and asserts
//! the canonical output diverges (anti-vacuity).

use crate::pmat_cmd::pmat;
use std::path::Path;

fn write_fixture_files(root: &Path, files: &[(&str, &str)]) {
    let src = root.join("src");
    std::fs::create_dir_all(&src).expect("create src dir");
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"invariance-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");
    for (name, body) in files {
        std::fs::write(src.join(name), body).expect("write fixture file");
    }
}

fn run_canonical_gate(root: &Path, rayon_threads: Option<&str>) -> String {
    let mut cmd = pmat();
    cmd.args([
        "quality-gate",
        "--canonical",
        "--report-only",
        "--quiet",
        "-p",
    ])
    .arg(root);
    if let Some(threads) = rayon_threads {
        cmd.env("RAYON_NUM_THREADS", threads);
    }
    let output = cmd.output().expect("spawn pmat quality-gate");
    assert!(
        output.status.success(),
        "quality-gate --report-only failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let mut parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("canonical output must be valid JSON");
    assert_eq!(
        parsed["meta"]["canonical"],
        serde_json::json!(true),
        "canonical JSON must emit meta.canonical = true"
    );
    // Times and durations are in `meta`. The rest has to be equal byte for byte.
    parsed.as_object_mut().expect("an object").remove("meta");
    let rendered = serde_json::to_string_pretty(&parsed).expect("re-serialize canonical JSON");
    // Normalize temp-directory root so two distinct tempdirs can be compared byte-for-byte.
    rendered.replace(&root.display().to_string(), "<FIXTURE_ROOT>")
}

#[test]
fn quality_gate_canonical_json_is_invariant_across_order_threads_and_cache() {
    let files: Vec<(&str, &str)> = vec![
        ("a.rs", "pub fn add(x: i32, y: i32) -> i32 { x + y }\n"),
        ("b.rs", "pub fn mul(x: i32, y: i32) -> i32 { x * y }\n"),
        (
            "c.rs",
            "// TODO: simplify helper\npub fn sub(x: i32, y: i32) -> i32 { x - y }\n",
        ),
        ("lib.rs", "pub mod a;\npub mod b;\npub mod c;\n"),
    ];

    let dir_fwd = tempfile::tempdir().expect("tempdir fwd");
    write_fixture_files(dir_fwd.path(), &files);

    let mut rev_files = files.clone();
    rev_files.reverse();
    let dir_rev = tempfile::tempdir().expect("tempdir rev");
    write_fixture_files(dir_rev.path(), &rev_files);

    // 1. Cold run (forward order, default threads)
    let cold_fwd = run_canonical_gate(dir_fwd.path(), None);
    // 2. Warm run (same dir, default threads)
    let warm_fwd = run_canonical_gate(dir_fwd.path(), None);
    assert_eq!(
        cold_fwd, warm_fwd,
        "canonical JSON must be invariant between cold and warm runs"
    );

    // 3. Single-threaded vs default Rayon parallelism
    let single_thread = run_canonical_gate(dir_fwd.path(), Some("1"));
    assert_eq!(
        cold_fwd, single_thread,
        "canonical JSON must be invariant between RAYON_NUM_THREADS=1 and default"
    );

    // 4. Forward vs reverse file creation order
    let rev_out = run_canonical_gate(dir_rev.path(), None);
    assert_eq!(
        cold_fwd, rev_out,
        "canonical JSON must be invariant between forward and reverse file order"
    );

    // 5. Negative control (anti-vacuity): inject a real defect and verify divergence.
    std::fs::write(
        dir_fwd.path().join("src/b.rs"),
        "// FIXME: critical defect\n// HACK: workaround\npub fn mul(x: i32, y: i32) -> i32 { x * y }\n",
    )
    .expect("inject defect");
    let mutated = run_canonical_gate(dir_fwd.path(), None);
    assert_ne!(
        cold_fwd, mutated,
        "negative control failed: injecting real SATD defects must change canonical JSON"
    );
}
