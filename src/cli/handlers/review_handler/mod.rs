//! `pmat review`: a machine review step on a PR diff (#2176, slice of #2174).
//!
//! Exit 0 = pass, 1 = blocked, 2 = could not measure. Exit 2 is never a pass:
//! an empty diff, an unparseable diff, an unknown SHA or a failed git call all
//! exit 2. The parser and the checks are pure over the unified diff text; only
//! `git_stdout` touches the repository.

#[cfg(test)]
mod tests;

pub mod signals;
pub mod worklist;

use super::review_claims::{claim_vs_diff, ClaimKind};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Added non-test source lines a diff may carry before the size cap blocks it.
pub const SIZE_CAP_ADDED_LINES: usize = 200;

/// Files the size-cap message and the JSON `by_file` array name.
pub const SIZE_CAP_TOP_FILES: usize = 5;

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
    /// The largest counted files, most lines first. Empty when nothing counted.
    pub by_file: Vec<(String, usize)>,
    pub findings: Vec<Finding>,
    pub receipt: Receipt,
    /// Diff-scoped LAB / not_measured signals (#2337, #2338, #2339).
    pub signals: Vec<signals::Signal>,
    /// Optional changed-function worklist when `--worklist` is requested (#2217).
    pub worklist: Option<worklist::Worklist>,
}

/// A report for a run that could not measure. Exit 2, never a pass.
#[must_use]
pub fn not_measured(reason: String, pr: Option<u64>) -> Report {
    Report {
        verdict: Verdict::NotMeasured,
        pr,
        added_source_lines: 0,
        by_file: Vec::new(),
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
        signals: Vec::new(),
        worklist: None,
    }
}

pub fn evaluate_with_claims(
    diff: Result<String, String>,
    claims: Option<&str>,
    pr: Option<u64>,
) -> Report {
    let diff_text = diff.clone().unwrap_or_default();
    let mut report = evaluate(diff, pr);
    if report.verdict == Verdict::NotMeasured {
        return report;
    }
    report
        .findings
        .append(&mut claim_check_findings(claims, &diff_text));
    if report.findings.iter().any(|f| f.blocking) {
        report.verdict = Verdict::Blocked;
    }
    report
}

fn claim_check_findings(claims: Option<&str>, diff: &str) -> Vec<Finding> {
    let Some(text) = claims else {
        return vec![Finding {
            class: "claim-check-skipped",
            file: String::new(),
            line: 0,
            message: "no --claims-file: the claim-versus-diff check did not run".to_string(),
            blocking: false,
        }];
    };
    claim_vs_diff(text, diff)
        .into_iter()
        .map(|m| Finding {
            class: claim_class(m.kind),
            file: String::new(),
            line: 0,
            message: format!(
                "claims {} but the diff shows {} (\"{}\")",
                m.claimed, m.observed, m.quote
            ),
            blocking: true,
        })
        .collect()
}

