#![cfg_attr(coverage_nightly, coverage(off))]
//! `pmat harness comply` / `pmat comply harness` — validate an agent harness
//! against a `harness.toml` contract (GH #2066).

use crate::services::loop_comply::CommandRunner;
use anyhow::{bail, Result};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

/// Harness compliance rules HC01..HC12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum HarnessRule {
    Hc01,
    Hc02,
    Hc03,
    Hc04,
    Hc05,
    Hc06,
    Hc07,
    Hc08,
    Hc09,
    Hc10,
    Hc11,
    Hc12,
}

impl HarnessRule {
    pub const ALL: &'static [HarnessRule] = &[
        HarnessRule::Hc01,
        HarnessRule::Hc02,
        HarnessRule::Hc03,
        HarnessRule::Hc04,
        HarnessRule::Hc05,
        HarnessRule::Hc06,
        HarnessRule::Hc07,
        HarnessRule::Hc08,
        HarnessRule::Hc09,
        HarnessRule::Hc10,
        HarnessRule::Hc11,
        HarnessRule::Hc12,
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
        let up = raw.trim().to_ascii_uppercase();
        for &r in Self::ALL {
            if r.id() == up {
                return Ok(r);
            }
        }
        bail!("unknown harness comply rule id: `{raw}`")
    }
}

const RULE_META: &[(&str, &str)] = &[
    (
        "HC01",
        "harness.toml parses and required fields are present",
    ),
    (
        "HC02",
        "Each instruction file and total chain within byte budgets",
    ),
    (
        "HC03",
        "No duplicate instruction files; deployed copy pairs are byte-identical",
    ),
    ("HC04", "Every path referenced by instruction files exists"),
    (
        "HC05",
        "Settings file parses and declared keys hold expected values",
    ),
    (
        "HC06",
        "Every required hook exists, is executable, and passes --self-test",
    ),
    (
        "HC07",
        "Every agent definition has a model in allowed_models",
    ),
    (
        "HC08",
        "Skill frontmatter is valid (name and description present)",
    ),
    (
        "HC09",
        "Memory index and memory files are in bijection with valid frontmatter",
    ),
    (
        "HC10",
        "No secret or email pattern in instruction or memory files",
    ),
    ("HC11", "Every declared tool answers --version with exit 0"),
    (
        "HC12",
        "Permissions: allow entries within allowed set; required deny entries present",
    ),
];

