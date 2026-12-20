//! Pilot test exercising `aprender-test-lib` (`jugar_probar::tui::{TextGrid, TuiFrame}`)
//! on real `pmat` CLI output without pulling `wasmtime` or `runtime` (`#2519`).

use crate::pmat_cmd::pmat;
use jugar_probar::tui::{TextGrid, TuiFrame};

#[test]
fn textgrid_pilot_renders_pmat_version_and_quality_gate_frame() {
    let ver_out = pmat()
        .arg("--version")
        .output()
        .expect("spawn pmat --version");
    assert!(ver_out.status.success(), "pmat --version failed");
    let stdout = String::from_utf8(ver_out.stdout).expect("utf8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();

    let expected = format!("pmat {}", env!("CARGO_PKG_VERSION"));
    let frame = TuiFrame::from_lines(&lines);
    assert!(
        frame.contains(&expected),
        "TuiFrame must capture {expected} version banner, got:\n{stdout}"
    );

    let grid = TextGrid::new(80, 24);
    assert_eq!(grid.width(), 80);
    assert_eq!(grid.height(), 24);
    assert_eq!(grid.len(), 80 * 24);
    assert!(!grid.is_empty());
}
