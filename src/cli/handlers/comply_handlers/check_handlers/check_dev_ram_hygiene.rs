//! Dev/test build & runtime memory hygiene compliance checks (`CB-2130..CB-2133`).
//!
//! Tracking issue: `paiml/paiml-mcp-agent-toolkit#2151`.
//!
//! # Why the 2130 block and not 2120
//!
//! Issue #2151 originally proposed `CB-2120..CB-2123`, but `CB-2120` is already
//! live in this repository (`CB-2120: Derived Artifacts Fresh`, GH-1641,
//! `check_derived_fresh.rs`). Following the precedent in `check_evidence_gates.rs`
//! (moving out of a colliding band rather than overloading a live `.pmat.yaml`
//! config key), these four checks occupy the next clean aligned block:
//!
//! - `CB-2130`: Dev/Test DWARF Hygiene
//! - `CB-2131`: Dev/Test Codegen & Opt-Level Hygiene
//! - `CB-2132`: CI-vs-Dev Profile Parity
//! - `CB-2133`: Test Fixture Memory Hygiene

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const CB2130_NAME: &str = "CB-2130: Dev/Test DWARF Hygiene";
const CB2131_NAME: &str = "CB-2131: Dev/Test Codegen & Opt-Level Hygiene";
const CB2132_NAME: &str = "CB-2132: CI-vs-Dev Profile Parity";
const CB2133_NAME: &str = "CB-2133: Test Fixture Memory Hygiene";

const CB2131_ALLOW_MARKER: &str = "# cb-2131-allow:";
const MIN_WORKSPACE_MEMBERS_FOR_DWARF_GATE: usize = 5;
const MIN_LOCKFILE_PACKAGES_FOR_DWARF_GATE: usize = 50;
const MAX_SAFE_DEV_CODEGEN_UNITS: i64 = 128;

const DWARF_REMEDIATION: &str = "Add to root Cargo.toml:\n\
    [profile.dev]\n\
    debug = \"line-tables-only\" # or 0\n\
    incremental = false\n\
    [profile.dev.package.\"*\"]\n\
    debug = 0";

#[derive(Debug, Clone, PartialEq, Eq)]
enum DebugSetting {
    Off,
    LineTablesOnly,
    Limited,
    Full,
    Invalid(String),
}

enum ManifestLoad {
    Loaded { raw: String, table: toml::Table },
    EarlyReturn(ComplianceCheck),
}

fn load_root_cargo_manifest(project_path: &Path, check_name: &str) -> ManifestLoad {
    let manifest_path = project_path.join("Cargo.toml");
    if !manifest_path.is_file() {
        return ManifestLoad::EarlyReturn(skip_check(
            check_name,
            "No Cargo.toml found (not a Rust project)",
        ));
    }
    let raw = match fs::read_to_string(&manifest_path) {
        Ok(s) => s,
        Err(e) => {
            return ManifestLoad::EarlyReturn(fail_check(
                check_name,
                format!("Failed to read Cargo.toml: {e}"),
            ));
        }
    };
    let table = match raw.parse::<toml::Table>() {
        Ok(t) => t,
        Err(e) => {
            return ManifestLoad::EarlyReturn(fail_check(
                check_name,
                format!("Failed to parse Cargo.toml: {e}"),
            ));
        }
    };
    if is_workspace_member(project_path, &table) {
        return ManifestLoad::EarlyReturn(skip_check(
            check_name,
            "Workspace member crate; Cargo profiles live in workspace root Cargo.toml",
        ));
    }
    ManifestLoad::Loaded { raw, table }
}

fn ancestor_contains_member(ancestor: &Path, project_path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(ancestor.join("Cargo.toml")) else {
        return false;
    };
    let Ok(parent_table) = raw.parse::<toml::Table>() else {
        return false;
    };
    let Some(ws) = parent_table
        .get("workspace")
        .and_then(toml::Value::as_table)
    else {
        return false;
    };
    workspace_includes_member(ancestor, project_path, ws)
        && !workspace_excludes(ancestor, project_path, ws)
}