#[derive(Debug, Clone, Serialize)]
pub struct HarnessFinding {
    pub rule: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HarnessReport {
    pub dir: String,
    pub violations: Vec<HarnessFinding>,
    pub not_measured: Vec<HarnessFinding>,
}

impl HarnessReport {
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
        use crate::cli::colors;
        let label = |styled: fn(&str) -> String, text: &str| {
            if colour {
                styled(text)
            } else {
                text.to_string()
            }
        };
        let mut out = format!("harness comply: {}\n", self.dir);
        for v in &self.violations {
            out.push_str(&format!(
                "  {} {}: {}\n",
                label(colors::fail, "FAIL"),
                v.rule,
                v.message
            ));
        }
        for nm in &self.not_measured {
            out.push_str(&format!(
                "  {} {}: {}\n",
                label(colors::skip, "NOT_MEASURED"),
                nm.rule,
                nm.message
            ));
        }
        if self.ok() {
            out.push_str(&format!(
                "  {}: all selected harness rules satisfied\n",
                label(colors::pass, "PASS")
            ));
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct InstructionBudget {
    pub path: String,
    pub max_bytes: usize,
}

#[derive(Debug, Clone)]
pub struct CopyPair {
    pub source: String,
    pub host: String,
}

#[derive(Debug, Clone)]
pub struct HarnessContract {
    pub name: String,
    pub total_byte_budget: usize,
    pub instructions: Vec<InstructionBudget>,
    pub copy_pairs: Vec<CopyPair>,
    pub settings_file: String,
    pub expected_settings: BTreeMap<String, String>,
    pub required_hooks: Vec<String>,
    pub agents_dir: String,
    pub allowed_models: HashSet<String>,
    pub skills_dir: String,
    pub memory_dir: String,
    pub memory_index: String,
    pub required_tools: Vec<String>,
    pub allowed_permissions: HashSet<String>,
    pub required_deny: HashSet<String>,
}

fn req_str(tbl: &toml::Table, key: &str) -> Result<String, String> {
    let s = tbl
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if s.is_empty() {
        return Err(format!("missing required string `{key}`"));
    }
    Ok(s.to_string())
}

fn req_usize(tbl: &toml::Table, key: &str) -> Result<usize, String> {
    let n = tbl
        .get(key)
        .and_then(toml::Value::as_integer)
        .ok_or_else(|| format!("missing integer `{key}`"))?;
    if n <= 0 {
        return Err(format!("`{key}` must be > 0"));
    }
    Ok(n as usize)
}

fn str_vec(tbl: &toml::Table, key: &str) -> Vec<String> {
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

fn parse_instructions(tbl: &toml::Table) -> Result<Vec<InstructionBudget>, String> {
    let arr = tbl
        .get("instructions")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| "missing `instructions` array".to_string())?;
    let mut out = Vec::new();
    for item in arr {
        let t = item
            .as_table()
            .ok_or_else(|| "each instruction must be a table".to_string())?;
        out.push(InstructionBudget {
            path: req_str(t, "path")?,
            max_bytes: req_usize(t, "max_bytes")?,
        });
    }
    if out.is_empty() {
        return Err("`instructions` cannot be empty".into());
    }
    Ok(out)
}

fn parse_copy_pairs(tbl: &toml::Table) -> Vec<CopyPair> {
    tbl.get("copy_pairs")
        .and_then(toml::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(toml::Value::as_table)
                .filter_map(|t| {
                    Some(CopyPair {
                        source: t.get("source")?.as_str()?.to_string(),
                        host: t.get("host")?.as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_expected_settings(tbl: &toml::Table) -> BTreeMap<String, String> {
    tbl.get("expected_settings")
        .and_then(toml::Value::as_table)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

pub fn load_harness_contract(dir: &Path) -> Result<HarnessContract, String> {
    let raw = fs::read_to_string(dir.join("harness.toml"))
        .map_err(|e| format!("cannot read harness.toml: {e}"))?;
    let val: toml::Value =
        toml::from_str(&raw).map_err(|e| format!("invalid harness.toml: {e}"))?;
    let tbl = val
        .as_table()
        .ok_or_else(|| "harness.toml root must be a table".to_string())?;
    Ok(HarnessContract {
        name: req_str(tbl, "name")?,
        total_byte_budget: req_usize(tbl, "total_byte_budget")?,
        instructions: parse_instructions(tbl)?,
        copy_pairs: parse_copy_pairs(tbl),
        settings_file: req_str(tbl, "settings_file")?,
        expected_settings: parse_expected_settings(tbl),
        required_hooks: str_vec(tbl, "required_hooks"),
        agents_dir: req_str(tbl, "agents_dir")?,
        allowed_models: str_vec(tbl, "allowed_models").into_iter().collect(),
        skills_dir: req_str(tbl, "skills_dir")?,
        memory_dir: req_str(tbl, "memory_dir")?,
        memory_index: req_str(tbl, "memory_index")?,
        required_tools: str_vec(tbl, "required_tools"),
        allowed_permissions: str_vec(tbl, "allowed_permissions").into_iter().collect(),
        required_deny: str_vec(tbl, "required_deny").into_iter().collect(),
    })
}

fn push_fail(r: &mut HarnessReport, rule: HarnessRule, msg: String) {
    r.violations.push(HarnessFinding {
        rule: rule.id().into(),
        message: msg,
    });
}

fn push_nm(r: &mut HarnessReport, rule: HarnessRule, msg: String) {
    r.not_measured.push(HarnessFinding {
        rule: rule.id().into(),
        message: msg,
    });
}

fn check_hc02(dir: &Path, c: &HarnessContract, report: &mut HarnessReport) {
    let mut total = 0usize;
    for inst in &c.instructions {
        let p = dir.join(&inst.path);
        match fs::metadata(&p) {
            Ok(meta) => {
                let sz = meta.len() as usize;
                total += sz;
                if sz > inst.max_bytes {
                    push_fail(
                        report,
                        HarnessRule::Hc02,
                        format!("{} is {}B > budget {}B", inst.path, sz, inst.max_bytes),
                    );
                }
            }
            Err(e) => push_nm(
                report,
                HarnessRule::Hc02,
                format!("cannot stat {}: {e}", inst.path),
            ),
        }
    }
    if total > c.total_byte_budget {
        push_fail(
            report,
            HarnessRule::Hc02,
            format!(
                "instruction chain {}B > total budget {}B",
                total, c.total_byte_budget
            ),
        );
    }
}

fn check_copy_pair(dir: &Path, pair: &CopyPair, report: &mut HarnessReport) {
    match (
        fs::read(dir.join(&pair.source)),
        fs::read(dir.join(&pair.host)),
    ) {
        (Ok(x), Ok(y)) if x == y => {}
        (Ok(_), Ok(_)) => push_fail(
            report,
            HarnessRule::Hc03,
            format!("deployed copy drift: `{}` != `{}`", pair.source, pair.host),
        ),
        _ => push_nm(
            report,
            HarnessRule::Hc03,
            format!("cannot read copy pair `{}` / `{}`", pair.source, pair.host),
        ),
    }
}

fn check_hc03(dir: &Path, c: &HarnessContract, report: &mut HarnessReport) {
    let mut seen = HashSet::new();
    for inst in &c.instructions {
        if !seen.insert(inst.path.as_str()) {
            push_fail(
                report,
                HarnessRule::Hc03,
                format!("duplicate instruction `{}`", inst.path),
            );
        }
    }
    for pair in &c.copy_pairs {
        check_copy_pair(dir, pair, report);
    }
}

fn extract_ref_paths(content: &str) -> Vec<&str> {
    content
        .lines()
        .filter_map(|l| l.trim().strip_prefix("@ref:"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

fn check_hc04(dir: &Path, c: &HarnessContract, report: &mut HarnessReport) {
    for inst in &c.instructions {
        let Ok(raw) = fs::read_to_string(dir.join(&inst.path)) else {
            push_nm(
                report,
                HarnessRule::Hc04,
                format!("cannot read {}", inst.path),
            );
            continue;
        };
        for ref_path in extract_ref_paths(&raw) {
            if !dir.join(ref_path).exists() {
                push_fail(
                    report,
                    HarnessRule::Hc04,
                    format!("{} references missing path `{ref_path}`", inst.path),
                );
            }
        }
    }
}

fn load_settings_json(dir: &Path, c: &HarnessContract) -> Result<serde_json::Value, String> {
    let raw = fs::read_to_string(dir.join(&c.settings_file))
        .map_err(|e| format!("cannot read settings {}: {e}", c.settings_file))?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid JSON in {}: {e}", c.settings_file))
}

fn check_hc05(dir: &Path, c: &HarnessContract, report: &mut HarnessReport) {
    let settings = match load_settings_json(dir, c) {
        Ok(v) => v,
        Err(e) => {
            push_fail(report, HarnessRule::Hc05, e);
            return;
        }
    };
    for (k, expected) in &c.expected_settings {
        let actual = settings.get(k).and_then(serde_json::Value::as_str);
        if actual != Some(expected.as_str()) {
            push_fail(
                report,
                HarnessRule::Hc05,
                format!("settings `{k}` = {actual:?}, expected `{expected}`"),
            );
        }
    }
}

fn check_one_hook(dir: &Path, hook: &str, runner: &dyn CommandRunner, report: &mut HarnessReport) {
    let p = dir.join(hook);
    if !p.is_file() {
        push_fail(
            report,
            HarnessRule::Hc06,
            format!("required hook missing: `{hook}`"),
        );
        return;
    }
    let path_str = p.to_string_lossy().into_owned();
    match runner.run(&path_str, &["--self-test"], dir) {
        Ok(res) if res.exit_code == 0 => {}
        Ok(res) => push_fail(
            report,
            HarnessRule::Hc06,
            format!("hook `{hook}` --self-test exited {}", res.exit_code),
        ),
        Err(e) => push_nm(report, HarnessRule::Hc06, e),
    }
}

fn check_hc06(
    dir: &Path,
    c: &HarnessContract,
    runner: &dyn CommandRunner,
    report: &mut HarnessReport,
) {
    for hook in &c.required_hooks {
        check_one_hook(dir, hook, runner, report);
    }
}

fn extract_frontmatter_field<'a>(content: &'a str, key: &str) -> Option<&'a str> {
    let rest = content.strip_prefix("---\n")?;
    let end = rest.find("\n---")?;
    let fm = &rest[..end];
    let prefix = format!("{key}:");
    fm.lines()
        .find_map(|l| l.trim().strip_prefix(&prefix).map(str::trim))
        .filter(|v| !v.is_empty())
}

fn check_one_agent(p: &Path, allowed: &HashSet<String>, report: &mut HarnessReport) {
    if p.extension().and_then(|e| e.to_str()) != Some("md") {
        return;
    }
    let Ok(raw) = fs::read_to_string(p) else {
        return;
    };
    match extract_frontmatter_field(&raw, "model") {
        Some(m) if allowed.contains(m) => {}
        Some(m) => push_fail(
            report,
            HarnessRule::Hc07,
            format!("{} uses disallowed model `{m}`", p.display()),
        ),
        None => push_fail(
            report,
            HarnessRule::Hc07,
            format!("{} missing `model:` frontmatter", p.display()),
        ),
    }
}

fn check_hc07(dir: &Path, c: &HarnessContract, report: &mut HarnessReport) {
    let agents_dir = dir.join(&c.agents_dir);
    let Ok(entries) = fs::read_dir(&agents_dir) else {
        push_nm(
            report,
            HarnessRule::Hc07,
            format!("cannot read {}", agents_dir.display()),
        );
        return;
    };
    for entry in entries.flatten() {
        check_one_agent(&entry.path(), &c.allowed_models, report);
    }
}

fn check_hc08(dir: &Path, c: &HarnessContract, report: &mut HarnessReport) {
    let skills_dir = dir.join(&c.skills_dir);
    let Ok(entries) = fs::read_dir(&skills_dir) else {
        push_nm(
            report,
            HarnessRule::Hc08,
            format!("cannot read {}", skills_dir.display()),
        );
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        if extract_frontmatter_field(&raw, "name").is_none()
            || extract_frontmatter_field(&raw, "description").is_none()
        {
            push_fail(
                report,
                HarnessRule::Hc08,
                format!(
                    "{} invalid skill frontmatter (requires name + description)",
                    p.display()
                ),
            );
        }
    }
}

fn check_memory_entry(
    p: &Path,
    mem_index: &str,
    indexed: &HashSet<String>,
    report: &mut HarnessReport,
) {
    let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if p.extension().and_then(|e| e.to_str()) != Some("md") || fname == mem_index {
        return;
    }
    if !indexed.contains(fname) {
        push_fail(
            report,
            HarnessRule::Hc09,
            format!("memory file `{fname}` not in index"),
        );
    }
    if fs::read_to_string(p).is_ok_and(|raw| extract_frontmatter_field(&raw, "name").is_none()) {
        push_fail(
            report,
            HarnessRule::Hc09,
            format!("memory file `{fname}` missing frontmatter"),
        );
    }
}

fn check_hc09(dir: &Path, c: &HarnessContract, report: &mut HarnessReport) {
    let mem_dir = dir.join(&c.memory_dir);
    let idx_path = mem_dir.join(&c.memory_index);
    let Ok(idx_raw) = fs::read_to_string(&idx_path) else {
        push_nm(
            report,
            HarnessRule::Hc09,
            format!("cannot read memory index {}", idx_path.display()),
        );
        return;
    };
    let indexed: HashSet<String> = idx_raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    for name in indexed.iter().filter(|n| !mem_dir.join(n).is_file()) {
        push_fail(
            report,
            HarnessRule::Hc09,
            format!("memory index points to missing `{name}`"),
        );
    }
    if let Ok(entries) = fs::read_dir(&mem_dir) {
        for entry in entries.flatten() {
            check_memory_entry(&entry.path(), &c.memory_index, &indexed, report);
        }
    }
}

fn contains_secret_or_email(text: &str) -> bool {
    const PREFIXES: &[&str] = &["ghp_", "sk-", "AKIA", "BEGIN PRIVATE KEY"];
    PREFIXES.iter().any(|p| text.contains(p))
        || text
            .split_whitespace()
            .any(|tok| tok.contains('@') && tok.contains('.') && !tok.starts_with("@ref:"))
}

fn scan_file_for_secrets(path: &Path, label: &str, report: &mut HarnessReport) {
    if fs::read_to_string(path).is_ok_and(|raw| contains_secret_or_email(&raw)) {
        push_fail(
            report,
            HarnessRule::Hc10,
            format!("secret or email detected in `{label}`"),
        );
    }
}

fn check_hc10(dir: &Path, c: &HarnessContract, report: &mut HarnessReport) {
    for inst in &c.instructions {
        scan_file_for_secrets(&dir.join(&inst.path), &inst.path, report);
    }
    if let Ok(entries) = fs::read_dir(dir.join(&c.memory_dir)) {
        for p in entries.flatten().map(|e| e.path()).filter(|p| p.is_file()) {
            let label = p.display().to_string();
            scan_file_for_secrets(&p, &label, report);
        }
    }
}

fn check_hc11(
    dir: &Path,
    c: &HarnessContract,
    runner: &dyn CommandRunner,
    report: &mut HarnessReport,
) {
    for tool in &c.required_tools {
        match runner.run(tool, &["--version"], dir) {
            Ok(res) if res.exit_code == 0 => {}
            Ok(res) => push_fail(
                report,
                HarnessRule::Hc11,
                format!("tool `{tool} --version` exited {}", res.exit_code),
            ),
            Err(e) => push_fail(
                report,
                HarnessRule::Hc11,
                format!("tool `{tool}` failed: {e}"),
            ),
        }
    }
}

fn json_str_list(v: &serde_json::Value, key: &str) -> Vec<String> {
    v.get("permissions")
        .and_then(|p| p.get(key))
        .and_then(serde_json::Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn check_hc12(dir: &Path, c: &HarnessContract, report: &mut HarnessReport) {
    let settings = match load_settings_json(dir, c) {
        Ok(v) => v,
        Err(e) => {
            push_nm(report, HarnessRule::Hc12, e);
            return;
        }
    };
    for entry in json_str_list(&settings, "allow") {
        if !c.allowed_permissions.contains(&entry) {
            push_fail(
                report,
                HarnessRule::Hc12,
                format!("disallowed permission allow `{entry}`"),
            );
        }
    }
    let deny: HashSet<String> = json_str_list(&settings, "deny").into_iter().collect();
    for req in &c.required_deny {
        if !deny.contains(req) {
            push_fail(
                report,
                HarnessRule::Hc12,
                format!("missing required permission deny `{req}`"),
            );
        }
    }
}

/// Evaluate selected harness compliance rules on `harness_dir`.
pub fn evaluate_harness(
    harness_dir: &Path,
    rules: &[HarnessRule],
    runner: &dyn CommandRunner,
) -> HarnessReport {
    let mut report = HarnessReport {
        dir: harness_dir.display().to_string(),
        violations: Vec::new(),
        not_measured: Vec::new(),
    };
    let selected: HashSet<HarnessRule> = rules.iter().copied().collect();
    let contract = match load_harness_contract(harness_dir) {
        Ok(c) => c,
        Err(e) => {
            push_fail(&mut report, HarnessRule::Hc01, e);
            return report;
        }
    };
    dispatch_harness_rules(harness_dir, &contract, &selected, runner, &mut report);
    report
}

type StaticHarnessCheck = fn(&Path, &HarnessContract, &mut HarnessReport);

const STATIC_HARNESS_CHECKS: &[(HarnessRule, StaticHarnessCheck)] = &[
    (HarnessRule::Hc02, check_hc02),
    (HarnessRule::Hc03, check_hc03),
    (HarnessRule::Hc04, check_hc04),
    (HarnessRule::Hc05, check_hc05),
    (HarnessRule::Hc07, check_hc07),
    (HarnessRule::Hc08, check_hc08),
    (HarnessRule::Hc09, check_hc09),
    (HarnessRule::Hc10, check_hc10),
    (HarnessRule::Hc12, check_hc12),
];

fn dispatch_harness_rules(
    dir: &Path,
    c: &HarnessContract,
    selected: &HashSet<HarnessRule>,
    runner: &dyn CommandRunner,
    report: &mut HarnessReport,
) {
    for &(rule, check_fn) in STATIC_HARNESS_CHECKS {
        if selected.contains(&rule) {
            check_fn(dir, c, report);
        }
    }
    if selected.contains(&HarnessRule::Hc06) {
        check_hc06(dir, c, runner, report);
    }
    if selected.contains(&HarnessRule::Hc11) {
        check_hc11(dir, c, runner, report);
    }
}

pub fn parse_harness_rules(raw: &[String]) -> Result<Vec<HarnessRule>> {
    if raw.is_empty() {
        return Ok(HarnessRule::ALL.to_vec());
    }
    raw.iter().map(|s| HarnessRule::parse(s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::loop_comply::CommandResult;
    use tempfile::TempDir;

    struct FakeRunner {
        code: i32,
    }
    impl CommandRunner for FakeRunner {
        fn run(&self, _p: &str, _a: &[&str], _cwd: &Path) -> Result<CommandResult, String> {
            Ok(CommandResult {
                exit_code: self.code,
                stdout: "1.0.0".into(),
                stderr: String::new(),
            })
        }
    }

    fn seed_clean_harness(dir: &Path) {
        fs::write(
            dir.join("harness.toml"),
            r#"
name = "agent-harness"
total_byte_budget = 4096
settings_file = "settings.json"
required_hooks = ["hooks/check.sh"]
agents_dir = "agents"
allowed_models = ["claude-sonnet-5-5"]
skills_dir = "skills"
memory_dir = "memory"
memory_index = "MEMORY.md"
required_tools = ["pmat"]
allowed_permissions = ["Read", "Grep"]
required_deny = ["Bash(rm -rf *)"]

[[instructions]]
path = "CLAUDE.md"
max_bytes = 2048

[[copy_pairs]]
source = "CLAUDE.md"
host = "AGENTS.md"

[expected_settings]
mode = "strict"
"#,
        )
        .expect("write harness.toml");
        fs::write(dir.join("CLAUDE.md"), "# Rules\n@ref:docs/guide.md\n").expect("write claude");
        fs::write(dir.join("AGENTS.md"), "# Rules\n@ref:docs/guide.md\n").expect("write agents");
        fs::create_dir_all(dir.join("docs")).expect("mkdir docs");
        fs::write(dir.join("docs/guide.md"), "# Guide\n").expect("write guide");
        fs::write(
            dir.join("settings.json"),
            r#"{"mode":"strict","permissions":{"allow":["Read"],"deny":["Bash(rm -rf *)"]}}"#,
        )
        .expect("write settings");
        fs::create_dir_all(dir.join("hooks")).expect("mkdir hooks");
        fs::write(dir.join("hooks/check.sh"), "#!/usr/bin/env bash\nexit 0\n").expect("write hook");
        fs::create_dir_all(dir.join("agents")).expect("mkdir agents");
        fs::write(
            dir.join("agents/a.md"),
            "---\nmodel: claude-sonnet-5-5\n---\n",
        )
        .expect("write agent");
        fs::create_dir_all(dir.join("skills")).expect("mkdir skills");
        fs::write(
            dir.join("skills/s.md"),
            "---\nname: s\ndescription: ok\n---\n",
        )
        .expect("write skill");
        fs::create_dir_all(dir.join("memory")).expect("mkdir memory");
        fs::write(dir.join("memory/MEMORY.md"), "m1.md\n").expect("write mem index");
        fs::write(dir.join("memory/m1.md"), "---\nname: m1\n---\nbody\n").expect("write mem1");
    }

    #[test]
    fn falsify_hc_control_clean_harness_passes_all_12_rules() {
        let dir = TempDir::new().expect("tempdir");
        seed_clean_harness(dir.path());
        let rep = evaluate_harness(dir.path(), HarnessRule::ALL, &FakeRunner { code: 0 });
        assert!(rep.ok(), "{}", rep.render_text());
    }

    fn assert_hc_fails(dir: &Path, rule: HarnessRule, code: i32) {
        let rep = evaluate_harness(dir, &[rule], &FakeRunner { code });
        assert!(
            rep.violations.iter().any(|v| v.rule == rule.id()),
            "expected {} violation, got: {}",
            rule.id(),
            rep.render_text()
        );
    }

    #[test]
    fn falsify_hc_001_to_004_planted_violations_fail() {
        let d1 = TempDir::new().expect("tempdir");
        fs::write(d1.path().join("harness.toml"), "name = \"x\"\n").expect("write");
        assert_hc_fails(d1.path(), HarnessRule::Hc01, 0);

        let d2 = TempDir::new().expect("tempdir");
        seed_clean_harness(d2.path());
        fs::write(d2.path().join("CLAUDE.md"), "x".repeat(3000)).expect("write");
        assert_hc_fails(d2.path(), HarnessRule::Hc02, 0);

        let d3 = TempDir::new().expect("tempdir");
        seed_clean_harness(d3.path());
        fs::write(d3.path().join("AGENTS.md"), "drifted").expect("write");
        assert_hc_fails(d3.path(), HarnessRule::Hc03, 0);

        let d4 = TempDir::new().expect("tempdir");
        seed_clean_harness(d4.path());
        fs::write(d4.path().join("CLAUDE.md"), "@ref:docs/missing.md\n").expect("write");
        assert_hc_fails(d4.path(), HarnessRule::Hc04, 0);
    }

    #[test]
    fn falsify_hc_005_to_008_planted_violations_fail() {
        let d5 = TempDir::new().expect("tempdir");
        seed_clean_harness(d5.path());
        fs::write(d5.path().join("settings.json"), r#"{"mode":"loose"}"#).expect("write");
        assert_hc_fails(d5.path(), HarnessRule::Hc05, 0);

        let d6 = TempDir::new().expect("tempdir");
        seed_clean_harness(d6.path());
        assert_hc_fails(d6.path(), HarnessRule::Hc06, 1);

        let d7 = TempDir::new().expect("tempdir");
        seed_clean_harness(d7.path());
        fs::write(
            d7.path().join("agents/a.md"),
            "---\nmodel: bad-model\n---\n",
        )
        .expect("write");
        assert_hc_fails(d7.path(), HarnessRule::Hc07, 0);

        let d8 = TempDir::new().expect("tempdir");
        seed_clean_harness(d8.path());
        fs::write(d8.path().join("skills/s.md"), "# no frontmatter\n").expect("write");
        assert_hc_fails(d8.path(), HarnessRule::Hc08, 0);
    }

    #[test]
    fn falsify_hc_009_to_012_planted_violations_fail() {
        let d9 = TempDir::new().expect("tempdir");
        seed_clean_harness(d9.path());
        fs::write(d9.path().join("memory/orphan.md"), "---\nname: o\n---\n").expect("write");
        assert_hc_fails(d9.path(), HarnessRule::Hc09, 0);

        let d10 = TempDir::new().expect("tempdir");
        seed_clean_harness(d10.path());
        fs::write(d10.path().join("CLAUDE.md"), "token ghp_secret123\n").expect("write");
        assert_hc_fails(d10.path(), HarnessRule::Hc10, 0);

        let d11 = TempDir::new().expect("tempdir");
        seed_clean_harness(d11.path());
        assert_hc_fails(d11.path(), HarnessRule::Hc11, 1);

        let d12 = TempDir::new().expect("tempdir");
        seed_clean_harness(d12.path());
        fs::write(
            d12.path().join("settings.json"),
            r#"{"mode":"strict","permissions":{"allow":["Bash(*)"],"deny":[]}}"#,
        )
        .expect("write");
        assert_hc_fails(d12.path(), HarnessRule::Hc12, 0);
    }

    #[test]
    fn render_text_with_colour_off_matches_plain_layout() {
        let fail = HarnessReport {
            dir: "d".to_string(),
            violations: vec![HarnessFinding {
                rule: "HC01".to_string(),
                message: "m".to_string(),
            }],
            not_measured: vec![],
        };
        assert_eq!(
            fail.render_text_with(false),
            "harness comply: d\n  FAIL HC01: m\n"
        );
        let pass = HarnessReport {
            dir: "d".to_string(),
            violations: vec![],
            not_measured: vec![],
        };
        assert_eq!(
            pass.render_text_with(false),
            "harness comply: d\n  PASS: all selected harness rules satisfied\n"
        );
        let not_measured = HarnessReport {
            dir: "d".to_string(),
            violations: vec![],
            not_measured: vec![HarnessFinding {
                rule: "HC07".to_string(),
                message: "m".to_string(),
            }],
        };
        assert_eq!(
            not_measured.render_text_with(false),
            "harness comply: d\n  NOT_MEASURED HC07: m\n"
        );
    }

    #[test]
    fn frontmatter_field_returns_the_trimmed_value() {
        let content = "---\nname:   s  \ndescription: ok\n---\nbody\n";
        assert_eq!(extract_frontmatter_field(content, "name"), Some("s"));
        assert_eq!(
            extract_frontmatter_field(content, "description"),
            Some("ok")
        );
    }

    #[test]
    fn frontmatter_field_empty_or_absent_is_none() {
        let empty = "---\nname:\ndescription: ok\n---\n";
        assert_eq!(extract_frontmatter_field(empty, "name"), None);
        assert_eq!(extract_frontmatter_field(empty, "model"), None);
        let longer_key = "---\nnames: x\n---\n";
        assert_eq!(extract_frontmatter_field(longer_key, "name"), None);
    }

    #[test]
    fn frontmatter_field_needs_both_fences() {
        assert_eq!(extract_frontmatter_field("name: s\n---\n", "name"), None);
        assert_eq!(extract_frontmatter_field("---\nname: s\n", "name"), None);
    }
}
