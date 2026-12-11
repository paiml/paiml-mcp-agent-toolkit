//! `pmat review`: a machine review step on a PR diff (#2176, slice of #2174).
//!
//! Exit 0 = pass, 1 = blocked, 2 = could not measure. Exit 2 is never a pass:
//! an empty diff, an unparseable diff, an unknown SHA or a failed git call all
//! exit 2. The parser and the checks are pure over the unified diff text; only
//! `git_stdout` touches the repository.

#[cfg(test)]
mod tests;

use std::path::Path;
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

/// Version of the JSON receipt. Bump when a field changes meaning.
pub const SCHEMA_VERSION: u32 = 1;

/// Every check `evaluate` runs, in order.
pub const CHECKS: &[&str] = &["size-cap"];

/// What one run measured: the resolved commits and which checks ran. A reader
/// of a pass can see how much was checked, and bind it to the head commit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Receipt {
    pub base: Option<String>,
    pub head: Option<String>,
    pub merge_base: Option<String>,
    pub checks_run: Vec<&'static str>,
    pub checks_skipped: Vec<(&'static str, String)>,
    pub elapsed_ms: u128,
}

/// The outcome of one review run, before it is rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub verdict: Verdict,
    pub pr: Option<u64>,
    pub added_source_lines: usize,
    pub exempt: Exempt,
    pub findings: Vec<Finding>,
    pub receipt: Receipt,
}

