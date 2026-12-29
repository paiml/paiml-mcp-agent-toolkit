// CB-803: Return Statement
// CB-804: var Declaration
// CB-805: Blocking in Future
//
// Included from scala_best_practices.rs — no `use` imports or `#!` attributes.

// =============================================================================
// CB-803: Return Statement
// =============================================================================

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
/// Detect cb803 return statement.
pub fn detect_cb803_return_statement(project_path: &Path) -> Vec<CbPatternViolation> {
    flag_scala_lines(project_path, "CB-803", Severity::Info, |line| {
        contains_return_keyword(line)
            .then(|| "Explicit `return` — anti-idiomatic in Scala".to_string())
    })
}

/// Check for `return` as a standalone keyword, not inside string literals or comments.
fn contains_return_keyword(line: &str) -> bool {
    // An even number of quotes before it: not inside a string literal (simple heuristic)
    positions_of_word(line, "return").any(|at| line[..at].matches('"').count().is_multiple_of(2))
}

// =============================================================================
// CB-804: var Declaration
// =============================================================================

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
/// Detect cb804 var declaration.
pub fn detect_cb804_var_declaration(project_path: &Path) -> Vec<CbPatternViolation> {
    flag_scala_lines(project_path, "CB-804", Severity::Warning, |line| {
        contains_var_keyword(line)
            .then(|| "`var` declaration — prefer `val` for immutability".to_string())
    })
}

/// Check for `var` as a standalone keyword at declaration position.
fn contains_var_keyword(line: &str) -> bool {
    // Match lines starting with var or containing var after whitespace/keywords
    let trimmed = line.trim();
    if trimmed.starts_with("var ") {
        return true;
    }
    // Also catch: `private var`, `protected var`, `override var`, etc.
    let modifiers = [
        "private var ",
        "protected var ",
        "override var ",
        "lazy var ",
    ];
    modifiers.iter().any(|m| trimmed.contains(m))
}

// =============================================================================
// CB-805: Blocking in Future
// =============================================================================

/// Blocking calls that should not appear inside Future blocks.
const BLOCKING_CALLS: &[&str] = &[
    "Thread.sleep",
    "Await.result",
    "Await.ready",
    ".wait()",
    "synchronized",
];

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
/// Detect cb805 blocking in future.
pub fn detect_cb805_blocking_in_future(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for (file, content) in scala_sources(project_path) {
        detect_blocking_in_future_content(&content, &file, &mut violations);
    }
    violations
}

fn detect_blocking_in_future_content(
    content: &str,
    rel: &str,
    violations: &mut Vec<CbPatternViolation>,
) {
    let mut depth: i32 = 0;
    // The brace depth at which the current Future block started
    let mut future: Option<i32> = None;

    for (i, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if ["//", "/*", "*"]
            .iter()
            .any(|mark| trimmed.starts_with(mark))
        {
            continue;
        }
        if trimmed.contains("Future {") || trimmed.contains("Future.apply {") {
            future = future.or(Some(depth));
        }
        for c in trimmed.chars() {
            depth += i32::from(c == '{') - i32::from(c == '}');
            if c == '}' {
                future = future.filter(|start| depth > *start);
            }
        }
        if future.is_none() {
            continue;
        }
        let blocking = BLOCKING_CALLS
            .iter()
            .filter(|call| trimmed.contains(**call));
        violations.extend(blocking.map(|call| CbPatternViolation {
            pattern_id: "CB-805".to_string(),
            file: rel.to_string(),
            line: i + 1,
            description: format!(
                "Blocking call `{call}` inside Future — use non-blocking alternative"
            ),
            severity: Severity::Warning,
        }));
    }
}