fn absolutize_project_path(project_path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(project_path) {
        return canon;
    }
    if project_path.is_absolute() {
        return project_path.to_path_buf();
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(project_path))
        .unwrap_or_else(|_| project_path.to_path_buf())
}

fn is_workspace_member(project_path: &Path, table: &toml::Table) -> bool {
    if table.contains_key("workspace") {
        return false;
    }
    let abs = absolutize_project_path(project_path);
    abs.ancestors()
        .skip(1)
        .take(5)
        .any(|ancestor| ancestor_contains_member(ancestor, &abs))
}

fn match_glob_middle_parts(mut rest: &str, mids: &[&str]) -> bool {
    for mid in mids {
        let Some(pos) = rest.find(mid) else {
            return false;
        };
        rest = &rest[pos + mid.len()..];
    }
    true
}

fn segment_matches_glob(pattern: &str, segment: &str) -> bool {
    if !pattern.contains('*') {
        return pattern == segment;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let Some(after_prefix) = segment.strip_prefix(parts[0]) else {
        return false;
    };
    let Some(middle) = after_prefix.strip_suffix(parts[parts.len() - 1]) else {
        return false;
    };
    match_glob_middle_parts(middle, &parts[1..parts.len() - 1])
}

fn normalize_workspace_rel_path(path: &str) -> &str {
    let mut s = path.trim_end_matches('/');
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped;
    }
    s.trim_end_matches('/')
}

fn member_pattern_matches(pattern: &str, rel_path: &str) -> bool {
    let pat = normalize_workspace_rel_path(pattern);
    let rel = normalize_workspace_rel_path(rel_path);
    let pat_parts: Vec<&str> = pat.split('/').collect();
    let rel_parts: Vec<&str> = rel.split('/').collect();
    pat_parts.len() == rel_parts.len()
        && pat_parts
            .iter()
            .zip(rel_parts.iter())
            .all(|(p, r)| segment_matches_glob(p, r))
}

fn workspace_includes_member(ws_root: &Path, member_path: &Path, ws: &toml::Table) -> bool {
    let Ok(rel) = member_path.strip_prefix(ws_root) else {
        return false;
    };
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    ws.get("members")
        .and_then(toml::Value::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .filter_map(toml::Value::as_str)
                .any(|pat| member_pattern_matches(pat, &rel_str))
        })
}

fn workspace_excludes(ws_root: &Path, member_path: &Path, ws: &toml::Table) -> bool {
    let Ok(rel) = member_path.strip_prefix(ws_root) else {
        return false;
    };
    let rel_owned = rel.to_string_lossy().replace('\\', "/");
    let rel_norm = normalize_workspace_rel_path(&rel_owned);
    ws.get("exclude")
        .and_then(toml::Value::as_array)
        .is_some_and(|arr| {
            arr.iter().filter_map(toml::Value::as_str).any(|raw_pat| {
                let pat = normalize_workspace_rel_path(raw_pat);
                !pat.is_empty() && (pat == rel_norm || rel_norm.starts_with(&format!("{pat}/")))
            })
        })
}

fn fail_check(name: &str, message: String) -> ComplianceCheck {
    ComplianceCheck {
        name: name.to_string(),
        status: CheckStatus::Fail,
        message,
        severity: Severity::Warning,
    }
}

fn pass_check(name: &str, message: String) -> ComplianceCheck {
    ComplianceCheck {
        name: name.to_string(),
        status: CheckStatus::Pass,
        message,
        severity: Severity::Info,
    }
}

fn parse_debug_int(n: i64) -> DebugSetting {
    match n {
        0 => DebugSetting::Off,
        1 => DebugSetting::Limited,
        2 => DebugSetting::Full,
        other => DebugSetting::Invalid(other.to_string()),
    }
}

