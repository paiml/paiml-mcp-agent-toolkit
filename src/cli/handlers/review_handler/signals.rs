//! Diff-scoped LAB signals for `pmat review` (#2337, #2338, #2339).
//!
//! Signals start as `LAB` (reported in JSON and Markdown, never blocking).
//! Any signal that cannot run or overruns `--budget-sec` reports `not_measured`,
//! never a pass.

use super::{is_exempt_path, AddedLine};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Instant;

/// Cyclomatic complexity threshold for new/changed code (#2337).
pub const MAX_CYCLOMATIC: usize = 10;
/// Cognitive complexity threshold for new/changed code (#2337).
pub const MAX_COGNITIVE: usize = 25;
/// Minimum consecutive normalized lines to flag a duplicated block (#2338).
pub const DUPLICATION_WINDOW: usize = 6;

/// One structured signal entry in `report.signals`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub id: &'static str,
    pub value: String,
    pub threshold: String,
    /// `"LAB"` (measured, non-blocking) or `"not_measured"`.
    pub state: &'static str,
    pub file: String,
    pub message: String,
}

/// Evaluate all pure diff-based LAB signals (#2337 complexity, #2338 smells).
#[must_use]
pub fn evaluate_diff_signals(added: &[AddedLine]) -> Vec<Signal> {
    let mut out = Vec::new();
    check_complexity_signals(added, &mut out);
    check_smell_satd(added, &mut out);
    check_smell_dead_code(added, &mut out);
    check_smell_duplication(added, &mut out);
    check_smell_force_unwrap(added, &mut out);
    out
}

fn embedded_not_measured(value: &str, message: String) -> Signal {
    Signal {
        id: "embedded-decision-model",
        value: value.to_string(),
        threshold: "6000bps (0.600)".to_string(),
        state: "not_measured",
        file: String::new(),
        message,
    }
}

/// Evaluate repo-aware embedded `aprender::classification::LogisticRegression` LAB signals
/// using the canonical shared `jit_defect_signals` + `complexity_density_for_source` extractor (#2623).
#[must_use]
pub fn evaluate_repo_decision_signals(
    repo_dir: &Path,
    added: &[AddedLine],
    deadline: Instant,
) -> Vec<Signal> {
    use crate::services::embedded_decision_model::{
        calibrate_local_model, collect_repo_decision_snapshot, decide_with_context,
        extract_file_decision_features, HIGH_RISK_PROBABILITY_BPS,
    };
    use crate::services::jit_defect_signals::DEFAULT_JIT_WINDOW_DAYS;

    if Instant::now() >= deadline {
        return vec![embedded_not_measured(
            "over_budget",
            "embedded decision model skipped: wall-clock --budget-sec exceeded".to_string(),
        )];
    }
    let snapshot = collect_repo_decision_snapshot(repo_dir, DEFAULT_JIT_WINDOW_DAYS);
    if !snapshot.ctx.is_git_repo || snapshot.ctx.is_shallow || snapshot.ctx.commit_count == 0 {
        return vec![embedded_not_measured(
            "no_git_history",
            "embedded decision model not measured: non-git, shallow, or empty git history (#657)"
                .to_string(),
        )];
    }
    let Ok(outcome) = calibrate_local_model(&snapshot.observations, snapshot.ctx) else {
        return vec![embedded_not_measured(
            "calibration_error",
            "embedded decision model calibration failed".to_string(),
        )];
    };
    let model = outcome.into_model();
    let mut touched_files: Vec<&str> = added
        .iter()
        .map(|l| l.file.as_str())
        .filter(|f| !is_exempt_path(f))
        .collect();
    touched_files.sort_unstable();
    touched_files.dedup();

    let mut out = Vec::new();
    for file in touched_files {
        let Some(jf) = snapshot.file_map.get(file) else {
            continue;
        };
        let Some(features) = extract_file_decision_features(repo_dir, jf) else {
            continue;
        };
        let Some(decision) = decide_with_context(&model, features, snapshot.ctx) else {
            continue;
        };
        if decision.high_risk {
            out.push(Signal {
                id: "embedded-decision-model",
                value: format!("{}bps ({:.3})", decision.probability_bps, decision.probability),
                threshold: format!("{HIGH_RISK_PROBABILITY_BPS}bps (0.600)"),
                state: "LAB",
                file: file.to_string(),
                message: format!(
                    "embedded LogisticRegression flagged elevated defect risk ({}bps; provenance={})",
                    decision.probability_bps, decision.provenance
                ),
            });
        }
    }
    out
}