/// A report for a run that could not measure. Exit 2, never a pass.
#[must_use]
pub fn not_measured(reason: String, pr: Option<u64>) -> Report {
    Report {
        verdict: Verdict::NotMeasured,
        pr,
        added_source_lines: 0,
        exempt: Exempt::default(),
        findings: vec![Finding {
            class: "not-measured",
            file: String::new(),
            line: 0,
            message: reason,
            blocking: false,
        }],
        receipt: Receipt {
            checks_skipped: CHECKS
                .iter()
                .map(|check| (*check, "run not measured".to_string()))
                .collect(),
            ..Receipt::default()
        },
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
    let findings: Vec<Finding> = cap.into_iter().chain(check_test_names(&added)).collect();
    let verdict = if findings.iter().any(|f| f.blocking) {
        Verdict::Blocked
    } else {
        Verdict::Pass
    };
    Report {
        verdict,
        pr,
        added_source_lines: counted,
        exempt: count_exempt(&added),
        findings,
        receipt: Receipt {
            checks_run: CHECKS.to_vec(),
            ..Receipt::default()
        },
    }
}

/// Parse a unified diff into the lines it adds. Errors name why the text is
/// not a diff: empty, no file or hunk header, a malformed hunk, or a hunk that
/// ends before its header says it should.
pub fn parse_added_lines(diff: &str) -> Result<Vec<AddedLine>, String> {
    if diff.trim().is_empty() {
        return Err("empty diff: nothing to review".to_string());
    }
    let mut parser = DiffParser::default();
    for raw in diff.lines() {
        if parser.in_hunk() {
            parser.hunk_line(raw)?;
        } else {
            parser.header_line(raw)?;
        }
    }
    if parser.in_hunk() {
        return Err("truncated diff: a hunk ends before its header says".to_string());
    }
    if !parser.saw_header {
        return Err("unparseable diff: no file or hunk header".to_string());
    }
    Ok(parser.added)
}

/// State of one pass over a unified diff. `hunk_line` reads a line while a hunk
/// still owes lines; `header_line` reads everything else.
#[derive(Default)]
struct DiffParser {
    added: Vec<AddedLine>,
    file: Option<String>,
    saw_header: bool,
    new_line: usize,
    /// Lines the current hunk still owes on the old and the new side.
    old_left: usize,
    new_left: usize,
}

impl DiffParser {
    fn in_hunk(&self) -> bool {
        self.old_left > 0 || self.new_left > 0
    }

    fn hunk_line(&mut self, raw: &str) -> Result<(), String> {
        let marker = raw.as_bytes().first().copied();
        let (old_step, new_step) = hunk_steps(marker, raw)?;
        if old_step > self.old_left || new_step > self.new_left {
            return Err(format!("hunk has more lines than its header says: {raw}"));
        }
        self.old_left -= old_step;
        self.new_left -= new_step;
        if new_step == 1 {
            if let (Some(b'+'), Some(path)) = (marker, self.file.as_ref()) {
                self.added.push(AddedLine {
                    file: path.clone(),
                    line: self.new_line,
                    text: raw.strip_prefix('+').unwrap_or_default().to_string(),
                });
            }
            self.new_line += 1;
        }
        Ok(())
    }

    fn header_line(&mut self, raw: &str) -> Result<(), String> {
        if let Some(path) = raw.strip_prefix("+++ ") {
            self.file = parse_new_path(path);
            self.saw_header = true;
        } else if raw.starts_with("diff --git ") {
            self.file = None;
            self.saw_header = true;
        } else if raw.starts_with("--- ") {
            self.saw_header = true;
        } else if raw.starts_with("@@") {
            let (start, old_count, new_count) = parse_hunk_header(raw)?;
            self.new_line = start;
            self.old_left = old_count;
            self.new_left = new_count;
            self.saw_header = true;
        } else if matches!(raw.as_bytes().first(), Some(b'+' | b'-' | b' ')) {
            // A content line outside any hunk: the hunk ended early or the text is not a diff.
            return Err(format!("stray diff line outside a hunk: {raw}"));
        }
        Ok(())
    }
}

/// How far one hunk line moves the (old, new) counters, by its marker byte.
fn hunk_steps(marker: Option<u8>, raw: &str) -> Result<(usize, usize), String> {
    match marker {
        Some(b'+') => Ok((0, 1)),
        Some(b'-') => Ok((1, 0)),
        Some(b'\\') => Ok((0, 0)),
        None | Some(b' ') => Ok((1, 1)),
        _ => Err(format!("malformed hunk line: {raw}")),
    }
}

/// The new-side path from a `+++ b/<path>` line. `/dev/null` is a deletion.
/// Git quotes a path that holds non-ASCII bytes or special characters
/// (`"b/caf\303\251.md"`), so the quotes are removed and C escapes decoded first.
fn parse_new_path(path: &str) -> Option<String> {
    let path = path.trim_end_matches('\t');
    if path == "/dev/null" {
        return None;
    }
    let unquoted = match path.strip_prefix('"').and_then(|p| p.strip_suffix('"')) {
        Some(inner) => unquote_c(inner),
        None => path.to_string(),
    };
    Some(unquoted.strip_prefix("b/").unwrap_or(&unquoted).to_string())
}

/// Decode the body of a git C-quoted path: `\\`, `\"`, `\t`, `\n` and the
/// three-digit octal byte escapes (`\303`). Bytes are read as UTF-8, lossily.
fn unquote_c(inner: &str) -> String {
    let bytes = inner.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' || i + 1 >= bytes.len() {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        if let Some(byte) = octal_escape(&bytes[i + 1..]) {
            out.push(byte);
            i += 4;
            continue;
        }
        out.push(simple_escape(bytes[i + 1]));
        i += 2;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The byte of a three-digit octal escape (`303`) at the head of `digits`.
fn octal_escape(digits: &[u8]) -> Option<u8> {
    let head = digits.get(..3)?;
    if !head.iter().all(|b| (b'0'..=b'7').contains(b)) {
        return None;
    }
    let value = head
        .iter()
        .fold(0u32, |acc, b| acc * 8 + u32::from(b - b'0'));
    Some(u8::try_from(value).unwrap_or(b'?'))
}

/// The byte a one-character C escape stands for (`\t`, `\n`, `\r`, or itself).
fn simple_escape(next: u8) -> u8 {
    match next {
        b't' => b'\t',
        b'n' => b'\n',
        b'r' => b'\r',
        other => other,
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

fn is_gate_file(dirs: &[&str], file: &str, ext: &str) -> bool {
    dirs.iter().any(|d| matches!(*d, ".github" | ".circleci"))
        || matches!(ext, "toml" | "sh" | "bash")
        || matches!(
            file,
            "Makefile" | "action.yml" | ".gitlab-ci.yml" | ".pre-commit-config.yaml"
        )
}

fn is_test_path(dirs: &[&str], file: &str) -> bool {
    dirs.iter()
        .any(|d| matches!(*d, "tests" | "benches" | "fixtures"))
        || matches!(file, "tests.rs" | "test.rs")
        || ["_test.rs", "_tests.rs", "_test.go", ".test.ts", ".test.js"]
            .iter()
            .any(|suffix| file.ends_with(suffix))
        || (file.starts_with("test_") && (file.ends_with(".rs") || file.ends_with(".py")))
}

/// Why a path is exempt from the size cap, or `None` when its lines count.
#[must_use]
pub fn exempt_category(path: &str) -> Option<&'static str> {
    let parts: Vec<&str> = path.split('/').collect();
    let (file, dirs) = parts.split_last()?;
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    if is_gate_file(dirs, file, ext) {
        return None;
    }
    if is_test_path(dirs, file) {
        return Some("tests");
    }
    if file.ends_with(".lock") || matches!(*file, "package-lock.json" | "pnpm-lock.yaml" | "go.sum")
    {
        return Some("lockfiles");
    }
    by_extension(ext)
}

fn by_extension(ext: &str) -> Option<&'static str> {
    match ext {
        "md" => Some("docs"),
        "tsv" | "csv" | "json" | "yaml" | "yml" => Some("data"),
        _ => None,
    }
}

/// Paths exempt from the size cap. See `exempt_category`.
#[must_use]
pub fn is_exempt_path(path: &str) -> bool {
    exempt_category(path).is_some()
}

/// Added lines exempt from the cap, by category.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Exempt {
    pub tests: usize,
    pub docs: usize,
    pub data: usize,
    pub lockfiles: usize,
}

