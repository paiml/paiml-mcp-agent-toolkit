
/// Extract numeric level from "target_level: L3" or "current_level: L1" patterns.
/// Count `{` and `}` on a line, ignoring those inside string/char literals.
/// Handles Rust string forms: "...", '...', r"...", r#"..."#, r##"..."## etc.
/// Returns (open_count, close_count).
fn count_braces_outside_literals(line: &str) -> (i64, i64) {
    let bytes = line.as_bytes();
    let (mut opens, mut closes) = (0i64, 0i64);
    let mut i = 0;
    while i < bytes.len() {
        if let Some(end) = end_of_literal(line, i) {
            i = end;
            continue;
        }
        opens += i64::from(bytes[i] == b'{');
        closes += i64::from(bytes[i] == b'}');
        i += 1;
    }
    (opens, closes)
}

/// Where the string or character that starts at `at` ends. One without an end on
/// this line takes the rest of it.
fn end_of_literal(line: &str, at: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let quote = bytes[at];
    if quote == b'r' {
        let hashes = bytes[at + 1..].iter().take_while(|b| **b == b'#').count();
        let body = at + hashes + 2;
        if bytes.get(body - 1) != Some(&b'"') {
            return None;
        }
        let closing = format!("\"{}", "#".repeat(hashes));
        let end = line[body..].find(&closing);
        return Some(end.map_or(line.len(), |end| body + end + closing.len()));
    }
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut i = at + 1;
    while i < bytes.len() && bytes[i] != quote {
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }
    Some((i + 1).min(bytes.len()))
}

fn extract_level(content: &str, field: &str) -> Option<u8> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with(field) {
            // Parse "target_level: L3" or "target_level: \"L3\""
            if let Some(val) = trimmed.split(':').nth(1) {
                let val = val.trim().trim_matches('"').trim_matches('\'');
                if let Some(digit) = val.strip_prefix('L') {
                    return digit.parse().ok();
                }
                // Also try plain number
                return val.parse().ok();
            }
        }
    }
    None
}

/// CB-1338: No Ghost Bindings
///
/// Checks binding.yaml entries reference functions that exist in source.
/// A "ghost binding" is a binding.yaml entry for a function that doesn't exist.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_no_ghost_bindings(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1338: No Ghost Bindings";
    let candidates = ["binding.yaml", "contracts/binding.yaml"];
    let mut paths = candidates.iter().map(|file| project_path.join(file));
    let Some(binding_path) = paths.find(|path| path.exists()) else {
        return ComplianceCheck::skip(name, "No binding.yaml found");
    };
    let Ok(content) = fs::read_to_string(&binding_path) else {
        return ComplianceCheck::warn(name, "Could not read binding.yaml");
    };

    let sources = sources_of_implemented_bindings(&content);
    let is_ghost = |source: &&String| !project_path.join(source).exists();
    let ghosts = sources.iter().flatten().filter(is_ghost).count();

    if sources.is_empty() {
        ComplianceCheck::pass(name, "No implemented bindings to verify")
    } else if ghosts == 0 {
        ComplianceCheck::pass(
            name,
            format!("{} binding(s) verified, 0 ghosts", sources.len()),
        )
    } else {
        ComplianceCheck::warn(
            name,
            format!(
                "{ghosts}/{} binding(s) are ghosts (source files missing)",
                sources.len()
            ),
        )
    }
}

/// For each entry with `status: implemented`, the source file that it names above.
fn sources_of_implemented_bindings(yaml: &str) -> Vec<Option<String>> {
    let mut sources = Vec::new();
    let mut current: Option<String> = None;
    for line in yaml.lines().map(str::trim) {
        if line.starts_with("source_file:") || line.starts_with("file:") {
            let value = line.split(':').nth(1).unwrap_or_default().trim();
            current = Some(value.trim_matches('"').trim_matches('\'').to_string());
        } else if line.starts_with("status:") && line.contains("implemented") {
            sources.push(current.clone());
        } else if line.starts_with("- name:") || line.starts_with("- module_path:") {
            current = None;
        }
    }
    sources
}

