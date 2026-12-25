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