/// Count the added lines that are exempt, grouped by category.
#[must_use]
pub fn count_exempt(added: &[AddedLine]) -> Exempt {
    let mut out = Exempt::default();
    for line in added {
        let slot = match exempt_category(&line.file) {
            Some("tests") => &mut out.tests,
            Some("docs") => &mut out.docs,
            Some("data") => &mut out.data,
            Some("lockfiles") => &mut out.lockfiles,
            _ => continue,
        };
        *slot += 1;
    }
    out
}

/// Non-blocking: a test-named file under `src/` whose added lines carry no
/// `#[test]`. Its lines are exempt, so the reviewer should look at it.
#[must_use]
pub fn check_test_names(added: &[AddedLine]) -> Vec<Finding> {
    let is_test_named =
        |file: &str| file.starts_with("src/") && exempt_category(file) == Some("tests");
    let has_test = |file: &str| {
        added
            .iter()
            .any(|l| l.file == file && (l.text.contains("#[test]") || l.text.contains("::test]")))
    };
    let mut files: Vec<&str> = added
        .iter()
        .map(|l| l.file.as_str())
        .filter(|f| is_test_named(f))
        .collect();
    files.sort_unstable();
    files.dedup();
    files
        .into_iter()
        .filter(|file| !has_test(file))
        .map(|file| Finding {
            class: "test-named-no-tests",
            file: file.to_string(),
            line: 0,
            message: format!(
                "{file} is named as a test but adds no #[test]; its lines are not counted"
            ),
            blocking: false,
        })
        .collect()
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
    let receipt = &report.receipt;
    let names = if receipt.checks_run.is_empty() {
        String::new()
    } else {
        format!(": {}", receipt.checks_run.join(", "))
    };
    let total = receipt.checks_run.len() + receipt.checks_skipped.len();
    let mut lines = vec![
        "# pmat review".to_string(),
        format!(
            "verdict: {} ({} of {total} checks ran{names})",
            report.verdict.label(),
            receipt.checks_run.len()
        ),
    ];
    if let Some(pr) = report.pr {
        lines.push(format!("pr: #{pr}"));
    }
    for (label, value) in [
        ("base", &receipt.base),
        ("head", &receipt.head),
        ("merge base", &receipt.merge_base),
    ] {
        if let Some(sha) = value {
            lines.push(format!("{label}: {sha}"));
        }
    }
    lines.push(format!(
        "added non-test source lines: {} (cap {SIZE_CAP_ADDED_LINES})",
        report.added_source_lines
    ));
    let e = report.exempt;
    lines.push(format!(
        "exempt: {{tests: {}, docs: {}, data: {}, lockfiles: {}}}",
        e.tests, e.docs, e.data, e.lockfiles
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
    let receipt = &report.receipt;
    let skipped: Vec<serde_json::Value> = receipt
        .checks_skipped
        .iter()
        .map(|(check, reason)| serde_json::json!({ "check": check, "reason": reason }))
        .collect();
    serde_json::json!({
        "schema_version": SCHEMA_VERSION,
        "verdict": report.verdict.label(),
        "exit_code": report.verdict.exit_code(),
        "pr": report.pr,
        "base": receipt.base,
        "head": receipt.head,
        "merge_base": receipt.merge_base,
        "cap": SIZE_CAP_ADDED_LINES,
        "added_source_lines": report.added_source_lines,
        "exempt": {
            "tests": report.exempt.tests,
            "docs": report.exempt.docs,
            "data": report.exempt.data,
            "lockfiles": report.exempt.lockfiles,
        },
        "checks_run": receipt.checks_run,
        "checks_skipped": skipped,
        "elapsed_ms": receipt.elapsed_ms,
        "findings": findings,
    })
    .to_string()
}

/// Run one git command in `dir` and return its stdout, or why it failed.
fn git_stdout(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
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
fn resolve_commit(dir: &Path, sha: &str) -> Result<String, String> {
    if sha.is_empty() || sha.starts_with('-') {
        return Err(format!("not a commit: {sha:?}"));
    }
    let spec = format!("{sha}^{{commit}}");
    git_stdout(dir, &["rev-parse", "--verify", "--quiet", &spec])
        .map(|out| out.trim().to_string())
        .map_err(|_| format!("unknown commit: {sha}"))
}

/// Diff the two commits in `dir` and evaluate them. The receipt carries the
/// resolved base and head, their merge base, and the run time. A run that
/// overran `budget_sec` is not measured.
#[must_use]
pub fn review_in(dir: &Path, base: &str, head: &str, pr: Option<u64>, budget_sec: u64) -> Report {
    let started = Instant::now();
    let mut receipt = Receipt::default();
    let diff = match (resolve_commit(dir, base), resolve_commit(dir, head)) {
        (Ok(b), Ok(h)) => {
            receipt.merge_base = git_stdout(dir, &["merge-base", &b, &h])
                .ok()
                .map(|out| out.trim().to_string());
            let diff = git_stdout(dir, &["diff", "--no-ext-diff", "--no-color", &b, &h]);
            receipt.base = Some(b);
            receipt.head = Some(h);
            diff
        }
        (Err(e), _) | (_, Err(e)) => Err(e),
    };
    let mut report = evaluate(diff, pr);
    if started.elapsed().as_secs() > budget_sec {
        report = not_measured(format!("review overran the {budget_sec}s budget"), pr);
    }
    report.receipt.base = receipt.base;
    report.receipt.head = receipt.head;
    report.receipt.merge_base = receipt.merge_base;
    report.receipt.elapsed_ms = started.elapsed().as_millis();
    report
}

/// Entry point for `pmat review`: review the repository in the current
/// directory, print the report, and return the exit code.
#[must_use]
pub fn run_review(base: &str, head: &str, pr: Option<u64>, format: &str, budget_sec: u64) -> i32 {
    let report = review_in(Path::new("."), base, head, pr, budget_sec);
    let text = if format == "json" {
        render_json(&report)
    } else {
        render_md(&report)
    };
    println!("{text}");
    report.verdict.exit_code()
}