/// CB-1339: No Placeholder Preconditions
///
/// Checks contracts for generic placeholder preconditions like !is_empty().
/// Domain-specific equations should have real preconditions, not boilerplate.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_no_placeholder_preconditions(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1339: No Placeholder Preconditions";
    let contracts_dir = project_path.join("contracts");
    if !contracts_dir.exists() {
        return ComplianceCheck::skip(name, "No contracts/ directory");
    }

    let mut total = 0usize;
    let mut placeholders = 0usize;
    for (_, content) in yaml_files(&contracts_dir) {
        for line in content.lines().map(str::trim).filter(|line| may_be_precondition(line)) {
            placeholders += usize::from(is_placeholder(line));
            total += usize::from(line.contains("precondition") || line.len() > 5);
        }
    }

    if total == 0 {
        return ComplianceCheck::pass(name, "No preconditions to check");
    }
    if placeholders == 0 {
        return ComplianceCheck::pass(name, format!("{total} precondition(s), 0 placeholders"));
    }
    let ratio = placeholders as f64 / total as f64;
    let message = format!(
        "{placeholders}/{total} precondition(s) are placeholders ({:.0}%)",
        ratio * 100.0
    );
    if ratio > 0.5 {
        ComplianceCheck::fail(name, message)
    } else {
        ComplianceCheck::warn(name, message)
    }
}

fn may_be_precondition(line: &str) -> bool {
    let starts = ["- \"", "- '", "precondition"];
    starts.iter().any(|start| line.starts_with(start))
}

/// A precondition that asks only for some input.
fn is_placeholder(line: &str) -> bool {
    [
        "!input.is_empty()",
        "!x.is_empty()",
        "input.len() > 0",
        "x.len() > 0",
        "!is_empty()",
    ]
    .iter()
    .any(|placeholder| line.contains(placeholder))
}

/// Path and text of each YAML file, at most three levels down.
fn yaml_files(dir: &Path) -> impl Iterator<Item = (std::path::PathBuf, String)> {
    let entries = walkdir::WalkDir::new(dir).max_depth(3).into_iter();
    entries.flatten().filter_map(|entry| {
        let path = entry.into_path();
        let is_yaml = path.extension().is_some_and(|e| e == "yaml" || e == "yml");
        let content = is_yaml.then(|| fs::read_to_string(&path).ok())??;
        Some((path, content))
    })
}

/// Per-crate enforcement measurement result.
struct CratePenetration {
    name: String,
    call_sites: usize,
    total_fns: usize,
    is_cli: bool,
}

/// Count contract enforcement call sites (debug_assert!, contract macros) in a directory tree.
fn count_enforcement(dir: &Path, calls: &mut usize, fns: &mut usize) {
    let is_test = |entry: &walkdir::DirEntry| {
        entry.depth() > 0 && entry.file_name().to_string_lossy().contains("test")
    };
    let entries = walkdir::WalkDir::new(dir).into_iter().filter_entry(|entry| !is_test(entry));
    for entry in entries.flatten() {
        if entry.path().extension().is_some_and(|e| e == "rs") {
            let content = fs::read_to_string(entry.path()).unwrap_or_default();
            count_enforcement_in_source(&content, calls, fns);
        }
    }
}

/// Count fn definitions and enforcement call sites in source text, skipping test modules.
fn count_enforcement_in_source(content: &str, calls: &mut usize, fns: &mut usize) {
    let is_comment = |line: &str| ["//", "/*", "*"].iter().any(|start| line.starts_with(start));
    for line in lines_outside_test_modules(content).filter(|line| !is_comment(line)) {
        *fns += usize::from(is_fn_definition(line));
        *calls += usize::from(is_enforcement_call(line));
    }
}