fn parse_debug_str(s: &str) -> DebugSetting {
    match s {
        "none" => DebugSetting::Off,
        "line-tables-only" | "line-directives-only" => DebugSetting::LineTablesOnly,
        "limited" => DebugSetting::Limited,
        "full" => DebugSetting::Full,
        other => DebugSetting::Invalid(other.to_string()),
    }
}

fn parse_debug_setting(val: &toml::Value) -> DebugSetting {
    if let Some(b) = val.as_bool() {
        return if b {
            DebugSetting::Full
        } else {
            DebugSetting::Off
        };
    }
    if let Some(n) = val.as_integer() {
        return parse_debug_int(n);
    }
    if let Some(s) = val.as_str() {
        return parse_debug_str(s);
    }
    DebugSetting::Invalid(val.to_string())
}

fn profile_table<'a>(root: &'a toml::Table, profile: &str) -> Option<&'a toml::Table> {
    root.get("profile")
        .and_then(toml::Value::as_table)
        .and_then(|p| p.get(profile))
        .and_then(toml::Value::as_table)
}

fn profile_wildcard_pkg<'a>(root: &'a toml::Table, profile: &str) -> Option<&'a toml::Table> {
    profile_table(root, profile)
        .and_then(|p| p.get("package"))
        .and_then(toml::Value::as_table)
        .and_then(|pkgs| pkgs.get("*"))
        .and_then(toml::Value::as_table)
}

fn profile_debug(root: &toml::Table, profile: &str) -> Option<DebugSetting> {
    profile_table(root, profile)
        .and_then(|t| t.get("debug"))
        .map(parse_debug_setting)
}

fn wildcard_pkg_debug(root: &toml::Table, profile: &str) -> Option<DebugSetting> {
    profile_wildcard_pkg(root, profile)
        .and_then(|t| t.get("debug"))
        .map(parse_debug_setting)
}

fn is_lean_root_debug(setting: Option<&DebugSetting>) -> bool {
    matches!(
        setting,
        Some(DebugSetting::Off | DebugSetting::LineTablesOnly)
    )
}

fn has_binary_target(project_path: &Path, table: &toml::Table) -> bool {
    if table
        .get("bin")
        .and_then(toml::Value::as_array)
        .is_some_and(|bins| !bins.is_empty())
    {
        return true;
    }
    if project_path.join("src/main.rs").is_file() {
        return true;
    }
    let bin_dir = project_path.join("src/bin");
    fs::read_dir(&bin_dir)
        .ok()
        .is_some_and(|entries| entries.flatten().any(|e| is_rust_bin_entry(&e.path())))
}

fn is_rust_bin_entry(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some("rs") || path.join("main.rs").is_file()
}

fn visit_glob_member_entry(
    entry: fs::DirEntry,
    pattern: &str,
    rest: &[&str],
    out: &mut Vec<PathBuf>,
) {
    let Ok(file_type) = entry.file_type() else {
        return;
    };
    if !file_type.is_dir() {
        return;
    }
    let p = entry.path();
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if segment_matches_glob(pattern, name) {
        expand_member_segments(&p, rest, out);
    }
}

fn expand_member_segments(base: &Path, segments: &[&str], out: &mut Vec<PathBuf>) {
    let Some((&first, rest)) = segments.split_first() else {
        if base.is_dir() && base.join("Cargo.toml").is_file() {
            out.push(base.to_path_buf());
        }
        return;
    };
    if !first.contains('*') {
        expand_member_segments(&base.join(first), rest, out);
        return;
    }
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        visit_glob_member_entry(entry, first, rest, out);
    }
}

fn resolve_workspace_members(project_path: &Path, table: &toml::Table) -> Vec<PathBuf> {
    let Some(ws) = table.get("workspace").and_then(toml::Value::as_table) else {
        return Vec::new();
    };
    let Some(members) = ws.get("members").and_then(toml::Value::as_array) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for entry in members.iter().filter_map(toml::Value::as_str) {
        let trimmed = entry.trim_start_matches("./").trim_end_matches('/');
        let segments: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
        expand_member_segments(project_path, &segments, &mut dirs);
    }
    dirs.retain(|p| !workspace_excludes(project_path, p, ws));
    dirs.sort();
    dirs.dedup();
    dirs
}

