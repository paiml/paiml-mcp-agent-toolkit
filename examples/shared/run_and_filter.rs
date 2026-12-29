//! Runs the check of a demo and shows its rows.

use std::path::Path;
use std::process::Command;

/// Run `pmat comply check` on `root` and echo only lines that mention the
/// given CB numeric ids. Missing `pmat` isn't fatal — we still print the
/// notes so the example is useful as documentation even without a build.
pub(crate) fn run_and_filter(root: &Path, cb_ids: &[u32]) {
    let binary = option_env!("CARGO_BIN_EXE_pmat").unwrap_or("pmat");
    let out = Command::new(binary)
        .args(["comply", "check", "-p"])
        .arg(root)
        .args(["-f", "text"])
        .output();

    let output = match out {
        Ok(o) => o,
        Err(e) => {
            println!("  (pmat not found on PATH: {e}; skipping run)");
            return;
        }
    };
    println!("  exit status: {}", output.status);

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let targets: Vec<String> = cb_ids.iter().map(|n| format!("CB-{}:", n)).collect();
    let rows: Vec<&str> = stdout
        .lines()
        .chain(stderr.lines())
        .filter(|l| targets.iter().any(|t| l.contains(t)))
        .collect();
    if rows.is_empty() {
        println!("  (no matching CB rows — likely a pmat build predating PR #302)");
    } else {
        for line in rows {
            println!("    {}", line.trim_start());
        }
    }
}
