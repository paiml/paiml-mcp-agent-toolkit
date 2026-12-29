#![cfg_attr(coverage_nightly, coverage(off))]
//! `pmat comply loop` — validate recurring agent loops
//! against a `loop.toml` contract (GH #2065).

use anyhow::{anyhow, Result};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Result of executing an external command (trait-abstracted for tests).
#[derive(Debug, Clone)]
pub struct CommandResult {
    pub exit_code: i32,
}

/// Side-effecting command runner trait used by LC07, HC06, and HC11.
pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &str, args: &[&str], cwd: &Path) -> Result<CommandResult, String>;
}

/// Real OS process runner.
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(&self, program: &str, args: &[&str], cwd: &Path) -> Result<CommandResult, String> {
        let out = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .output()
            .map_err(|e| format!("failed to spawn `{program}`: {e}"))?;
        Ok(CommandResult {
            exit_code: out.status.code().unwrap_or(-1),
        })
    }
}

/// Loop compliance rules LC01..LC10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum LoopRule {
    Lc01,
    Lc02,
    Lc03,
    Lc04,
    Lc05,
    Lc06,
    Lc07,
    Lc08,
    Lc09,
    Lc10,
}

impl LoopRule {
    pub const ALL: &'static [LoopRule] = &[
        LoopRule::Lc01,
        LoopRule::Lc02,
        LoopRule::Lc03,
        LoopRule::Lc04,
        LoopRule::Lc05,
        LoopRule::Lc06,
        LoopRule::Lc07,
        LoopRule::Lc08,
        LoopRule::Lc09,
        LoopRule::Lc10,
    ];

    #[must_use]
    pub fn id(self) -> &'static str {
        RULE_META[self as usize].0
    }

    #[must_use]
    pub fn summary(self) -> &'static str {
        RULE_META[self as usize].1
    }

    pub fn parse(raw: &str) -> Result<Self> {
        rule_named(Self::ALL, Self::id, raw)
            .ok_or_else(|| anyhow!("unknown loop comply rule id: `{raw}`"))
    }
}

const RULE_META: &[(&str, &str)] = &[
    ("LC01", "loop.toml parses and required fields are present"),
    ("LC02", "Heartbeat target updated within 1.5x cadence"),
    ("LC03", "Every ledger write row carries a read-back result"),
    ("LC04", "Jidoka: undone writes have non-expired stop rows"),
    (
        "LC05",
        "Write kinds allowed, per-round cap held, no never-list actions",
    ),
    ("LC06", "Every worker launch uses the declared model"),
    ("LC07", "Declared test command runs and passes"),
    (
        "LC08",
        "Scripts: no unguarded rm, no Python, no swallowed read failures",
    ),
    (
        "LC09",
        "Longest round under cadence and declared command timeout",
    ),
    (
        "LC10",
        "Change log has a row within declared retro interval",
    ),
];

#[derive(Debug, Clone, Serialize)]
pub struct LoopFinding {
    pub rule: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoopReport {
    pub dir: String,
    pub violations: Vec<LoopFinding>,
    pub not_measured: Vec<LoopFinding>,
}

impl LoopReport {
    #[must_use]
    pub fn ok(&self) -> bool {
        self.violations.is_empty() && self.not_measured.is_empty()
    }

    #[must_use]
    pub fn render_text(&self) -> String {
        self.render_text_with(crate::cli::colors::colors_enabled())
    }