fn count_lockfile_packages(project_path: &Path) -> usize {
    let Ok(raw) = fs::read_to_string(project_path.join("Cargo.lock")) else {
        return 0;
    };
    raw.lines()
        .filter(|line| line.trim() == "[[package]]")
        .count()
}

fn meets_dwarf_hygiene_scope(project_path: &Path, table: &toml::Table) -> bool {
    if has_binary_target(project_path, table) {
        return true;
    }
    let members = resolve_workspace_members(project_path, table);
    if members.len() >= MIN_WORKSPACE_MEMBERS_FOR_DWARF_GATE {
        return true;
    }
    if members.iter().any(|m| {
        fs::read_to_string(m.join("Cargo.toml"))
            .ok()
            .and_then(|s| s.parse::<toml::Table>().ok())
            .is_some_and(|mt| has_binary_target(m, &mt))
    }) {
        return true;
    }
    count_lockfile_packages(project_path) >= MIN_LOCKFILE_PACKAGES_FOR_DWARF_GATE
}

/// CB-2130: Dev/Test DWARF Hygiene.
pub(crate) fn check_dev_ram_dwarf_hygiene(project_path: &Path) -> ComplianceCheck {
    let table = match load_root_cargo_manifest(project_path, CB2130_NAME) {
        ManifestLoad::Loaded { table, .. } => table,
        ManifestLoad::EarlyReturn(check) => return check,
    };
    if !meets_dwarf_hygiene_scope(project_path, &table) {
        return skip_check(
            CB2130_NAME,
            "Small library crate (<1 binary, <5 workspace members, <50 Cargo.lock packages)",
        );
    }
    let violations = collect_dwarf_violations(&table);
    if violations.is_empty() {
        pass_check(
            CB2130_NAME,
            "Dev/test profiles constrain DWARF emission for workspace and dependencies".into(),
        )
    } else {
        fail_check(
            CB2130_NAME,
            format!(
                "{}\n\nRemediation:\n{DWARF_REMEDIATION}",
                violations.join("; ")
            ),
        )
    }
}

fn collect_dwarf_violations(table: &toml::Table) -> Vec<String> {
    let mut violations = Vec::new();
    let dev_debug = profile_debug(table, "dev");
    let test_debug = profile_debug(table, "test");
    let dev_pkg_debug = wildcard_pkg_debug(table, "dev");
    let test_pkg_debug = wildcard_pkg_debug(table, "test");

    check_root_profile_debug("dev", dev_debug.as_ref(), true, &mut violations);
    check_root_profile_debug("test", test_debug.as_ref(), false, &mut violations);

    if matches!(dev_debug, Some(DebugSetting::LineTablesOnly))
        && dev_pkg_debug != Some(DebugSetting::Off)
    {
        violations.push(
            "[profile.dev] sets debug = \"line-tables-only\" without [profile.dev.package.\"*\"] \
             debug = 0 (dependencies will emit DWARF)"
                .into(),
        );
    }
    if matches!(test_debug, Some(DebugSetting::LineTablesOnly))
        && test_pkg_debug != Some(DebugSetting::Off)
        && dev_pkg_debug != Some(DebugSetting::Off)
    {
        violations.push(
            "[profile.test] sets debug = \"line-tables-only\" without \
             [profile.test.package.\"*\"] or [profile.dev.package.\"*\"] debug = 0"
                .into(),
        );
    }
    check_wildcard_pkg_override("dev", dev_pkg_debug.as_ref(), &mut violations);
    check_wildcard_pkg_override("test", test_pkg_debug.as_ref(), &mut violations);
    violations
}