/// Evaluate budget-bounded coverage and mutation signals (#2339).
/// Reports `not_measured` whenever coverage/mutation inputs are unavailable
/// or the wall-clock deadline has passed.
#[must_use]
pub fn evaluate_test_strength_signals(
    repo_dir: &Path,
    added: &[AddedLine],
    deadline: Instant,
) -> Vec<Signal> {
    let mut out = Vec::new();
    if Instant::now() >= deadline {
        out.push(Signal {
            id: "test-strength-coverage",
            value: "over_budget".to_string(),
            threshold: "budget_sec".to_string(),
            state: "not_measured",
            file: String::new(),
            message: "coverage signal skipped: budget exceeded".to_string(),
        });
        out.push(Signal {
            id: "test-strength-mutation",
            value: "over_budget".to_string(),
            threshold: "budget_sec".to_string(),
            state: "not_measured",
            file: String::new(),
            message: "mutation signal skipped: budget exceeded".to_string(),
        });
        return out;
    }

    out.push(evaluate_lcov_signal(repo_dir, added));
    out.push(not_measured_signal(
        "test-strength-mutation",
        "0 surviving",
        "cargo mutants not run in default review pass (use --budget-sec with mutants lane)",
    ));
    out
}

fn evaluate_lcov_signal(repo_dir: &Path, added: &[AddedLine]) -> Signal {
    let lcov_path = repo_dir.join("lcov.info");
    if !lcov_path.is_file() {
        return not_measured_signal(
            "test-strength-coverage",
            "80%",
            "lcov.info not present in repository",
        );
    }
    let Ok(content) = std::fs::read_to_string(&lcov_path) else {
        return not_measured_signal("test-strength-coverage", "80%", "failed to read lcov.info");
    };
    let (covered, total) = measure_lcov_changed_lines(&content, added);
    if total == 0 {
        return not_measured_signal(
            "test-strength-coverage",
            "80%",
            "no executable changed lines matched lcov.info",
        );
    }
    let pct = (covered * 100) / total;
    Signal {
        id: "test-strength-coverage",
        value: format!("{pct}% ({covered}/{total})"),
        threshold: "80%".to_string(),
        state: "LAB",
        file: String::new(),
        message: format!("changed-line coverage: {pct}% ({covered}/{total})"),
    }
}

fn not_measured_signal(id: &'static str, threshold: &str, reason: &str) -> Signal {
    Signal {
        id,
        value: "not_measured".to_string(),
        threshold: threshold.to_string(),
        state: "not_measured",
        file: String::new(),
        message: reason.to_string(),
    }
}

/// #2337: estimate cyclomatic and cognitive complexity over added non-test code per file.
fn check_complexity_signals(added: &[AddedLine], out: &mut Vec<Signal>) {
    let mut by_file: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for line in added.iter().filter(|l| !is_exempt_path(&l.file)) {
        by_file
            .entry(line.file.as_str())
            .or_default()
            .push(line.text.as_str());
    }
    for (file, lines) in by_file {
        let (cyclomatic, cognitive) = estimate_added_complexity(&lines);
        if cyclomatic > MAX_CYCLOMATIC {
            out.push(Signal {
                id: "complexity-cyclomatic",
                value: cyclomatic.to_string(),
                threshold: MAX_CYCLOMATIC.to_string(),
                state: "LAB",
                file: file.to_string(),
                message: format!(
                    "{file}: added code cyclomatic complexity {cyclomatic} > {MAX_CYCLOMATIC}"
                ),
            });
        }
        if cognitive > MAX_COGNITIVE {
            out.push(Signal {
                id: "complexity-cognitive",
                value: cognitive.to_string(),
                threshold: MAX_COGNITIVE.to_string(),
                state: "LAB",
                file: file.to_string(),
                message: format!(
                    "{file}: added code cognitive complexity {cognitive} > {MAX_COGNITIVE}"
                ),
            });
        }
    }
}

