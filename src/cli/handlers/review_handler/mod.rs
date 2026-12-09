//! `pmat review`: a machine review step on a PR diff (#2176, slice of #2174).
//!
//! Exit 0 = pass, 1 = blocked, 2 = could not measure. Exit 2 is never a pass:
//! an empty diff, an unparseable diff, an unknown SHA or a failed git call all
//! exit 2. The parser and the checks are pure over the unified diff text; only
//! `git_stdout` touches the repository.

#[cfg(test)]
mod tests;

use std::time::Instant;

/// Added non-test source lines a diff may carry before the size cap blocks it.
pub const SIZE_CAP_ADDED_LINES: usize = 200;

/// Verdict of one review run. `exit_code` is the process contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Blocked,
    NotMeasured,
}

impl Verdict {
    #[must_use]
    pub fn exit_code(self) -> i32 {
        match self {
            Self::Pass => 0,
            Self::Blocked => 1,
            Self::NotMeasured => 2,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Blocked => "blocked",
            Self::NotMeasured => "not_measured",
        }
    }
}

/// One line added by the diff, with its position on the new side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedLine {
    pub file: String,
    pub line: usize,
    pub text: String,
}

/// One result from a check. Later checks reuse this shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub class: &'static str,
    pub file: String,
    pub line: usize,
    pub message: String,
    pub blocking: bool,
}

/// The outcome of one review run, before it is rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub verdict: Verdict,
    pub pr: Option<u64>,
    pub added_source_lines: usize,
    pub findings: Vec<Finding>,
}

/// A report for a run that could not measure. Exit 2, never a pass.
#[must_use]
pub fn not_measured(reason: String, pr: Option<u64>) -> Report {
    Report {
        verdict: Verdict::NotMeasured,
        pr,
        added_source_lines: 0,
        findings: vec![Finding {
            class: "not-measured",
            file: String::new(),
            line: 0,
            message: reason,
            blocking: false,
        }],
    }
}

/// Evaluate a diff (or the reason it could not be read) against every check.
#[must_use]
pub fn evaluate(diff: Result<String, String>, pr: Option<u64>) -> Report {
    let parsed = diff.and_then(|text| parse_added_lines(&text));
    let added = match parsed {
        Ok(added) => added,
        Err(reason) => return not_measured(reason, pr),
    };
    let (counted, cap) = check_size_cap(&added, SIZE_CAP_ADDED_LINES);
    let findings: Vec<Finding> = cap.into_iter().collect();
    let verdict = if findings.iter().any(|f| f.blocking) {
        Verdict::Blocked
    } else {
        Verdict::Pass
    };
    Report {
        verdict,
        pr,
        added_source_lines: counted,
        findings,
    }
}

/// Parse a unified diff into the lines it adds. Errors name why the text is
/// not a diff: empty, no file or hunk header, a malformed hunk, or a hunk that
/// ends before its header says it should.
pub fn parse_added_lines(diff: &str) -> Result<Vec<AddedLine>, String> {
    if diff.trim().is_empty() {
        return Err("empty diff: nothing to review".to_string());
    }
    let mut added = Vec::new();
    let mut file: Option<String> = None;
    let mut saw_header = false;
    let mut new_line = 0usize;
    // Lines the current hunk still owes on the old and the new side.
    let (mut old_left, mut new_left) = (0usize, 0usize);
    for raw in diff.lines() {
        if old_left > 0 || new_left > 0 {
            let marker = raw.as_bytes().first().copied();
            let (old_step, new_step) = match marker {
                Some(b'+') => (0, 1),
                Some(b'-') => (1, 0),
                Some(b'\\') => (0, 0),
                None | Some(b' ') => (1, 1),
                _ => return Err(format!("malformed hunk line: {raw}")),
            };
            if old_step > old_left || new_step > new_left {
                return Err(format!("hunk has more lines than its header says: {raw}"));
            }
            old_left -= old_step;
            new_left -= new_step;
            if new_step == 1 {
                if let (Some(b'+'), Some(path)) = (marker, file.as_ref()) {
                    added.push(AddedLine {
                        file: path.clone(),
                        line: new_line,
                        text: raw.strip_prefix('+').unwrap_or_default().to_string(),
                    });
                }
                new_line += 1;
            }
        } else if let Some(path) = raw.strip_prefix("+++ ") {
            file = parse_new_path(path);
            saw_header = true;
        } else if raw.starts_with("diff --git ") || raw.starts_with("--- ") {
            if raw.starts_with("diff --git ") {
                file = None;
            }
            saw_header = true;
        } else if raw.starts_with("@@") {
            let (start, old_count, new_count) = parse_hunk_header(raw)?;
            new_line = start;
            old_left = old_count;
            new_left = new_count;
            saw_header = true;
        } else if matches!(raw.as_bytes().first(), Some(b'+' | b'-' | b' ')) {
            // A content line outside any hunk: the hunk ended early or the text is not a diff.
            return Err(format!("stray diff line outside a hunk: {raw}"));
        }
    }
    if old_left > 0 || new_left > 0 {
        return Err("truncated diff: a hunk ends before its header says".to_string());
    }
    if !saw_header {
        return Err("unparseable diff: no file or hunk header".to_string());
    }
    Ok(added)
}

/// The new-side path from a `+++ b/<path>` line. `/dev/null` is a deletion.
fn parse_new_path(path: &str) -> Option<String> {
    let path = path.trim_end_matches('\t');
    if path == "/dev/null" {
        None
    } else {
        Some(path.strip_prefix("b/").unwrap_or(path).to_string())
    }
}