fn format_bad_root_debug(profile: &str, setting: &DebugSetting) -> Option<String> {
    match setting {
        DebugSetting::Off | DebugSetting::LineTablesOnly => None,
        DebugSetting::Full => Some(format!(
            "[profile.{profile}] enables full DWARF (`debug = true | 2 | \"full\"`)"
        )),
        DebugSetting::Limited => Some(format!(
            "[profile.{profile}] sets `debug = 1 | \"limited\"`; use `0`, `false`, \"none\", or \"line-tables-only\""
        )),
        DebugSetting::Invalid(raw) => Some(format!(
            "[profile.{profile}] has unrecognized `debug` value `{raw}`"
        )),
    }
}

fn check_root_profile_debug(
    profile: &str,
    setting: Option<&DebugSetting>,
    required: bool,
    violations: &mut Vec<String>,
) {
    let Some(setting) = setting else {
        if required {
            violations.push(format!(
                "[profile.{profile}] omits `debug` (defaults to full DWARF `debug = 2`)"
            ));
        }
        return;
    };
    if let Some(msg) = format_bad_root_debug(profile, setting) {
        violations.push(msg);
    }
}

fn check_wildcard_pkg_override(
    profile: &str,
    setting: Option<&DebugSetting>,
    violations: &mut Vec<String>,
) {
    if let Some(s) = setting.filter(|s| **s != DebugSetting::Off) {
        violations.push(format!(
            "[profile.{profile}.package.\"*\"] sets non-zero `debug` ({s:?}); set `debug = 0`"
        ));
    }
}

/// CB-2131: Dev/Test Codegen & Opt-Level Hygiene.
pub(crate) fn check_dev_ram_codegen_hygiene(project_path: &Path) -> ComplianceCheck {
    let (raw, table) = match load_root_cargo_manifest(project_path, CB2131_NAME) {
        ManifestLoad::Loaded { raw, table } => (raw, table),
        ManifestLoad::EarlyReturn(check) => return check,
    };
    let violations = collect_codegen_violations(&raw, &table);
    if violations.is_empty() {
        pass_check(
            CB2131_NAME,
            "Dev/test profiles avoid pathological codegen-units, LTO, and blanket opt-level".into(),
        )
    } else {
        fail_check(
            CB2131_NAME,
            format!(
                "{}\n\nRemediation: remove `codegen-units = 1` / `>= 128`, set `incremental = false`, \
                 and scope `opt-level = 3` only to hot crates via `[profile.dev.package.<hot>]` \
                 (or document a `{CB2131_ALLOW_MARKER} <reason>` carve-out in that `[profile.*]` section).",
                violations.join("; ")
            ),
        )
    }
}

fn collect_codegen_violations(raw: &str, table: &toml::Table) -> Vec<String> {
    let mut violations = Vec::new();
    for profile in ["dev", "test"] {
        check_profile_codegen(raw, table, profile, &mut violations);
    }
    violations
}

fn check_profile_codegen(
    raw: &str,
    table: &toml::Table,
    profile: &str,
    violations: &mut Vec<String>,
) {
    if let Some(pt) = profile_table(table, profile) {
        check_profile_codegen_units(profile, pt, violations);
        check_profile_lto(profile, pt, violations);
        check_profile_opt_level(raw, pt, profile, violations);
    }
    check_wildcard_opt_level(raw, table, profile, violations);
}

fn check_profile_opt_level(
    raw: &str,
    pt: &toml::Table,
    profile: &str,
    violations: &mut Vec<String>,
) {
    let section = format!("profile.{profile}");
    if is_nonzero_opt_level(pt.get("opt-level")) && !section_has_cb2131_allow(raw, &section) {
        violations.push(format!(
            "[profile.{profile}] sets blanket `opt-level >= 1`; scope `opt-level = 3` \
             to hot crates via `[profile.{profile}.package.<crate>]`"
        ));
    }
}