/// Lightweight branch-token complexity estimator for added lines.
fn estimate_added_complexity(lines: &[&str]) -> (usize, usize) {
    let mut cyclomatic: usize = 1;
    let mut cognitive: usize = 0;
    let mut nesting: usize = 0;
    for raw in lines {
        let trimmed = raw.trim();
        if is_comment_line(trimmed) {
            continue;
        }
        nesting = nesting.saturating_sub(trimmed.matches('}').count());
        let (branches, bools) = line_branch_counts(trimmed);
        cyclomatic += branches + bools;
        cognitive += branches * (1 + nesting) + bools;
        nesting += trimmed.matches('{').count();
    }
    (cyclomatic, cognitive)
}

fn is_comment_line(trimmed: &str) -> bool {
    trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*')
}

fn line_branch_counts(trimmed: &str) -> (usize, usize) {
    let branches = [
        "if ", "else if ", "match ", "for ", "while ", "loop ", "guard ", "when ", "switch ",
        "catch ",
    ]
    .iter()
    .filter(|kw| trimmed.contains(*kw))
    .count();
    let bools = trimmed.matches("&&").count()
        + trimmed.matches("||").count()
        + trimmed.matches("??").count()
        + trimmed.matches("?:").count();
    (branches, bools)
}

/// #2367: detect force-unwrap operators in Swift (`try!`, `as!`, postfix `!`) and Kotlin (`!!`).
fn check_smell_force_unwrap(added: &[AddedLine], out: &mut Vec<Signal>) {
    let mut by_file: BTreeMap<&str, usize> = BTreeMap::new();
    for line in added.iter().filter(|l| !is_exempt_path(&l.file)) {
        if has_mobile_force_unwrap(&line.file, &line.text) {
            *by_file.entry(line.file.as_str()).or_default() += 1;
        }
    }
    for (file, count) in by_file {
        out.push(Signal {
            id: "smell-force-unwrap",
            value: count.to_string(),
            threshold: "0".to_string(),
            state: "LAB",
            file: file.to_string(),
            message: format!("{file}: {count} force-unwrap expression(s) in added lines"),
        });
    }
}

fn has_mobile_force_unwrap(file: &str, text: &str) -> bool {
    let code = strip_line_comment(text);
    if file.ends_with(".kt") || file.ends_with(".kts") {
        return code.contains("!!");
    }
    if file.ends_with(".swift") {
        return has_swift_force_unwrap(code);
    }
    false
}

fn strip_line_comment(text: &str) -> &str {
    text.split("//").next().unwrap_or("")
}

fn is_swift_bang_at(bytes: &[u8], i: usize) -> bool {
    let prev = bytes[i - 1];
    let next = bytes.get(i + 1).copied();
    bytes[i] == b'!'
        && next != Some(b'=')
        && (prev.is_ascii_alphanumeric() || matches!(prev, b')' | b']' | b'_'))
}

fn has_swift_force_unwrap(code: &str) -> bool {
    let bytes = code.as_bytes();
    code.contains("try!")
        || code.contains("as!")
        || (1..bytes.len()).any(|i| is_swift_bang_at(bytes, i))
}

