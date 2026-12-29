/// CB-1326: Badge Contract
///
/// Checks that README has required badges (CI status, version, license).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_badge_contract(project_path: &Path) -> ComplianceCheck {
    let readme_path = project_path.join("README.md");
    if !readme_path.exists() {
        return ComplianceCheck {
            name: "CB-1326: Badge Contract".into(),
            status: CheckStatus::Skip,
            message: "No README.md found".into(),
            severity: Severity::Info,
        };
    }

    let content = match fs::read_to_string(&readme_path) {
        Ok(c) => c,
        Err(_) => {
            return ComplianceCheck {
                name: "CB-1326: Badge Contract".into(),
                status: CheckStatus::Skip,
                message: "Could not read README.md".into(),
                severity: Severity::Info,
            };
        }
    };

    let mut present: Vec<&str> = Vec::new();
    let mut missing: Vec<&str> = Vec::new();

    // Check for common badge types
    let badge_checks: &[(&str, &[&str])] = &[
        ("CI status", &["actions/workflows", "github.com/", "ci.svg", "build.svg", "passing"]),
        ("version/crate", &["crates.io", "version", "crate-"]),
        ("license", &["license", "License"]),
    ];

    for (name, patterns) in badge_checks {
        let found = patterns.iter().any(|p| content.contains(p));
        if found {
            present.push(name);
        } else {
            missing.push(name);
        }
    }

    if missing.is_empty() {
        ComplianceCheck {
            name: "CB-1326: Badge Contract".into(),
            status: CheckStatus::Pass,
            message: format!("All required badges present: {}", present.join(", ")),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: "CB-1326: Badge Contract".into(),
            status: CheckStatus::Warn,
            message: format!(
                "Missing badge(s): {}. Present: {}",
                missing.join(", "),
                present.join(", ")
            ),
            severity: Severity::Warning,
        }
    }
}

/// CB-1333: Hook Single Writer
///
/// Checks that hook files are written by a single codepath (HookRegistry pattern).
/// Detects multiple independent hook writers by scanning for fs::write to hooks dir.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_hook_single_writer(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1333: Hook Single Writer";
    if !project_path.join("src").exists() {
        return ComplianceCheck::skip(name, "No src/ directory (not a Rust project)");
    }

    // Count files that write to hooks directory
    let writers: Vec<String> = production_sources(project_path)
        .filter(|(_, content)| writes_a_hook(content))
        .map(|(path, _)| path.display().to_string())
        .collect();

    if writers.len() <= 1 {
        ComplianceCheck::pass(
            name,
            format!("{} hook writer module(s) found (target: 1)", writers.len()),
        )
    } else {
        ComplianceCheck::warn(
            name,
            format!(
                "{} hook writer modules (should be 1): {}",
                writers.len(),
                writers.join(", ")
            ),
        )
    }
}

/// Whether production code in `content` writes to `.git/hooks`.
///
/// Counts write operations targeting hook paths or tmp paths (for atomic writes).
/// Excludes writes to arbitrary user paths like output_path (prompt generators
/// mention hooks in strings).
fn writes_a_hook(content: &str) -> bool {
    let has = |text: &str, words: &[&str]| words.iter().any(|word| text.contains(word));
    has(
        content,
        &["hooks/pre-commit", "hooks/pre-push", "hooks/post-commit"],
    ) && lines_outside_test_modules(content).any(|line| {
        !line.starts_with("//")
            && has(line, &["fs::write", "write_all", "OpenOptions", "fs::rename"])
            && has(
                line,
                &["hook_path", "precommit", "pre_commit", "hooks/", "tmp_path"],
            )
    })
}

/// The trimmed lines outside the block that follows a `#[cfg(test)]`.
fn lines_outside_test_modules(content: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0i64;
    let mut is_announced = false;
    // The depth at which the current test module started
    let mut test_module: Option<i64> = None;
    content.lines().map(str::trim).filter(move |line| {
        is_announced |= line.contains("#[cfg(test)]");
        let before = depth;
        let (opens, closes) = count_braces_outside_literals(line);
        depth += opens - closes;
        if is_announced && depth > before {
            test_module = Some(before);
            is_announced = false;
        }
        test_module = test_module.filter(|start| depth > *start);
        test_module.is_none()
    })
}

