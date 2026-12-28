//! CB-305: Rust code that is commented out.

use super::types::*;
use std::path::Path;

fn row(status: CheckStatus, severity: Severity, message: String) -> ComplianceCheck {
    ComplianceCheck {
        name: "CB-305: Commented-Out Code".into(),
        status,
        message,
        severity,
    }
}

/// How many lines of Rust code are commented out. Code that nothing uses is CB-304.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_commented_out_code(project_path: &Path) -> ComplianceCheck {
    let config = crate::models::deep_context_config::DeepContextConfig::default();
    let threshold = config.dead_code_threshold * 100.0;
    let source_dirs = ["src", "crates", "lean", "lib"].map(|name| project_path.join(name));
    let source_dirs = source_dirs.iter().filter(|dir| dir.is_dir());
    let files = source_dirs.flat_map(|dir| collect_production_rs_files(dir));
    let (mut total, mut commented) = (0, 0);
    for text in files.filter_map(|path| std::fs::read_to_string(path).ok()) {
        let lines: Vec<&str> = text.lines().collect();
        total += filter_production_lines(&lines).len();
        commented += count_block_comment_code_lines(&lines) + count_commented_code_lines(&lines);
    }
    if total == 0 {
        let message = "No Rust code found in src/, crates/, lean/ or lib/: only Rust is checked";
        return row(CheckStatus::Skip, Severity::Info, message.into());
    }
    let share = commented as f64 / total as f64 * 100.0;
    let message = format!(
        "{share:.1}% commented out (~{commented} of {total} lines) [threshold: {threshold:.0}%]"
    );
    if share <= threshold {
        row(CheckStatus::Pass, Severity::Info, message)
    } else if share <= threshold * 2.0 {
        row(CheckStatus::Warn, Severity::Warning, message)
    } else {
        row(CheckStatus::Fail, Severity::Error, message)
    }
}

/// Collect production .rs files (skip test files, falsification modules, SIMD code).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn collect_production_rs_files(src_dir: &Path) -> Vec<std::path::PathBuf> {
    const LEFT_OUT: &[&str] = &[
        "/tests/",
        "/falsification/",
        "_falsification",
        "/quantize/",
        "/simd/",
    ];
    let discovery =
        crate::services::file_discovery::ProjectFileDiscovery::new(src_dir.to_path_buf());
    let mut files = discovery.discover_files().unwrap_or_default();
    files.retain(|path| {
        let name = path.to_string_lossy();
        let is_production = name.ends_with(".rs") && !name.ends_with("_tests.rs");
        is_production && path.is_file() && !LEFT_OUT.iter().any(|part| name.contains(part))
    });
    files
}

/// Filter out test module lines, returning only production lines.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn filter_production_lines<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let mut result = Vec::new();
    let mut in_test_module = false;
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "#[cfg(test)]" {
            in_test_module = true;
            continue;
        }
        if !in_test_module {
            result.push(*line);
        }
    }
    result
}

/// Count lines inside `/* ... */` block comments that look like code.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn count_block_comment_code_lines(lines: &[&str]) -> usize {
    let mut dead_lines = 0usize;
    let mut in_block = false;
    let mut block_lines = 0usize;
    for line in lines {
        let trimmed = line.trim();
        let (new_in_block, add_dead, new_block_lines) =
            process_block_comment_line(trimmed, in_block, block_lines);
        in_block = new_in_block;
        dead_lines += add_dead;
        block_lines = new_block_lines;
    }
    dead_lines
}

fn process_block_comment_line(
    trimmed: &str,
    in_block: bool,
    block_lines: usize,
) -> (bool, usize, usize) {
    if !in_block {
        return handle_outside_block(trimmed);
    }
    handle_inside_block(trimmed, block_lines)
}

fn handle_outside_block(trimmed: &str) -> (bool, usize, usize) {
    let Some(rest) = trimmed.strip_prefix("/*") else {
        return (false, 0, 0);
    };
    if rest.contains("*/") {
        let add = if has_code_markers(rest) { 1 } else { 0 };
        return (false, add, 0);
    }
    (true, 0, 0)
}

fn handle_inside_block(trimmed: &str, block_lines: usize) -> (bool, usize, usize) {
    if trimmed.contains("*/") {
        let add = if block_lines >= 2 { block_lines } else { 0 };
        return (false, add, 0);
    }
    let new_block_lines = if has_code_markers(trimmed) {
        block_lines + 1
    } else {
        block_lines
    };
    (true, 0, new_block_lines)
}

/// Check if text contains code-like markers.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn has_code_markers(text: &str) -> bool {
    const MARKERS: &[&str] = &[
        "fn ", "let ", "if ", "return ", ";", "struct ", "impl ", "pub ",
    ];
    MARKERS.iter().any(|m| text.contains(m))
}

/// Count lines in large blocks of `//` commented-out code (3+ consecutive lines).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn count_commented_code_lines(lines: &[&str]) -> usize {
    let mut dead_lines = 0usize;
    let mut run = 0usize;
    for line in lines {
        if is_commented_out_code(line.trim()) {
            run += 1;
        } else {
            dead_lines += flush_comment_run(run);
            run = 0;
        }
    }
    dead_lines + flush_comment_run(run)
}

/// Flush a run of consecutive code comments (count if >= 3).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn flush_comment_run(run: usize) -> usize {
    if run >= 3 {
        run
    } else {
        0
    }
}

/// Check if a comment line looks like commented-out code.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn is_commented_out_code(trimmed: &str) -> bool {
    let body = if let Some(b) = trimmed.strip_prefix("// ") {
        b
    } else if let Some(b) = trimmed.strip_prefix("//\t") {
        b
    } else {
        return false;
    };
    const CODE_MARKERS: &[&str] = &["fn ", "let ", "if ", "return ", ";", "{", "}"];
    CODE_MARKERS.iter().any(|m| body.contains(m))
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filter_production_lines_basic() {
        let lines = vec![
            "fn main() {}",
            "let x = 1;",
            "#[cfg(test)]",
            "mod tests {",
            "    #[test]",
            "    fn test_something() {}",
            "}",
        ];
        let result = filter_production_lines(&lines);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_filter_production_lines_no_test_module() {
        let lines = vec!["fn main() {}", "let x = 1;"];
        let result = filter_production_lines(&lines);
        assert_eq!(result.len(), 2);
    }

    /// A project without Rust code passed as if it had been read.
    #[test]
    fn only_rust_is_checked() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("src")).expect("src");
        std::fs::write(dir.path().join("src/a.py"), "# x = 1\n").expect("a.py");
        let check = check_commented_out_code(dir.path());
        assert_eq!(check.status, CheckStatus::Skip, "{}", check.message);
        std::fs::write(dir.path().join("src/a.rs"), "pub fn a() {}\n").expect("a.rs");
        let check = check_commented_out_code(dir.path());
        assert_eq!(check.status, CheckStatus::Pass, "{}", check.message);
        let old = "pub fn a() {}\n// let a = 1;\n// let b = 2;\n// let c = 3;\n";
        std::fs::write(dir.path().join("src/a.rs"), old).expect("a.rs");
        let check = check_commented_out_code(dir.path());
        assert_eq!(check.status, CheckStatus::Fail, "{}", check.message);
    }
}