/// #2338: detect new self-admitted technical debt markers in added non-test lines.
fn check_smell_satd(added: &[AddedLine], out: &mut Vec<Signal>) {
    const MARKERS: [&str; 5] = ["TODO", "FIXME", "HACK", "XXX", "BUG"];
    let mut by_file: BTreeMap<&str, usize> = BTreeMap::new();
    for line in added.iter().filter(|l| !is_exempt_path(&l.file)) {
        let text = line.text.as_str();
        let is_comment =
            text.contains("//") || text.contains("/*") || text.trim_start().starts_with('#');
        if is_comment && MARKERS.iter().any(|m| text.contains(m)) {
            *by_file.entry(line.file.as_str()).or_default() += 1;
        }
    }
    for (file, count) in by_file {
        out.push(Signal {
            id: "smell-satd",
            value: count.to_string(),
            threshold: "0".to_string(),
            state: "LAB",
            file: file.to_string(),
            message: format!("{file}: {count} new SATD marker(s) in added lines"),
        });
    }
}

/// #2338: detect newly added dead-code or unused lint-suppression attributes.
fn check_smell_dead_code(added: &[AddedLine], out: &mut Vec<Signal>) {
    let mut by_file: BTreeMap<&str, usize> = BTreeMap::new();
    for line in added.iter().filter(|l| !is_exempt_path(&l.file)) {
        let trimmed = line.text.trim();
        if trimmed.contains("allow(dead_code") || trimmed.contains("allow(unused") {
            *by_file.entry(line.file.as_str()).or_default() += 1;
        }
    }
    for (file, count) in by_file {
        out.push(Signal {
            id: "smell-dead-code",
            value: count.to_string(),
            threshold: "0".to_string(),
            state: "LAB",
            file: file.to_string(),
            message: format!("{file}: {count} new dead_code/unused allow attribute(s)"),
        });
    }
}

/// #2338: detect duplicated blocks of >= `DUPLICATION_WINDOW` consecutive normalized lines.
fn check_smell_duplication(added: &[AddedLine], out: &mut Vec<Signal>) {
    let normalized: Vec<(&str, String)> = added
        .iter()
        .filter(|l| !is_exempt_path(&l.file))
        .map(|l| (l.file.as_str(), l.text.trim().to_string()))
        .filter(|(_, t)| t.len() >= 8 && !t.starts_with("//") && !t.starts_with("use "))
        .collect();
    for (file, count) in find_duplicated_files(&normalized) {
        out.push(Signal {
            id: "smell-duplication",
            value: count.to_string(),
            threshold: "0".to_string(),
            state: "LAB",
            file: file.to_string(),
            message: format!(
                "{file}: {count} duplicated block(s) of >={DUPLICATION_WINDOW} lines in added code"
            ),
        });
    }
}

fn find_duplicated_files<'a>(normalized: &[(&'a str, String)]) -> BTreeMap<&'a str, usize> {
    let mut dup_files: BTreeMap<&'a str, usize> = BTreeMap::new();
    if normalized.len() < DUPLICATION_WINDOW * 2 {
        return dup_files;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for i in 0..=normalized.len() - DUPLICATION_WINDOW {
        let block = normalized[i..i + DUPLICATION_WINDOW]
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(&prev) = seen.get(&block) {
            if i >= prev + DUPLICATION_WINDOW {
                *dup_files.entry(normalized[i].0).or_default() += 1;
            }
        } else {
            seen.insert(block, i);
        }
    }
    dup_files
}

/// Parse an LCOV file and measure hit ratio across added diff lines (#2339).
fn measure_lcov_changed_lines(lcov: &str, added: &[AddedLine]) -> (usize, usize) {
    let hits = parse_lcov_hits(lcov);
    let mut covered = 0usize;
    let mut total = 0usize;
    for a in added.iter().filter(|l| !is_exempt_path(&l.file)) {
        if let Some(&cnt) = hits.get(&(a.file.clone(), a.line)) {
            total += 1;
            covered += usize::from(cnt > 0);
        }
    }
    (covered, total)
}

fn parse_lcov_hits(lcov: &str) -> HashMap<(String, usize), usize> {
    let mut hits: HashMap<(String, usize), usize> = HashMap::new();
    let mut current_file = String::new();
    for line in lcov.lines() {
        if let Some(sf) = line.strip_prefix("SF:") {
            current_file = sf.trim().to_string();
        } else if let Some((ln, cnt)) = line.strip_prefix("DA:").and_then(parse_da_pair) {
            hits.insert((current_file.clone(), ln), cnt);
        }
    }
    hits
}