/// Check if a trimmed line is a Rust function definition.
fn is_fn_definition(t: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "fn ", "pub fn ", "async fn ", "pub async fn ",
        "const fn ", "pub const fn ", "unsafe fn ", "pub unsafe fn ",
        "pub(crate) fn ", "pub(super) fn ",
        "pub(crate) async fn ", "pub(crate) const fn ", "pub(crate) unsafe fn ",
    ];
    PREFIXES.iter().any(|p| t.starts_with(p)) && (t.contains('(') || t.contains('<'))
}

/// Check if a line contains contract enforcement patterns.
/// Matches actual enforcement macros, not data field names like contract_value.
fn is_enforcement_call(line: &str) -> bool {
    line.contains("debug_assert!") || line.contains("contract_pre_")
        || line.contains("contract_post_") || line.contains("#[contract")
        || line.contains("::contract(") || line.contains("requires!")
        || line.contains("ensures!")
}

/// Measure per-crate penetration for workspace projects.
fn measure_workspace_crates(project_path: &Path, members: &[String]) -> Vec<CratePenetration> {
    let mut results = Vec::new();
    // Root crate (the "." member)
    let root_src = project_path.join("src");
    if root_src.exists() {
        let mut calls = 0usize;
        let mut fns = 0usize;
        count_enforcement(&root_src, &mut calls, &mut fns);
        let pkg_name = project_path.file_name()
            .and_then(|n| n.to_str()).unwrap_or("root").to_string();
        let is_cli = pkg_name.ends_with("-cli") || pkg_name == "cli";
        results.push(CratePenetration { name: pkg_name, call_sites: calls, total_fns: fns, is_cli });
    }
    for member in members {
        if member == "." { continue; }
        let member_src = project_path.join(member).join("src");
        if !member_src.exists() { continue; }
        let mut calls = 0usize;
        let mut fns = 0usize;
        count_enforcement(&member_src, &mut calls, &mut fns);
        if fns == 0 { continue; }
        let crate_name = Path::new(member).file_name()
            .and_then(|n| n.to_str()).unwrap_or(member).to_string();
        let is_cli = crate_name.ends_with("-cli") || crate_name == "cli";
        results.push(CratePenetration { name: crate_name, call_sites: calls, total_fns: fns, is_cli });
    }
    results
}

/// Build per-crate detail string for CB-1340 message.
fn format_per_crate_detail(crates: &[CratePenetration]) -> String {
    if crates.len() <= 1 { return String::new(); }
    let parts: Vec<String> = crates.iter()
        .filter(|cr| cr.total_fns > 0)
        .map(|cr| {
            let pct = cr.call_sites as f64 / cr.total_fns as f64 * 100.0;
            let marker = if cr.is_cli { " [CLI]" } else { "" };
            format!("{}:{:.0}%{}", cr.name, pct, marker)
        })
        .collect();
    format!(" | per-crate: {}", parts.join(", "))
}

/// Find crates failing penetration thresholds.
/// CLI crates (*-cli): ≥95%. Significant crates (≥50 fns): ≥10%.
/// Small/bench crates: skip.
fn find_failing_crates(crates: &[CratePenetration]) -> (Vec<String>, Vec<String>) {
    let mut cli_fails = Vec::new();
    let mut non_cli_fails = Vec::new();
    for cr in crates {
        if cr.total_fns == 0 { continue; }
        let is_bench = cr.name.contains("bench");
        let is_small = cr.total_fns < 50;
        if !cr.is_cli && (is_bench || is_small) { continue; }
        let pct = cr.call_sites as f64 / cr.total_fns as f64 * 100.0;
        let threshold = if cr.is_cli { 95.0 } else { 10.0 };
        if pct < threshold {
            let msg = format!("{}: {:.1}% (need ≥{:.0}%)", cr.name, pct, threshold);
            if cr.is_cli { cli_fails.push(msg); } else { non_cli_fails.push(msg); }
        }
    }
    (cli_fails, non_cli_fails)
}