fn claim_class(kind: ClaimKind) -> &'static str {
    match kind {
        ClaimKind::FilePath => "claim-file-path",
        ClaimKind::LineCount => "claim-line-count",
        ClaimKind::FileCount => "claim-file-count",
        ClaimKind::TestName => "claim-test-name",
        ClaimKind::CloseKeyword => "claim-close-keyword",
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
    let diff_signals = signals::evaluate_diff_signals(&added);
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
        by_file: largest_files(&added, SIZE_CAP_TOP_FILES),
        findings,
        receipt: Receipt {
            checks_run: CHECKS.to_vec(),
            ..Receipt::default()
        },
        signals: diff_signals,
        worklist: None,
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

/// CI system files and gate scripts. These are never exempt, whatever
/// directory they sit in.
fn is_gate_path(dirs: &[&str], file: &str, ext: &str) -> bool {
    const CI_DIRS: [&str; 6] = [
        ".github",
        ".buildkite",
        ".circleci",
        "ci",
        ".ci",
        "workflows",
    ];
    const CI_FILES: [&str; 11] = [
        ".gitlab-ci.yml",
        ".gitlab-ci.yaml",
        "azure-pipelines.yml",
        ".travis.yml",
        ".drone.yml",
        "bitbucket-pipelines.yml",
        "appveyor.yml",
        "appveyor.yaml",
        "cloudbuild.yaml",
        "jenkinsfile",
        "dockerfile",
    ];
    let lower_file = file.to_ascii_lowercase();
    dirs.iter()
        .any(|d| CI_DIRS.iter().any(|c| d.eq_ignore_ascii_case(c)))
        || CI_FILES.iter().any(|f| file.eq_ignore_ascii_case(f))
        || matches!(
            ext.to_ascii_lowercase().as_str(),
            "toml" | "sh" | "bash" | "mk"
        )
        || lower_file.contains("makefile")
        || lower_file.starts_with("dockerfile.")
}

/// Explicit data allowlist (#2272): `.tsv`/`.csv` outside gate paths, and `.md` under `docs/`.
fn is_allowlisted_data(dirs: &[&str], ext: &str) -> bool {
    let lower_ext = ext.to_ascii_lowercase();
    if matches!(lower_ext.as_str(), "tsv" | "csv") {
        return true;
    }
    lower_ext == "md" && dirs.iter().any(|d| d.eq_ignore_ascii_case("docs"))
}

/// Paths exempt from the size cap: test files and test directories,
/// lockfiles, and explicitly allowlisted data files (`.tsv` and `.csv`
/// anywhere outside gate paths, and `.md` under a `docs` directory). Gate
/// paths are never exempt. Pure over the path text.
#[must_use]
pub fn is_exempt_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let Some((file, dirs)) = parts.split_last() else {
        return false;
    };
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    if is_gate_path(dirs, file, ext) {
        return false;
    }
    let in_test_dir = dirs
        .iter()
        .any(|d| matches!(*d, "tests" | "benches" | "fixtures"));
    let test_file = matches!(*file, "tests.rs" | "test.rs")
        || file.ends_with("_test.rs")
        || file.ends_with("_tests.rs")
        || (file.starts_with("test_") && file.ends_with(".rs"));
    let lockfile = file.ends_with(".lock")
        || matches!(*file, "package-lock.json" | "pnpm-lock.yaml" | "go.sum");
    in_test_dir || test_file || lockfile || is_allowlisted_data(dirs, ext)
}

/// Count the added lines outside exempt paths. Returns the count and, when it
/// exceeds `cap`, a blocking finding.
#[must_use]
pub fn check_size_cap(added: &[AddedLine], cap: usize) -> (usize, Option<Finding>) {
    let counted = added.iter().filter(|l| !is_exempt_path(&l.file)).count();
    if counted <= cap {
        return (counted, None);
    }
    let largest = largest_files(added, SIZE_CAP_TOP_FILES);
    let finding = Finding {
        class: "size-cap",
        file: String::new(),
        line: 0,
        message: format!(
            "{counted} added non-test source lines exceed the cap of {cap}; largest files: {}",
            list_files(&largest)
        ),
        blocking: true,
    };
    (counted, Some(finding))
}

/// The `limit` files with the most counted (non-exempt) added lines, as
/// `(path, lines)`: most lines first, and path order among equal counts.
#[must_use]
pub fn largest_files(added: &[AddedLine], limit: usize) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for line in added.iter().filter(|l| !is_exempt_path(&l.file)) {
        *counts.entry(line.file.as_str()).or_default() += 1;
    }
    // The sort is stable, so the path order from the BTreeMap holds among equal counts.
    let mut files: Vec<(String, usize)> = counts
        .into_iter()
        .map(|(file, n)| (file.to_string(), n))
        .collect();
    files.sort_by_key(|(_, lines)| std::cmp::Reverse(*lines));
    files.truncate(limit);
    files
}