fn parse_da_pair(da: &str) -> Option<(usize, usize)> {
    let mut parts = da.split(',');
    let ln = parts.next()?.parse::<usize>().ok()?;
    let cnt = parts.next()?.parse::<usize>().ok()?;
    Some((ln, cnt))
}

/// Serialize signals into JSON array.
#[must_use]
pub fn signals_json(signals: &[Signal]) -> Vec<serde_json::Value> {
    signals
        .iter()
        .map(|s| {
            serde_json::json!({
                "id": s.id,
                "value": s.value,
                "threshold": s.threshold,
                "state": s.state,
                "file": s.file,
                "message": s.message,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn add(file: &str, line: usize, text: &str) -> AddedLine {
        AddedLine {
            file: file.to_string(),
            line,
            text: text.to_string(),
        }
    }

    #[test]
    fn planted_high_complexity_triggers_lab_signal() {
        let mut lines = Vec::new();
        for i in 1..=12 {
            lines.push(add("src/hot.rs", i, "if cond && other { do_work(); }"));
        }
        let signals = evaluate_diff_signals(&lines);
        assert!(
            signals
                .iter()
                .any(|s| s.id == "complexity-cyclomatic" && s.state == "LAB"),
            "{signals:?}"
        );
    }

    #[test]
    fn planted_satd_dead_code_and_duplication_trigger_smell_signals() {
        let mut lines = vec![
            add(
                "src/smell.rs",
                1,
                concat!("// ", "TO", "DO: remove temporary workaround"),
            ),
            add("src/smell.rs", 2, concat!("#[", "allow(dead_code)]")),
        ];
        for block in 0..2 {
            for k in 0..DUPLICATION_WINDOW {
                lines.push(add(
                    "src/smell.rs",
                    10 + block * 10 + k,
                    &format!("let item_{k} = compute_value({k});"),
                ));
            }
        }
        let signals = evaluate_diff_signals(&lines);
        assert!(signals
            .iter()
            .any(|s| s.id == "smell-satd" && s.state == "LAB"));
        assert!(signals
            .iter()
            .any(|s| s.id == "smell-dead-code" && s.state == "LAB"));
        assert!(signals
            .iter()
            .any(|s| s.id == "smell-duplication" && s.state == "LAB"));
    }

    #[test]
    fn coverage_signal_reads_lcov_and_over_budget_is_not_measured() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        std::fs::write(
            dir.path().join("lcov.info"),
            "SF:src/a.rs\nDA:10,1\nDA:11,0\nend_of_record\n",
        )
        .expect("write lcov");
        let added = vec![add("src/a.rs", 10, "a();"), add("src/a.rs", 11, "b();")];
        let ok = evaluate_test_strength_signals(
            dir.path(),
            &added,
            Instant::now() + Duration::from_secs(60),
        );
        assert!(ok.iter().any(|s| s.id == "test-strength-coverage"
            && s.state == "LAB"
            && s.value.contains("50%")));

        let expired = evaluate_test_strength_signals(dir.path(), &added, Instant::now());
        assert!(expired
            .iter()
            .all(|s| s.state == "not_measured" && s.value == "over_budget"));
    }

    #[test]
    fn swift_and_kotlin_force_unwrap_trigger_lab_signal() {
        let lines = vec![
            add("Sources/App/Session.swift", 12, "let val = dict[key]!"),
            add("Sources/App/Session.swift", 14, "let data = try! decode()"),
            add("app/src/Main.kt", 8, "val name = user!!.name"),
        ];
        let signals = evaluate_diff_signals(&lines);
        assert!(
            signals
                .iter()
                .any(|s| s.id == "smell-force-unwrap" && s.state == "LAB"),
            "{signals:?}"
        );
    }

    #[test]
    fn swift_and_kotlin_not_equal_and_comments_do_not_trigger_force_unwrap() {
        let lines = vec![
            add("Sources/App/Session.swift", 5, "// value! in comment"),
            add("Sources/App/Session.swift", 6, "if a != b { return }"),
            add("app/src/Main.kt", 7, "if (a != b) return"),
            add("app/src/Main.kt", 8, "// user!!.name"),
        ];
        let signals = evaluate_diff_signals(&lines);
        assert!(
            !signals.iter().any(|s| s.id == "smell-force-unwrap"),
            "{signals:?}"
        );
    }

    #[test]
    fn diff_only_signals_do_not_fabricate_embedded_decision_model_without_git_history() {
        let lines: Vec<AddedLine> = (1..=60)
            .map(|n| add("src/hot.rs", n, "if a > b { return; }"))
            .collect();
        let signals = evaluate_diff_signals(&lines);
        assert!(
            !signals.iter().any(|s| s.id == "embedded-decision-model"),
            "diff-only review must not emit embedded-decision-model with fabricated bug_recency=0.0 (#2622)"
        );
    }

    fn git_run(dir: &Path, args: &[&str]) {
        let st = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .status()
            .expect("git");
        assert!(st.success(), "git {args:?} failed");
    }

    #[test]
    fn repo_decision_signal_fires_on_hot_bugfix_file_and_stays_quiet_on_benign() {
        let dir = tempfile::tempdir().expect("tempdir");
        git_run(dir.path(), &["init", "-q"]);
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        let hot_body: String = (0..60)
            .map(|i| format!("if x == {i} && y > 0 {{ return Err(e)?; }}\n"))
            .collect();
        std::fs::write(dir.path().join("src/hot.rs"), &hot_body).expect("write hot");
        std::fs::write(
            dir.path().join("src/calm.rs"),
            "pub fn ok() -> i32 { 42 }\n",
        )
        .expect("write calm");
        git_run(dir.path(), &["add", "."]);
        git_run(dir.path(), &["commit", "-q", "-m", "feat: initial"]);

        for k in 0..6 {
            std::fs::write(
                dir.path().join("src/hot.rs"),
                format!("{hot_body}// fix pass {k}\n"),
            )
            .expect("rewrite hot");
            git_run(dir.path(), &["add", "src/hot.rs"]);
            git_run(
                dir.path(),
                &["commit", "-q", "-m", &format!("fix: regression {k}")],
            );
        }

        let deadline = Instant::now() + std::time::Duration::from_secs(30);
        let hot_signals = evaluate_repo_decision_signals(
            dir.path(),
            &[add("src/hot.rs", 1, "if x == 0 { return; }")],
            deadline,
        );
        assert!(
            hot_signals
                .iter()
                .any(|s| s.id == "embedded-decision-model" && s.state == "LAB"),
            "expected LAB signal for hot bugfix file, got {hot_signals:?}"
        );

        let calm_signals = evaluate_repo_decision_signals(
            dir.path(),
            &[add("src/calm.rs", 1, "pub fn ok() -> i32 { 42 }")],
            deadline,
        );
        assert!(
            !calm_signals
                .iter()
                .any(|s| s.id == "embedded-decision-model" && s.state == "LAB"),
            "benign file must not fire LAB signal, got {calm_signals:?}"
        );
    }

    #[test]
    fn repo_decision_signal_reports_not_measured_on_non_git_or_expired_deadline() {
        let dir = tempfile::tempdir().expect("tempdir");
        let lines = vec![add("src/a.rs", 1, "fn a() {}")];
        let future = Instant::now() + std::time::Duration::from_secs(30);
        let non_git = evaluate_repo_decision_signals(dir.path(), &lines, future);
        assert!(
            non_git
                .iter()
                .any(|s| s.id == "embedded-decision-model" && s.state == "not_measured"),
            "{non_git:?}"
        );
        let expired = evaluate_repo_decision_signals(dir.path(), &lines, Instant::now());
        assert!(
            expired
                .iter()
                .any(|s| s.id == "embedded-decision-model" && s.value == "over_budget"),
            "{expired:?}"
        );
    }
}