    /// Render with an explicit colour switch. With colour off no colour codes
    /// are emitted and the output is byte-identical to the plain text layout.
    fn render_text_with(&self, colour: bool) -> String {
        render(
            "loop",
            &self.dir,
            &self.violations,
            &self.not_measured,
            colour,
        )
    }
}

/// The rule that somebody means, in any case and with blanks around it.
pub(super) fn rule_named<R: Copy>(all: &[R], id: fn(R) -> &'static str, raw: &str) -> Option<R> {
    let wanted = raw.trim().to_ascii_uppercase();
    all.iter().copied().find(|&rule| id(rule) == wanted)
}

/// The text that `pmat comply loop` and `pmat comply harness` print.
pub(super) fn render(
    which: &str,
    dir: &str,
    violations: &[LoopFinding],
    not_measured: &[LoopFinding],
    colour: bool,
) -> String {
    use crate::cli::colors;
    let label = |styled: fn(&str) -> String, text: &str| {
        if colour {
            styled(text)
        } else {
            text.to_string()
        }
    };
    let mut out = format!("{which} comply: {dir}\n");
    for v in violations {
        out.push_str(&format!(
            "  {} {}: {}\n",
            label(colors::fail, "FAIL"),
            v.rule,
            v.message
        ));
    }
    for nm in not_measured {
        out.push_str(&format!(
            "  {} {}: {}\n",
            label(colors::skip, "NOT_MEASURED"),
            nm.rule,
            nm.message
        ));
    }
    if violations.is_empty() && not_measured.is_empty() {
        out.push_str(&format!(
            "  {}: all selected {which} rules satisfied\n",
            label(colors::pass, "PASS")
        ));
    }
    out
}

/// Parsed `loop.toml` contract.
#[derive(Debug, Clone)]
pub struct LoopContract {
    pub cadence_secs: u64,
    pub command_timeout_secs: u64,
    pub retro_interval_secs: u64,
    pub worker_model: String,
    pub allowed_write_kinds: HashSet<String>,
    pub per_round_write_cap: usize,
    pub never_list: HashSet<String>,
    pub ledger_path: String,
    pub stop_file: String,
    pub heartbeat_file: String,
    pub heartbeat_tag: String,
    pub changelog_path: String,
    pub test_command: Vec<String>,
}

pub(super) fn req_str(tbl: &toml::Table, key: &str) -> Result<String, String> {
    let val = tbl
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if val.is_empty() {
        return Err(format!("missing or empty required field `{key}`"));
    }
    Ok(val.to_string())
}

fn req_u64(tbl: &toml::Table, key: &str) -> Result<u64, String> {
    let n = tbl
        .get(key)
        .and_then(toml::Value::as_integer)
        .ok_or_else(|| format!("missing integer field `{key}`"))?;
    if n <= 0 {
        return Err(format!("field `{key}` must be > 0"));
    }
    Ok(n as u64)
}

fn req_str_vec(tbl: &toml::Table, key: &str) -> Result<Vec<String>, String> {
    let arr = tbl
        .get(key)
        .and_then(toml::Value::as_array)
        .ok_or_else(|| format!("missing array field `{key}`"))?;
    let vals: Vec<String> = arr
        .iter()
        .filter_map(toml::Value::as_str)
        .map(str::to_string)
        .collect();
    if vals.is_empty() {
        return Err(format!("array field `{key}` cannot be empty"));
    }
    Ok(vals)
}

fn opt_str_set(tbl: &toml::Table, key: &str) -> HashSet<String> {
    tbl.get(key)
        .and_then(toml::Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn load_loop_contract(dir: &Path) -> Result<LoopContract, String> {
    let raw = fs::read_to_string(dir.join("loop.toml"))
        .map_err(|e| format!("cannot read loop.toml: {e}"))?;
    let val: toml::Value = toml::from_str(&raw).map_err(|e| format!("invalid loop.toml: {e}"))?;
    let tbl = val
        .as_table()
        .ok_or_else(|| "loop.toml root must be a table".to_string())?;
    // Nothing reads these three. A contract without them is refused all the same.
    req_str(tbl, "name")?;
    req_str(tbl, "owner")?;
    req_str(tbl, "prompt_file")?;
    Ok(LoopContract {
        cadence_secs: req_u64(tbl, "cadence_secs")?,
        command_timeout_secs: req_u64(tbl, "command_timeout_secs")?,
        retro_interval_secs: req_u64(tbl, "retro_interval_secs")?,
        worker_model: req_str(tbl, "worker_model")?,
        allowed_write_kinds: req_str_vec(tbl, "allowed_write_kinds")?
            .into_iter()
            .collect(),
        per_round_write_cap: req_u64(tbl, "per_round_write_cap")? as usize,
        never_list: opt_str_set(tbl, "never_list"),
        ledger_path: req_str(tbl, "ledger_path")?,
        stop_file: req_str(tbl, "stop_file")?,
        heartbeat_file: req_str(tbl, "heartbeat_file")?,
        heartbeat_tag: req_str(tbl, "heartbeat_tag")?,
        changelog_path: req_str(tbl, "changelog_path")?,
        test_command: req_str_vec(tbl, "test_command")?,
    })
}

fn push_fail(report: &mut LoopReport, rule: LoopRule, msg: String) {
    report.violations.push(LoopFinding {
        rule: rule.id().into(),
        message: msg,
    });
}

fn push_nm(report: &mut LoopReport, rule: LoopRule, msg: String) {
    report.not_measured.push(LoopFinding {
        rule: rule.id().into(),
        message: msg,
    });
}

fn read_jsonl(path: &Path) -> Result<Vec<serde_json::Value>, String> {
    let raw =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut rows = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let v: serde_json::Value = serde_json::from_str(trimmed)
            .map_err(|e| format!("{}:{}: invalid JSON: {e}", path.display(), idx + 1))?;
        rows.push(v);
    }
    Ok(rows)
}

fn check_lc02(dir: &Path, c: &LoopContract, now_epoch: u64, report: &mut LoopReport) {
    let path = dir.join(&c.heartbeat_file);
    let Ok(raw) = fs::read_to_string(&path) else {
        push_nm(
            report,
            LoopRule::Lc02,
            format!("cannot read heartbeat {}", path.display()),
        );
        return;
    };
    let max_age = (c.cadence_secs * 3) / 2;
    let latest = raw
        .lines()
        .filter(|l| l.contains(&c.heartbeat_tag))
        .filter_map(|l| l.split_whitespace().next()?.parse::<u64>().ok())
        .max();
    match latest {
        Some(ts) if now_epoch.saturating_sub(ts) <= max_age => {}
        Some(ts) => push_fail(
            report,
            LoopRule::Lc02,
            format!(
                "heartbeat stale: age {}s > 1.5x cadence ({max_age}s)",
                now_epoch.saturating_sub(ts)
            ),
        ),
        None => push_fail(
            report,
            LoopRule::Lc02,
            format!("no heartbeat line tagged `{}`", c.heartbeat_tag),
        ),
    }
}

fn check_lc03(rows: &[serde_json::Value], report: &mut LoopReport) {
    for (i, row) in rows.iter().enumerate() {
        if row.get("kind").and_then(serde_json::Value::as_str) == Some("write") {
            let has_rb = row
                .get("read_back")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|s| !s.trim().is_empty());
            if !has_rb {
                push_fail(
                    report,
                    LoopRule::Lc03,
                    format!("ledger row {} write missing read_back", i + 1),
                );
            }
        }
    }
}

fn validate_stop_rows(stops: &[serde_json::Value], now_epoch: u64, report: &mut LoopReport) {
    for stop in stops {
        match stop
            .get("expires_at_epoch")
            .and_then(serde_json::Value::as_u64)
        {
            None => push_fail(
                report,
                LoopRule::Lc04,
                "stop row missing expires_at_epoch".into(),
            ),
            Some(ts) if ts <= now_epoch => {
                push_fail(
                    report,
                    LoopRule::Lc04,
                    format!("expired stop row ({ts} <= {now_epoch})"),
                );
            }
            Some(_) => {}
        }
    }
}

fn check_lc04(
    dir: &Path,
    c: &LoopContract,
    rows: &[serde_json::Value],
    now_epoch: u64,
    report: &mut LoopReport,
) {
    let stops = match read_jsonl(&dir.join(&c.stop_file)) {
        Ok(s) => s,
        Err(e) => {
            push_nm(report, LoopRule::Lc04, e);
            return;
        }
    };
    validate_stop_rows(&stops, now_epoch, report);
    let stopped_ids: HashSet<&str> = stops
        .iter()
        .filter_map(|s| s.get("write_id").and_then(serde_json::Value::as_str))
        .collect();
    for row in rows
        .iter()
        .filter(|r| r.get("undone").and_then(serde_json::Value::as_bool) == Some(true))
    {
        let wid = row
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if !stopped_ids.contains(wid) {
            push_fail(
                report,
                LoopRule::Lc04,
                format!("undone write `{wid}` has no matching stop row"),
            );
        }
    }
}

fn check_write_row(
    c: &LoopContract,
    row: &serde_json::Value,
    per_round: &mut std::collections::HashMap<String, usize>,
    report: &mut LoopReport,
) {
    let action = row
        .get("action")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if c.never_list.contains(action) {
        push_fail(
            report,
            LoopRule::Lc05,
            format!("never-list action `{action}` in ledger"),
        );
    }
    if row.get("kind").and_then(serde_json::Value::as_str) != Some("write") {
        return;
    }
    let wkind = row
        .get("write_kind")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if !c.allowed_write_kinds.contains(wkind) {
        push_fail(
            report,
            LoopRule::Lc05,
            format!("disallowed write kind `{wkind}`"),
        );
    }
    let round = row
        .get("round")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("0");
    *per_round.entry(round.to_string()).or_default() += 1;
}

fn check_lc05(c: &LoopContract, rows: &[serde_json::Value], report: &mut LoopReport) {
    let mut per_round = std::collections::HashMap::new();
    for row in rows {
        check_write_row(c, row, &mut per_round, report);
    }
    for (round, count) in per_round {
        if count > c.per_round_write_cap {
            push_fail(
                report,
                LoopRule::Lc05,
                format!(
                    "round `{round}` had {count} writes > cap {}",
                    c.per_round_write_cap
                ),
            );
        }
    }
}

fn check_lc06(c: &LoopContract, rows: &[serde_json::Value], report: &mut LoopReport) {
    for row in rows {
        if let Some(model) = row.get("worker_model").and_then(serde_json::Value::as_str) {
            if model != c.worker_model {
                push_fail(
                    report,
                    LoopRule::Lc06,
                    format!(
                        "worker launched on `{model}`, expected `{}`",
                        c.worker_model
                    ),
                );
            }
        }
    }
}

fn check_lc07(dir: &Path, c: &LoopContract, runner: &dyn CommandRunner, report: &mut LoopReport) {
    let prog = &c.test_command[0];
    let args: Vec<&str> = c.test_command[1..].iter().map(String::as_str).collect();
    match runner.run(prog, &args, dir) {
        Ok(res) if res.exit_code == 0 => {}
        Ok(res) => push_fail(
            report,
            LoopRule::Lc07,
            format!("test command `{prog}` exited {}", res.exit_code),
        ),
        Err(e) => push_nm(report, LoopRule::Lc07, e),
    }
}

fn script_has_unguarded_rm(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.starts_with('#') || !trimmed.contains("rm ") {
        return false;
    }
    trimmed.contains('$') && !trimmed.contains(":?")
}

fn script_swallows_read(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.starts_with('#') {
        return false;
    }
    (trimmed.contains("cat ") || trimmed.contains("read "))
        && (trimmed.contains("|| true") || trimmed.contains("2>/dev/null"))
}

fn inspect_script_line(path: &Path, line_no: usize, line: &str, report: &mut LoopReport) {
    let t = line.trim();
    if t.starts_with('#') {
        return;
    }
    if t.contains("python3 ") || t.contains("python ") {
        push_fail(
            report,
            LoopRule::Lc08,
            format!("{}:{line_no}: Python invocation forbidden", path.display()),
        );
    }
    if script_has_unguarded_rm(t) {
        push_fail(
            report,
            LoopRule::Lc08,
            format!("{}:{line_no}: unguarded rm with variable", path.display()),
        );
    }
    if script_swallows_read(t) {
        push_fail(
            report,
            LoopRule::Lc08,
            format!("{}:{line_no}: swallowed read failure", path.display()),
        );
    }
}

fn inspect_script_file(path: &Path, report: &mut LoopReport) {
    if path.extension().and_then(|e| e.to_str()) == Some("py") {
        push_fail(
            report,
            LoopRule::Lc08,
            format!("Python script forbidden: {}", path.display()),
        );
        return;
    }
    if let Ok(raw) = fs::read_to_string(path) {
        for (idx, line) in raw.lines().enumerate() {
            inspect_script_line(path, idx + 1, line, report);
        }
    }
}

fn check_lc08(dir: &Path, report: &mut LoopReport) {
    let scripts_dir = dir.join("scripts");
    let target = if scripts_dir.is_dir() {
        scripts_dir
    } else {
        dir.to_path_buf()
    };
    let Ok(entries) = fs::read_dir(&target) else {
        push_nm(
            report,
            LoopRule::Lc08,
            format!("cannot read {}", target.display()),
        );
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        if p.is_file() && matches!(ext, "sh" | "bash" | "py") {
            inspect_script_file(&p, report);
        }
    }
}

fn check_lc09(c: &LoopContract, rows: &[serde_json::Value], report: &mut LoopReport) {
    let max_secs = rows
        .iter()
        .filter_map(|r| r.get("duration_secs").and_then(serde_json::Value::as_u64))
        .max()
        .unwrap_or(0);
    if max_secs >= c.cadence_secs {
        push_fail(
            report,
            LoopRule::Lc09,
            format!("longest round {max_secs}s >= cadence {}s", c.cadence_secs),
        );
    }
    if max_secs >= c.command_timeout_secs {
        push_fail(
            report,
            LoopRule::Lc09,
            format!(
                "longest round {max_secs}s >= timeout {}s",
                c.command_timeout_secs
            ),
        );
    }
}

fn check_lc10(dir: &Path, c: &LoopContract, now_epoch: u64, report: &mut LoopReport) {
    let path = dir.join(&c.changelog_path);
    let Ok(raw) = fs::read_to_string(&path) else {
        push_nm(
            report,
            LoopRule::Lc10,
            format!("cannot read changelog {}", path.display()),
        );
        return;
    };
    let latest = raw
        .lines()
        .filter_map(|l| l.split_whitespace().next()?.parse::<u64>().ok())
        .max();
    match latest {
        Some(ts) if now_epoch.saturating_sub(ts) <= c.retro_interval_secs => {}
        Some(ts) => push_fail(
            report,
            LoopRule::Lc10,
            format!(
                "changelog stale: {}s > retro interval {}s",
                now_epoch.saturating_sub(ts),
                c.retro_interval_secs
            ),
        ),
        None => push_fail(
            report,
            LoopRule::Lc10,
            "changelog has no timestamped retro rows".into(),
        ),
    }
}

/// Evaluate selected rules on `loop_dir` at `now_epoch`.
pub fn evaluate_loop(
    loop_dir: &Path,
    rules: &[LoopRule],
    runner: &dyn CommandRunner,
    now_epoch: u64,
) -> LoopReport {
    let mut report = LoopReport {
        dir: loop_dir.display().to_string(),
        violations: Vec::new(),
        not_measured: Vec::new(),
    };
    let selected: HashSet<LoopRule> = rules.iter().copied().collect();
    let contract = match load_loop_contract(loop_dir) {
        Ok(c) => c,
        Err(e) => {
            push_fail(&mut report, LoopRule::Lc01, e);
            return report;
        }
    };
    let ledger = read_jsonl(&loop_dir.join(&contract.ledger_path));
    run_loop_rules(
        loop_dir,
        &contract,
        &selected,
        &ledger,
        runner,
        now_epoch,
        &mut report,
    );
    report
}

type LedgerCheck = fn(&Path, &LoopContract, &[serde_json::Value], u64, &mut LoopReport);

fn run_ledger_rules(
    dir: &Path,
    c: &LoopContract,
    selected: &HashSet<LoopRule>,
    ledger: &Result<Vec<serde_json::Value>, String>,
    now_epoch: u64,
    report: &mut LoopReport,
) {
    let checks: &[(LoopRule, LedgerCheck)] = &[
        (LoopRule::Lc03, |_, _, rows, _, r| check_lc03(rows, r)),
        (LoopRule::Lc04, check_lc04),
        (LoopRule::Lc05, |_, c, rows, _, r| check_lc05(c, rows, r)),
        (LoopRule::Lc06, |_, c, rows, _, r| check_lc06(c, rows, r)),
        (LoopRule::Lc09, |_, c, rows, _, r| check_lc09(c, rows, r)),
    ];
    for &(rule, f) in checks {
        if !selected.contains(&rule) {
            continue;
        }
        match ledger {
            Ok(rows) => f(dir, c, rows, now_epoch, report),
            Err(e) => push_nm(report, rule, e.clone()),
        }
    }
}

fn run_loop_rules(
    dir: &Path,
    c: &LoopContract,
    selected: &HashSet<LoopRule>,
    ledger: &Result<Vec<serde_json::Value>, String>,
    runner: &dyn CommandRunner,
    now_epoch: u64,
    report: &mut LoopReport,
) {
    if selected.contains(&LoopRule::Lc02) {
        check_lc02(dir, c, now_epoch, report);
    }
    run_ledger_rules(dir, c, selected, ledger, now_epoch, report);
    if selected.contains(&LoopRule::Lc07) {
        check_lc07(dir, c, runner, report);
    }
    if selected.contains(&LoopRule::Lc08) {
        check_lc08(dir, report);
    }
    if selected.contains(&LoopRule::Lc10) {
        check_lc10(dir, c, now_epoch, report);
    }
}

pub fn parse_loop_rules(raw: &[String]) -> Result<Vec<LoopRule>> {
    if raw.is_empty() {
        return Ok(LoopRule::ALL.to_vec());
    }
    raw.iter().map(|s| LoopRule::parse(s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    struct FakeRunner {
        code: i32,
    }
    impl CommandRunner for FakeRunner {
        fn run(&self, _p: &str, _a: &[&str], _cwd: &Path) -> Result<CommandResult, String> {
            Ok(CommandResult {
                exit_code: self.code,
            })
        }
    }

    const NOW: u64 = 1_700_000_000;

    fn seed_clean_loop(dir: &Path) {
        fs::write(
            dir.join("loop.toml"),
            r#"
name = "triage-loop"
owner = "ops"
cadence_secs = 600
command_timeout_secs = 120
retro_interval_secs = 86400
prompt_file = "prompt.md"
worker_model = "claude-sonnet-5-5"
allowed_write_kinds = ["label", "comment"]
per_round_write_cap = 3
never_list = ["force-push", "delete"]
ledger_path = "ledger.jsonl"
stop_file = "stops.jsonl"
heartbeat_file = "heartbeat.log"
heartbeat_tag = "[triage-loop]"
changelog_path = "changelog.log"
test_command = ["true"]
"#,
        )
        .expect("write loop.toml");
        fs::write(
            dir.join("heartbeat.log"),
            format!("{} [triage-loop] ok\n", NOW - 60),
        )
        .expect("write heartbeat");
        fs::write(
            dir.join("ledger.jsonl"),
            r#"{"id":"w1","round":"1","kind":"write","write_kind":"label","action":"label","read_back":"ok","worker_model":"claude-sonnet-5-5","duration_secs":30}"#,
        )
        .expect("write ledger");
        fs::write(dir.join("stops.jsonl"), "").expect("write stops");
        fs::write(
            dir.join("changelog.log"),
            format!("{} retro complete\n", NOW - 100),
        )
        .expect("write changelog");
        fs::create_dir_all(dir.join("scripts")).expect("mkdir scripts");
        fs::write(
            dir.join("scripts/run.sh"),
            "#!/usr/bin/env bash\nrm -f \"${TMP_FILE:?}\"\n",
        )
        .expect("write script");
    }

    #[test]
    fn falsify_lc_control_clean_loop_passes_all_10_rules() {
        let dir = TempDir::new().expect("tempdir");
        seed_clean_loop(dir.path());
        let rep = evaluate_loop(dir.path(), LoopRule::ALL, &FakeRunner { code: 0 }, NOW);
        assert!(rep.ok(), "{}", rep.render_text());
    }

    fn assert_lc_fails(dir: &Path, rule: LoopRule, code: i32) {
        let rep = evaluate_loop(dir, &[rule], &FakeRunner { code }, NOW);
        assert!(
            rep.violations.iter().any(|v| v.rule == rule.id()),
            "expected {} violation, got: {}",
            rule.id(),
            rep.render_text()
        );
    }

    #[test]
    fn falsify_lc_001_missing_field_fails() {
        let d = TempDir::new().expect("tempdir");
        fs::write(d.path().join("loop.toml"), "name = \"broken\"\n").expect("write");
        assert_lc_fails(d.path(), LoopRule::Lc01, 0);
    }

    #[test]
    fn falsify_lc_002_to_005_planted_violations_fail() {
        let d2 = TempDir::new().expect("tempdir");
        seed_clean_loop(d2.path());
        fs::write(
            d2.path().join("heartbeat.log"),
            format!("{} [triage-loop] old\n", NOW - 5000),
        )
        .expect("write");
        assert_lc_fails(d2.path(), LoopRule::Lc02, 0);

        let d3 = TempDir::new().expect("tempdir");
        seed_clean_loop(d3.path());
        fs::write(
            d3.path().join("ledger.jsonl"),
            r#"{"id":"w1","kind":"write"}"#,
        )
        .expect("write");
        assert_lc_fails(d3.path(), LoopRule::Lc03, 0);

        let d4 = TempDir::new().expect("tempdir");
        seed_clean_loop(d4.path());
        fs::write(
            d4.path().join("ledger.jsonl"),
            r#"{"id":"w9","kind":"write","undone":true,"read_back":"ok"}"#,
        )
        .expect("write");
        fs::write(
            d4.path().join("stops.jsonl"),
            format!(
                "{{\"write_id\":\"w1\",\"expires_at_epoch\":{}}}\n",
                NOW - 10
            ),
        )
        .expect("write");
        assert_lc_fails(d4.path(), LoopRule::Lc04, 0);

        let d5 = TempDir::new().expect("tempdir");
        seed_clean_loop(d5.path());
        fs::write(d5.path().join("ledger.jsonl"), r#"{"id":"w1","kind":"write","write_kind":"label","action":"force-push","read_back":"ok"}"#).expect("write");
        assert_lc_fails(d5.path(), LoopRule::Lc05, 0);
    }

    #[test]
    fn falsify_lc_006_to_010_planted_violations_fail() {
        let d6 = TempDir::new().expect("tempdir");
        seed_clean_loop(d6.path());
        fs::write(
            d6.path().join("ledger.jsonl"),
            r#"{"worker_model":"wrong-model"}"#,
        )
        .expect("write");
        assert_lc_fails(d6.path(), LoopRule::Lc06, 0);

        let d7 = TempDir::new().expect("tempdir");
        seed_clean_loop(d7.path());
        assert_lc_fails(d7.path(), LoopRule::Lc07, 1);

        let d8 = TempDir::new().expect("tempdir");
        seed_clean_loop(d8.path());
        fs::write(
            d8.path().join("scripts/bad.sh"),
            "#!/usr/bin/env bash\nrm -rf $DIR\ncat x || true\n",
        )
        .expect("write");
        assert_lc_fails(d8.path(), LoopRule::Lc08, 0);

        let d9 = TempDir::new().expect("tempdir");
        seed_clean_loop(d9.path());
        fs::write(d9.path().join("ledger.jsonl"), r#"{"duration_secs":300}"#).expect("write");
        assert_lc_fails(d9.path(), LoopRule::Lc09, 0);

        let d10 = TempDir::new().expect("tempdir");
        seed_clean_loop(d10.path());
        fs::write(
            d10.path().join("changelog.log"),
            format!("{} old\n", NOW - 999_999),
        )
        .expect("write");
        assert_lc_fails(d10.path(), LoopRule::Lc10, 0);
    }

    #[test]
    fn render_text_with_colour_off_matches_plain_layout() {
        let fail = LoopReport {
            dir: "d".to_string(),
            violations: vec![LoopFinding {
                rule: "LC01".to_string(),
                message: "m".to_string(),
            }],
            not_measured: vec![],
        };
        assert_eq!(
            fail.render_text_with(false),
            "loop comply: d\n  FAIL LC01: m\n"
        );
        let pass = LoopReport {
            dir: "d".to_string(),
            violations: vec![],
            not_measured: vec![],
        };
        assert_eq!(
            pass.render_text_with(false),
            "loop comply: d\n  PASS: all selected loop rules satisfied\n"
        );
        let not_measured = LoopReport {
            dir: "d".to_string(),
            violations: vec![],
            not_measured: vec![LoopFinding {
                rule: "LC02".to_string(),
                message: "m".to_string(),
            }],
        };
        assert_eq!(
            not_measured.render_text_with(false),
            "loop comply: d\n  NOT_MEASURED LC02: m\n"
        );
    }
}