/// CB-1336: Hook No Shell Injection
///
/// Checks that hook generation code doesn't have unescaped template substitution.
/// Looks for `replace("{{` patterns without shell escaping.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_hook_no_injection(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1336: Hook No Injection";
    if !project_path.join("src").exists() {
        return ComplianceCheck::skip(name, "No src/ directory");
    }

    let mut risks: Vec<String> = Vec::new();
    for (path, content) in production_sources(project_path) {
        // Look for template substitution in hook-related code
        let is_hook_code = content.contains("hook")
            && (content.contains("pre-commit") || content.contains("pre-push"));
        if !is_hook_code {
            continue;
        }
        let lines = content.lines().enumerate();
        let unescaped = lines.filter(|(_, line)| is_unescaped_substitution(line));
        risks.extend(unescaped.map(|(i, _)| format!("{}:{}", file_name_of(&path), i + 1)));
    }

    if risks.is_empty() {
        ComplianceCheck::pass(name, "No unescaped template substitution in hook code")
    } else {
        ComplianceCheck::warn(
            name,
            format!(
                "{} unescaped template substitution(s): {}",
                risks.len(),
                risks.join(", ")
            ),
        )
    }
}

fn is_unescaped_substitution(line: &str) -> bool {
    let has = |word: &str| line.contains(word);
    let is_escaped = has("shell_escape") || has("escape(");
    // Numeric-only substitutions (bool/float .to_string())
    let is_number = has(".to_string()") && !has("mode") && !has("path");
    has(".replace(") && has("{{") && !is_escaped && !is_number
}

/// Path in the project and text of each Rust file in `src/`, without tests and
/// without these checks, which contain what they look for as strings.
fn production_sources(project_path: &Path) -> impl Iterator<Item = (std::path::PathBuf, String)> + '_ {
    let files = walkdir::WalkDir::new(project_path.join("src")).into_iter();
    files.flatten().filter_map(move |entry| {
        let path = entry.path().strip_prefix(project_path).ok()?;
        let text = path.to_string_lossy();
        let is_excluded = ["test", "check_commit_enforcement", "check_handlers"]
            .iter()
            .any(|word| text.contains(word));
        if is_excluded || path.extension().is_none_or(|e| e != "rs") {
            return None;
        }
        let content = fs::read_to_string(entry.path()).ok()?;
        Some((path.to_path_buf(), content))
    })
}

/// Does this source file write a hook path directly, in production code?
///
/// Split out of `check_hook_atomic_writes`'s directory walk so that neither
/// half carries the other's nesting: the walk is a walk, and this is the
/// judgement. Behaviour is unchanged — a file qualifies when it mentions a
/// hook path, writes with `fs::write`, has no `rename`/`atomic_write` anywhere,
/// and the write is reached outside comments and outside `#[cfg(test)]`.
fn writes_a_hook_non_atomically(content: &str) -> bool {
    let has = |text: &str, words: &[&str]| words.iter().any(|word| text.contains(word));
    let is_hook_code = has(content, &["hooks/pre-commit", "hooks/pre-push"]);
    if !is_hook_code || has(content, &["rename", "atomic_write"]) {
        return false;
    }
    let hook_paths = ["hook_path", "precommit", "pre_commit", "hooks/"];
    lines_outside_test_modules(content)
        .any(|line| !line.starts_with("//") && line.contains("fs::write") && has(line, &hook_paths))
}

/// CB-1334: Hook Atomic Writes
///
/// Checks that hook file writes use write-then-rename (atomic) pattern,
/// not direct fs::write to the hook path. Scans src/ for fs::write calls
/// to .git/hooks/ paths without a tmp+rename pattern nearby.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_hook_atomic_writes(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1334: Hook Atomic Writes";
    if !project_path.join("src").exists() {
        return ComplianceCheck::skip(name, "No src/ directory");
    }
    let non_atomic: Vec<String> = production_sources(project_path)
        .filter(|(_, content)| writes_a_hook_non_atomically(content))
        .map(|(path, _)| file_name_of(&path))
        .collect();
    if non_atomic.is_empty() {
        return ComplianceCheck::pass(
            name,
            "All hook writes use atomic pattern or no direct writes found",
        );
    }
    ComplianceCheck::warn(
        name,
        format!(
            "{} file(s) write hooks non-atomically (use write-then-rename): {}",
            non_atomic.len(),
            non_atomic.join(", ")
        ),
    )
}