fn check_wildcard_opt_level(
    raw: &str,
    table: &toml::Table,
    profile: &str,
    violations: &mut Vec<String>,
) {
    let wildcard_section = format!("profile.{profile}.package.*");
    let has_opt = profile_wildcard_pkg(table, profile)
        .is_some_and(|pkg| is_nonzero_opt_level(pkg.get("opt-level")));
    if has_opt && !section_has_cb2131_allow(raw, &wildcard_section) {
        violations.push(format!(
            "[profile.{profile}.package.\"*\"] sets blanket `opt-level >= 1` across \
             all dependencies; scope `opt-level = 3` to hot crates only"
        ));
    }
}

fn check_profile_codegen_units(profile: &str, pt: &toml::Table, violations: &mut Vec<String>) {
    let Some(cgu) = pt.get("codegen-units").and_then(toml::Value::as_integer) else {
        return;
    };
    if cgu == 1 {
        violations.push(format!(
            "[profile.{profile}] sets `codegen-units = 1` (forces a single monolithic LLVM module in RAM)"
        ));
    } else if cgu >= MAX_SAFE_DEV_CODEGEN_UNITS {
        violations.push(format!(
            "[profile.{profile}] sets `codegen-units = {cgu}` (>= {MAX_SAFE_DEV_CODEGEN_UNITS}, \
             multiplying concurrent LLVM IR RAM)"
        ));
    }
}

fn check_profile_lto(profile: &str, pt: &toml::Table, violations: &mut Vec<String>) {
    let Some(lto) = pt.get("lto") else {
        return;
    };
    let enabled = lto.as_bool() == Some(true)
        || lto
            .as_str()
            .is_some_and(|s| matches!(s, "thin" | "fat" | "true"));
    if enabled {
        violations.push(format!(
            "[profile.{profile}] enables LTO (`lto = {lto}`), which spikes dev/test link RAM"
        ));
    }
}

fn is_nonzero_opt_level(val: Option<&toml::Value>) -> bool {
    let Some(v) = val else {
        return false;
    };
    if let Some(n) = v.as_integer() {
        return n >= 1;
    }
    v.as_str()
        .is_some_and(|s| matches!(s, "1" | "2" | "3" | "s" | "z"))
}

fn parse_toml_section_header(trimmed: &str) -> Option<String> {
    if !trimmed.starts_with('[') || trimmed.starts_with("[[") {
        return None;
    }
    let end = trimmed.find(']')?;
    let normalized: String = trimmed[1..end]
        .chars()
        .filter(|&c| !c.is_whitespace() && c != '"' && c != '\'')
        .collect();
    Some(normalized)
}

struct SectionAllowState {
    in_target: bool,
    pending_allow: bool,
}

impl SectionAllowState {
    fn apply_header(&mut self, header: &str, target: &str, has_marker: bool) -> bool {
        self.in_target = header == target;
        let allowed = self.in_target && (self.pending_allow || has_marker);
        self.pending_allow = false;
        allowed
    }

    fn step(&mut self, trimmed: &str, target: &str) -> bool {
        let has_marker = trimmed.contains(CB2131_ALLOW_MARKER);
        if let Some(header) = parse_toml_section_header(trimmed) {
            return self.apply_header(&header, target, has_marker);
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            self.pending_allow = self.pending_allow || has_marker;
            return false;
        }
        let allowed = self.in_target && (self.pending_allow || has_marker);
        self.pending_allow = false;
        allowed
    }
}

fn section_has_cb2131_allow(raw: &str, target_section: &str) -> bool {
    let mut state = SectionAllowState {
        in_target: false,
        pending_allow: false,
    };
    raw.lines()
        .any(|line| state.step(line.trim(), target_section))
}

include!("check_dev_ram_ci_parity.rs");

include!("check_dev_ram_fixture_ast.rs");

include!("check_dev_ram_fixture_scan.rs");

include!("check_dev_ram_hygiene_tests.rs");