/// `@@ -old[,n] +new[,m] @@` to (new start, old count, new count).
fn parse_hunk_header(line: &str) -> Result<(usize, usize, usize), String> {
    let mut parts = line.split_whitespace();
    let old = parts
        .nth(1)
        .and_then(|t| t.strip_prefix('-'))
        .and_then(parse_range);
    let new = parts
        .next()
        .and_then(|t| t.strip_prefix('+'))
        .and_then(parse_range);
    match (old, new) {
        (Some((_, old_count)), Some((new_start, new_count))) => {
            Ok((new_start, old_count, new_count))
        }
        _ => Err(format!("malformed hunk header: {line}")),
    }
}

/// `start` or `start,count` (count defaults to 1).
fn parse_range(spec: &str) -> Option<(usize, usize)> {
    match spec.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((spec.parse().ok()?, 1)),
    }
}

/// Paths exempt from the size cap: test files and test directories, lockfiles,
/// and data tables. Pure over the path text.
#[must_use]
pub fn is_exempt_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let Some((file, dirs)) = parts.split_last() else {
        return false;
    };
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    let in_test_dir = dirs
        .iter()
        .any(|d| matches!(*d, "tests" | "benches" | "fixtures"));
    let test_file = matches!(*file, "tests.rs" | "test.rs")
        || file.ends_with("_test.rs")
        || file.ends_with("_tests.rs")
        || (file.starts_with("test_") && file.ends_with(".rs"));
    let lockfile = file.ends_with(".lock")
        || matches!(*file, "package-lock.json" | "pnpm-lock.yaml" | "go.sum");
    let data_table = matches!(ext, "tsv" | "csv" | "json" | "yaml" | "yml" | "md");
    in_test_dir || test_file || lockfile || data_table
}

/// Count the added lines outside exempt paths. Returns the count and, when it
/// exceeds `cap`, a blocking finding.
#[must_use]
pub fn check_size_cap(added: &[AddedLine], cap: usize) -> (usize, Option<Finding>) {
    let counted = added.iter().filter(|l| !is_exempt_path(&l.file)).count();
    if counted <= cap {
        return (counted, None);
    }
    let finding = Finding {
        class: "size-cap",
        file: String::new(),
        line: 0,
        message: format!("{counted} added non-test source lines exceed the cap of {cap}"),
        blocking: true,
    };
    (counted, Some(finding))
}

/// Human-readable report, one finding per line.
#[must_use]
pub fn render_md(report: &Report) -> String {
    let mut lines = vec![
        "# pmat review".to_string(),
        format!(
            "verdict: {} (exit {})",
            report.verdict.label(),
            report.verdict.exit_code()
        ),
    ];
    if let Some(pr) = report.pr {
        lines.push(format!("pr: #{pr}"));
    }
    lines.push(format!(
        "added non-test source lines: {} (cap {SIZE_CAP_ADDED_LINES})",
        report.added_source_lines
    ));
    for finding in &report.findings {
        let severity = if finding.blocking { "blocking" } else { "info" };
        lines.push(format!(
            "- [{severity}] {}: {}",
            finding.class, finding.message
        ));
    }
    lines.join("\n")
}

/// Machine-readable report: the verdict, exit code, count and findings.
#[must_use]
pub fn render_json(report: &Report) -> String {
    let findings: Vec<serde_json::Value> = report
        .findings
        .iter()
        .map(|f| {
            serde_json::json!({
                "class": f.class,
                "file": f.file,
                "line": f.line,
                "message": f.message,
                "blocking": f.blocking,
            })
        })
        .collect();
    serde_json::json!({
        "verdict": report.verdict.label(),
        "exit_code": report.verdict.exit_code(),
        "pr": report.pr,
        "cap": SIZE_CAP_ADDED_LINES,
        "added_source_lines": report.added_source_lines,
        "findings": findings,
    })
    .to_string()
}

/// Run one git command and return its stdout, or why it failed.
fn git_stdout(args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("git")
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Resolve a SHA to a full commit id. Anything that is not a commit is an error.
fn resolve_commit(sha: &str) -> Result<String, String> {
    if sha.is_empty() || sha.starts_with('-') {
        return Err(format!("not a commit: {sha:?}"));
    }
    let spec = format!("{sha}^{{commit}}");
    git_stdout(&["rev-parse", "--verify", "--quiet", &spec])
        .map(|out| out.trim().to_string())
        .map_err(|_| format!("unknown commit: {sha}"))
}

/// Entry point for `pmat review`: diff the two commits, evaluate, print, and
/// return the exit code. A run that overran `budget_sec` is not measured.
#[must_use]
pub fn run_review(base: &str, head: &str, pr: Option<u64>, format: &str, budget_sec: u64) -> i32 {
    let started = Instant::now();
    let diff = match (resolve_commit(base), resolve_commit(head)) {
        (Ok(b), Ok(h)) => git_stdout(&["diff", "--no-ext-diff", "--no-color", &b, &h]),
        (Err(e), _) | (_, Err(e)) => Err(e),
    };
    let mut report = evaluate(diff, pr);
    if started.elapsed().as_secs() > budget_sec {
        report = not_measured(format!("review overran the {budget_sec}s budget"), pr);
    }
    let text = if format == "json" {
        render_json(&report)
    } else {
        render_md(&report)
    };
    println!("{text}");
    report.verdict.exit_code()
}