/// `path (lines), ...` for the size-cap message.
fn list_files(files: &[(String, usize)]) -> String {
    files
        .iter()
        .map(|(file, n)| format!("{file} ({n})"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A finding's message, prefixed with `path:line` when the finding names a file.
fn with_location(finding: &Finding) -> String {
    if finding.file.is_empty() {
        finding.message.clone()
    } else {
        format!("{}:{}: {}", finding.file, finding.line, finding.message)
    }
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
    for finding in &report.findings {
        let severity = if finding.blocking { "blocking" } else { "info" };
        lines.push(format!(
            "- [{severity}] {}: {}",
            finding.class,
            with_location(finding)
        ));
    }
    append_extras_md(report, &mut lines);
    lines.join("\n")
}

fn append_extras_md(report: &Report, lines: &mut Vec<String>) {
    if !report.signals.is_empty() {
        lines.push("\n## Signals (LAB)".to_string());
        for sig in &report.signals {
            lines.push(format!(
                "- [{}] {}: {} (threshold: {}) — {}",
                sig.state, sig.id, sig.value, sig.threshold, sig.message
            ));
        }
    }
    if let Some(wl) = &report.worklist {
        lines.push(worklist::render_worklist_md(wl));
    }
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
    let by_file: Vec<serde_json::Value> = report
        .by_file
        .iter()
        .map(|(file, added)| serde_json::json!({ "file": file, "added": added }))
        .collect();
    let receipt = &report.receipt;
    let skipped: Vec<serde_json::Value> = receipt
        .checks_skipped
        .iter()
        .map(|(check, reason)| serde_json::json!({ "check": check, "reason": reason }))
        .collect();
    let mut obj = serde_json::json!({
        "schema_version": SCHEMA_VERSION,
        "verdict": report.verdict.label(),
        "exit_code": report.verdict.exit_code(),
        "pr": report.pr,
        "base": receipt.base,
        "head": receipt.head,
        "merge_base": receipt.merge_base,
        "cap": SIZE_CAP_ADDED_LINES,
        "added_source_lines": report.added_source_lines,
        "checks_run": receipt.checks_run,
        "checks_skipped": skipped,
        "elapsed_ms": receipt.elapsed_ms,
        "findings": findings,
        "by_file": by_file,
        "signals": signals::signals_json(&report.signals),
    });
    merge_worklist_json(&report.worklist, &mut obj);
    obj.to_string()
}

fn merge_worklist_json(wl: &Option<worklist::Worklist>, obj: &mut serde_json::Value) {
    let (Some(wl), Some(map)) = (wl, obj.as_object_mut()) else {
        return;
    };
    if let Some(wl_map) = worklist::worklist_json(wl).as_object() {
        for (k, v) in wl_map {
            map.insert(k.clone(), v.clone());
        }
    }
}

/// How often `run_until` checks whether a child has exited.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Run one git command in `dir` and return its stdout, or why it failed. The
/// call is killed if it is still running at `deadline`.
fn git_stdout(dir: &Path, args: &[&str], deadline: Instant) -> Result<String, String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(args);
    let label = format!("git {}", args.first().copied().unwrap_or_default());
    run_until(&mut command, &label, deadline)
}

/// Run `command` to completion and return its stdout. A child still running at
/// `deadline` is killed and reported as over budget, so a hung git cannot hold
/// the review past its `--budget-sec`. Stdin is closed so no prompt can block.
fn run_until(command: &mut Command, label: &str, deadline: Instant) -> Result<String, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot run {label}: {e}"))?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let status = wait_until(&mut child, label, deadline)?;
    let out = stdout.join().unwrap_or_default();
    if !status.success() {
        let err = stderr.join().unwrap_or_default();
        return Err(format!(
            "{label} failed: {}",
            String::from_utf8_lossy(&err).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Wait for `child` to exit; kill it and report it over budget at `deadline`.
fn wait_until(
    child: &mut std::process::Child,
    label: &str,
    deadline: Instant,
) -> Result<std::process::ExitStatus, String> {
    loop {
        let status = child
            .try_wait()
            .map_err(|e| format!("cannot wait for {label}: {e}"))?;
        if let Some(status) = status {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{label} did not finish within the budget"));
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Read a child's pipe on its own thread, so a full pipe cannot stall the child.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    })
}

/// Resolve a SHA to a full commit id. Anything that is not a commit is an error,
/// and the error names the cause: no repository, a commit missing from a shallow
/// clone, or an object that is not a commit.
fn resolve_commit(dir: &Path, sha: &str, deadline: Instant) -> Result<String, String> {
    if sha.is_empty() || sha.starts_with('-') {
        return Err(format!("not a commit: {sha:?}"));
    }
    let spec = format!("{sha}^{{commit}}");
    match git_stdout(dir, &["rev-parse", "--verify", "--quiet", &spec], deadline) {
        Ok(out) => Ok(out.trim().to_string()),
        Err(_) => Err(format!(
            "cannot resolve {sha}: {}",
            unresolved_reason(dir, sha, deadline)
        )),
    }
}

/// Why `sha` does not resolve to a commit in `dir`. The probes ask git directly
/// instead of parsing its stderr, which depends on the locale.
fn unresolved_reason(dir: &Path, sha: &str, deadline: Instant) -> &'static str {
    if Instant::now() >= deadline {
        "git did not finish within the budget"
    } else if git_stdout(dir, &["rev-parse", "--git-dir"], deadline).is_err() {
        "not a git repository"
    } else if git_stdout(dir, &["cat-file", "-e", sha], deadline).is_ok() {
        "not a commit"
    } else {
        "commit not present (shallow clone? run git fetch)"
    }
}

/// Diff the two commits in `dir` and evaluate them. The receipt carries the
/// resolved base and head, their merge base, and the run time. A run that
/// overran `budget_sec` is not measured.
#[must_use]
pub fn review_in(
    dir: &Path,
    base: &str,
    head: &str,
    pr: Option<u64>,
    budget_sec: u64,
    claims: Option<&str>,
) -> Report {
    let started = Instant::now();
    // Clamped so a huge budget cannot overflow the Instant arithmetic (136 years).
    let deadline = started + Duration::from_secs(budget_sec.min(u64::from(u32::MAX)));
    let mut receipt = Receipt::default();
    let diff = match (
        resolve_commit(dir, base, deadline),
        resolve_commit(dir, head, deadline),
    ) {
        (Ok(b), Ok(h)) => {
            // The size cap counts what the branch adds: diff from the merge base,
            // not from the base tip, which may have moved on since the fork.
            let merge_base = git_stdout(dir, &["merge-base", &b, &h], deadline)
                .map(|out| out.trim().to_string());
            let diff = merge_base.clone().and_then(|mb| {
                // Explicit prefixes and no textconv: the parser reads `b/<path>`
                // headers, whatever `diff.noprefix` or `diff.mnemonicPrefix` say.
                git_stdout(
                    dir,
                    &[
                        "diff",
                        "--no-ext-diff",
                        "--no-color",
                        "--no-textconv",
                        "--src-prefix=a/",
                        "--dst-prefix=b/",
                        &mb,
                        &h,
                    ],
                    deadline,
                )
            });
            receipt.merge_base = merge_base.ok();
            receipt.base = Some(b);
            receipt.head = Some(h);
            diff
        }
        (Err(e), _) | (_, Err(e)) => Err(e),
    };
    let added_for_extras = diff.as_ref().ok().and_then(|d| parse_added_lines(d).ok());
    let mut report = evaluate_with_claims(diff, claims, pr);
    attach_test_strength_signals(&mut report, dir, added_for_extras.as_deref(), deadline);
    if started.elapsed().as_secs() > budget_sec {
        report = not_measured(format!("review overran the {budget_sec}s budget"), pr);
    }
    report.receipt.base = receipt.base;
    report.receipt.head = receipt.head;
    report.receipt.merge_base = receipt.merge_base;
    report.receipt.elapsed_ms = started.elapsed().as_millis();
    report
}

fn attach_test_strength_signals(
    report: &mut Report,
    dir: &Path,
    added: Option<&[AddedLine]>,
    deadline: Instant,
) {
    if report.verdict == Verdict::NotMeasured {
        return;
    }
    if let Some(added) = added {
        report
            .signals
            .extend(signals::evaluate_test_strength_signals(
                dir, added, deadline,
            ));
        report
            .signals
            .extend(signals::evaluate_repo_decision_signals(
                dir, added, deadline,
            ));
    }
}

fn attach_worklist(report: &mut Report, budget_sec: u64) {
    if report.verdict == Verdict::NotMeasured {
        return;
    }
    let (Some(mb), Some(h)) = (&report.receipt.merge_base, &report.receipt.head) else {
        return;
    };
    let deadline = Instant::now() + Duration::from_secs(budget_sec.min(u64::from(u32::MAX)));
    let Ok(diff_text) = git_stdout(
        Path::new("."),
        &[
            "diff",
            "--no-ext-diff",
            "--no-color",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            mb,
            h,
        ],
        deadline,
    ) else {
        return;
    };
    if let Ok(added) = parse_added_lines(&diff_text) {
        report.worklist = Some(worklist::build_worklist_from_repo(Path::new("."), &added));
    }
}

/// Entry point for `pmat review`: review the repository in the current
/// directory, print the report, and return the exit code.
#[must_use]
pub fn run_review(
    base: &str,
    head: &str,
    pr: Option<u64>,
    format: &str,
    budget_sec: u64,
    claims_file: Option<&Path>,
    include_worklist: bool,
) -> i32 {
    let mut report = match claims_file.map(std::fs::read_to_string).transpose() {
        Err(e) => not_measured(format!("cannot read --claims-file: {e}"), pr),
        Ok(text) => review_in(Path::new("."), base, head, pr, budget_sec, text.as_deref()),
    };
    if include_worklist {
        attach_worklist(&mut report, budget_sec);
    }
    let text = if format == "json" {
        render_json(&report)
    } else {
        render_md(&report)
    };
    println!("{text}");
    report.verdict.exit_code()
}

#[cfg(test)]
mod resolve_commit_tests {
    use super::{resolve_commit, review_in, Verdict};
    use std::path::Path;
    use std::process::Command;
    use std::time::{Duration, Instant};

    /// Stdout of `git -C dir args`, with a fixed identity. Panics on failure.
    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn deadline() -> Instant {
        Instant::now() + Duration::from_secs(600)
    }

    #[test]
    fn outside_a_repository_the_reason_says_not_a_git_repository() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let report = review_in(dir.path(), "HEAD~1", "HEAD", None, 600, None);
        assert_eq!(report.verdict, Verdict::NotMeasured, "{report:?}");
        let message = report.findings.first().map_or("", |f| f.message.as_str());
        assert!(message.contains("not a git repository"), "{message}");
    }

    #[test]
    fn a_tree_sha_is_reported_as_not_a_commit() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let repo = dir.path();
        git(repo, &["init", "-q"]);
        git(repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
        let tree = git(repo, &["rev-parse", "HEAD^{tree}"]);
        let err = resolve_commit(repo, &tree, deadline()).expect_err("a tree is not a commit");
        assert!(err.contains("not a commit"), "{err}");
    }

    #[test]
    fn a_commit_missing_from_a_shallow_clone_says_so() {
        let src = tempfile::TempDir::new().expect("tempdir");
        git(src.path(), &["init", "-q"]);
        git(src.path(), &["commit", "-q", "--allow-empty", "-m", "base"]);
        let base = git(src.path(), &["rev-parse", "HEAD"]);
        git(src.path(), &["commit", "-q", "--allow-empty", "-m", "head"]);
        let clone_root = tempfile::TempDir::new().expect("tempdir");
        let clone = clone_root.path().join("shallow");
        let url = format!("file://{}", src.path().display());
        let status = Command::new("git")
            .args(["clone", "-q", "--depth", "1", &url])
            .arg(&clone)
            .status()
            .expect("run git clone");
        assert!(status.success(), "git clone failed");
        let report = review_in(&clone, &base, "HEAD", None, 600, None);
        assert_eq!(report.verdict, Verdict::NotMeasured, "{report:?}");
        let message = report.findings.first().map_or("", |f| f.message.as_str());
        assert!(
            message.contains("commit not present (shallow clone? run git fetch)"),
            "{message}"
        );
    }

    #[test]
    fn diff_config_does_not_change_the_paths_the_review_reads() {
        // `diff.noprefix` and `diff.mnemonicPrefix` must not turn `b/x.rs` into `x.rs`.
        let dir = tempfile::TempDir::new().expect("tempdir");
        let repo = dir.path();
        git(repo, &["init", "-q"]);
        git(repo, &["config", "diff.noprefix", "true"]);
        git(repo, &["config", "diff.mnemonicPrefix", "true"]);
        git(repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
        std::fs::create_dir_all(repo.join("b")).expect("mkdir b");
        std::fs::write(repo.join("b").join("x.rs"), "fn x() {}\n").expect("write x.rs");
        git(repo, &["add", "b/x.rs"]);
        git(repo, &["commit", "-q", "-m", "head"]);
        let report = review_in(repo, "HEAD~1", "HEAD", None, 600, None);
        assert_eq!(report.verdict, Verdict::Pass, "{report:?}");
        assert_eq!(report.by_file, vec![("b/x.rs".to_string(), 1)]);
    }
}
