#![cfg_attr(coverage_nightly, coverage(off))]
//! Default-build compile-time & resource defect compliance checks (`CB-2134..CB-2138`).
//!
//! Tracking issue: `paiml/paiml-mcp-agent-toolkit#2172`.
//!
//! - `CB-2134`: Virtual Workspace Missing `default-members`
//! - `CB-2135`: Unconditional Heavy Dep / Test-Lib in Default Build
//! - `CB-2136`: Duplicate Proc-Macro / Build-Dependency Major Versions
//! - `CB-2137`: Production Crate Monolith & Dev `-O3` on Huge Workspace Crate
//! - `CB-2138`: Redundant Multi-Crate `build.rs` Contract / Glob Scans

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const CB2134_NAME: &str = "CB-2134: Virtual Workspace Missing default-members";
const CB2135_NAME: &str = "CB-2135: Unconditional Heavy Dep / Test-Lib in Default Build";
const CB2136_NAME: &str = "CB-2136: Duplicate Proc-Macro / Build-Dependency Major Versions";
const CB2137_NAME: &str = "CB-2137: Production Crate Monolith & Dev -O3";
const CB2138_NAME: &str = "CB-2138: Redundant Multi-Crate build.rs Contract Scans";

const CB2135_ALLOW_MARKER: &str = "# cb-2135-allow:";
const MIN_VIRTUAL_MEMBERS: usize = 10;
const MIN_VIRTUAL_BINS: usize = 2;
const MONOLITH_LOC_LIMIT: usize = 150_000;
const DEV_O3_LOC_LIMIT: usize = 50_000;

const HEAVY_UNCONDITIONAL_DEPS: &[&str] = &[
    "wgpu",
    "naga",
    "opentelemetry-otlp",
    "tonic",
    "chromiumoxide",
];

const HEAVY_DEFAULT_FEATURES: &[&str] = &["gpu", "otlp"];

const WORKSPACE_MACRO_CRATES: &[&str] = &["aprender-contracts-macros", "provable-contracts-macros"];

const UPSTREAM_MACRO_CRATES: &[&str] = &["syn"];

fn read_toml(path: &Path) -> Option<(String, toml::Value)> {
    let raw = fs::read_to_string(path).ok()?;
    let val = toml::from_str::<toml::Value>(&raw).ok()?;
    Some((raw, val))
}

fn expand_member_pattern(root: &Path, pattern: &str) -> Vec<PathBuf> {
    if let Some(prefix) = pattern.strip_suffix("/*") {
        let dir = root.join(prefix);
        let Ok(entries) = fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut out: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("Cargo.toml").is_file())
            .collect();
        out.sort();
        return out;
    }
    let dir = root.join(pattern);
    if dir.join("Cargo.toml").is_file() {
        vec![dir]
    } else {
        Vec::new()
    }
}

fn workspace_member_dirs(root: &Path, root_toml: &toml::Value) -> Vec<PathBuf> {
    let Some(members) = root_toml
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(toml::Value::as_array)
    else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for m in members {
        if let Some(pat) = m.as_str() {
            dirs.extend(expand_member_pattern(root, pat));
        }
    }
    dirs
}

fn manifest_paths(root: &Path, root_toml: &toml::Value) -> Vec<PathBuf> {
    let mut out = vec![root.join("Cargo.toml")];
    for dir in workspace_member_dirs(root, root_toml) {
        let p = dir.join("Cargo.toml");
        if p != out[0] {
            out.push(p);
        }
    }
    out
}

fn count_bins_in_manifest(dir: &Path, val: &toml::Value) -> usize {
    let explicit = val
        .get("bin")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    if explicit > 0 {
        return explicit;
    }
    usize::from(dir.join("src/main.rs").is_file())
}

/// CB-2134: Virtual Workspace Missing `default-members`.
pub(crate) fn check_virtual_workspace_default_members(project_path: &Path) -> ComplianceCheck {
    let root_manifest = project_path.join("Cargo.toml");
    let Some((_, root_toml)) = read_toml(&root_manifest) else {
        return skip_check(CB2134_NAME, "No root Cargo.toml");
    };
    let Some(ws) = root_toml.get("workspace") else {
        return skip_check(CB2134_NAME, "Not a Cargo workspace");
    };
    if root_toml.get("package").is_some() {
        return pass_check(
            CB2134_NAME,
            "Root manifest has [package] (not a virtual workspace)",
        );
    }
    if ws.get("default-members").is_some() {
        return pass_check(
            CB2134_NAME,
            "Virtual workspace declares workspace.default-members",
        );
    }
    let members = workspace_member_dirs(project_path, &root_toml);
    let total_bins: usize = members
        .iter()
        .filter_map(|d| {
            read_toml(&d.join("Cargo.toml")).map(|(_, v)| count_bins_in_manifest(d, &v))
        })
        .sum();
    if members.len() >= MIN_VIRTUAL_MEMBERS && total_bins >= MIN_VIRTUAL_BINS {
        return ComplianceCheck {
            name: CB2134_NAME.into(),
            status: CheckStatus::Warn,
            message: format!(
                "Virtual workspace has {} members and {} [[bin]] targets without workspace.default-members",
                members.len(),
                total_bins
            ),
            severity: Severity::Warning,
        };
    }
    pass_check(
        CB2134_NAME,
        &format!(
            "Virtual workspace ({} members, {} bins) below threshold ({MIN_VIRTUAL_MEMBERS}/{MIN_VIRTUAL_BINS})",
            members.len(),
            total_bins
        ),
    )
}

/// Lexer state carried from one line of a manifest to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TomlState {
    Normal,
    BasicMulti,
    LiteralMulti,
}

/// What the normal state found on a line: a comment start, or a multi-line string opener.
enum Event {
    Comment(usize),
    Open(TomlState, usize),
}

/// Scans a line that starts outside any multi-line string. `skip_single_line` steps over
/// single-line strings, so a `#` inside one is not a comment.
fn scan_normal(bytes: &[u8]) -> Option<Event> {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"\"\"\"") {
            return Some(Event::Open(TomlState::BasicMulti, i + 3));
        }
        if bytes[i..].starts_with(b"'''") {
            return Some(Event::Open(TomlState::LiteralMulti, i + 3));
        }
        match bytes[i] {
            b'#' => return Some(Event::Comment(i)),
            b'"' => i = skip_single_line(bytes, i, b'"', true),
            b'\'' => i = skip_single_line(bytes, i, b'\'', false),
            _ => i += 1,
        }
    }
    None
}

/// Index just past the single-line string that opens at `open`, or the line length if
/// it does not close on this line.
fn skip_single_line(bytes: &[u8], open: usize, quote: u8, escapes: bool) -> usize {
    let mut i = open + 1;
    while i < bytes.len() {
        if escapes && bytes[i] == b'\\' {
            i += 2;
        } else if bytes[i] == quote {
            return i + 1;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

/// Index just past the `"""` that closes a basic multi-line string. A backslash escapes
/// the byte after it, so `\"""` does not close.
fn scan_basic_multi(bytes: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
        } else if bytes[i..].starts_with(b"\"\"\"") {
            return Some(i + 3);
        } else {
            i += 1;
        }
    }
    None
}

/// Index just past the `'''` that closes a literal multi-line string. No escapes.
fn scan_literal_multi(bytes: &[u8]) -> Option<usize> {
    bytes.windows(3).position(|w| w == b"'''").map(|at| at + 3)
}

/// Scans one line that starts in `state`. Returns the byte offset of the first real
/// `#` comment on the line (if any) and the state at the end of the line.
fn scan_line(line: &str, mut state: TomlState) -> (Option<usize>, TomlState) {
    let bytes = line.as_bytes();
    let mut base = 0;
    loop {
        let rest = &bytes[base..];
        match state {
            TomlState::Normal => match scan_normal(rest) {
                None => return (None, TomlState::Normal),
                Some(Event::Comment(at)) => return (Some(base + at), TomlState::Normal),
                Some(Event::Open(next, after)) => {
                    state = next;
                    base += after;
                }
            },
            TomlState::BasicMulti | TomlState::LiteralMulti => {
                let close = match state {
                    TomlState::LiteralMulti => scan_literal_multi(rest),
                    _ => scan_basic_multi(rest),
                };
                match close {
                    None => return (None, state),
                    Some(after) => {
                        state = TomlState::Normal;
                        base += after;
                    }
                }
            }
        }
    }
}

/// The names a marker payload exempts. The payload is `name[, name...]`, optionally
/// followed by ` -- ` and a free-text reason; names are read only from before the
/// separator. Every comma-separated item must be exactly one name token, otherwise
/// the marker is malformed and exempts nothing.
fn leading_names(payload: &str) -> Vec<&str> {
    let names_part = payload
        .split_once(" -- ")
        .map_or(payload, |(names, _)| names);
    let mut names = Vec::new();
    for item in names_part.split(',') {
        let item = item.trim();
        let is_name = !item.is_empty()
            && item
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !is_name {
            return Vec::new();
        }
        names.push(item);
    }
    names
}

/// True when a real TOML comment in `raw` starts with the `# cb-2135-allow:` marker
/// and its leading name list names `name`. Markers inside string values, including
/// multi-line strings that span lines, are ignored.
fn marker_names(raw: &str, name: &str) -> bool {
    let mut state = TomlState::Normal;
    raw.lines().any(|line| {
        let (comment, next) = scan_line(line, state);
        state = next;
        comment
            .and_then(|at| line[at..].strip_prefix(CB2135_ALLOW_MARKER))
            .is_some_and(|payload| leading_names(payload).contains(&name))
    })
}

fn line_allows_dep(raw: &str, dep_name: &str) -> bool {
    marker_names(raw, dep_name)
}

fn is_optional_dep(spec: &toml::Value) -> bool {
    spec.get("optional")
        .and_then(toml::Value::as_bool)
        .unwrap_or(false)
}

fn dep_enables_heavy_feature(spec: &toml::Value) -> Option<&'static str> {
    let feats = spec.get("features").and_then(toml::Value::as_array)?;
    for f in feats.iter().filter_map(toml::Value::as_str) {
        if let Some(&hit) = HEAVY_DEFAULT_FEATURES.iter().find(|&&h| h == f) {
            return Some(hit);
        }
    }
    None
}

fn default_feature_pulls_heavy(val: &toml::Value, raw: &str) -> Vec<String> {
    let Some(defaults) = val
        .get("features")
        .and_then(|f| f.get("default"))
        .and_then(toml::Value::as_array)
    else {
        return Vec::new();
    };
    defaults
        .iter()
        .filter_map(toml::Value::as_str)
        .filter(|f| HEAVY_DEFAULT_FEATURES.contains(f) && !marker_names(raw, f))
        .map(|f| format!("default feature `{f}`"))
        .collect()
}

fn classify_heavy_dep(rel: &str, name: &str, spec: &toml::Value) -> Option<String> {
    if HEAVY_UNCONDITIONAL_DEPS.contains(&name) {
        return Some(format!("{rel}: unconditional heavy dep `{name}`"));
    }
    if name.ends_with("-test-lib") || name.ends_with("-test-harness") {
        return Some(format!("{rel}: test-lib `{name}` in [dependencies]"));
    }
    dep_enables_heavy_feature(spec)
        .map(|feat| format!("{rel}: `{name}` enables heavy feature `{feat}`"))
}

fn scan_manifest_heavy_deps(path: &Path, raw: &str, val: &toml::Value) -> Vec<String> {
    let mut findings = Vec::new();
    let rel = path.display().to_string();
    if let Some(deps) = val.get("dependencies").and_then(toml::Value::as_table) {
        for (name, spec) in deps {
            if !is_optional_dep(spec) && !line_allows_dep(raw, name) {
                findings.extend(classify_heavy_dep(&rel, name, spec));
            }
        }
    }
    findings.extend(
        default_feature_pulls_heavy(val, raw)
            .into_iter()
            .map(|hit| format!("{rel}: {hit}")),
    );
    findings
}

/// CB-2135: Unconditional Heavy Dep / Test-Lib in Default Build.
pub(crate) fn check_unconditional_heavy_deps(project_path: &Path) -> ComplianceCheck {
    let root_manifest = project_path.join("Cargo.toml");
    let Some((_, root_toml)) = read_toml(&root_manifest) else {
        return skip_check(CB2135_NAME, "No root Cargo.toml");
    };
    let mut findings = Vec::new();
    for path in manifest_paths(project_path, &root_toml) {
        if let Some((raw, val)) = read_toml(&path) {
            findings.extend(scan_manifest_heavy_deps(&path, &raw, &val));
        }
    }
    if findings.is_empty() {
        return pass_check(
            CB2135_NAME,
            "No unconditional heavy deps or test-libs in [dependencies]",
        );
    }
    ComplianceCheck {
        name: CB2135_NAME.into(),
        status: CheckStatus::Fail,
        message: format!(
            "{} default-build heavy-dep defect(s): {}",
            findings.len(),
            findings.join("; ")
        ),
        severity: Severity::Error,
    }
}

fn major_version(ver: &str) -> String {
    let mut parts = ver.split('.');
    let major = parts.next().unwrap_or("0");
    if major == "0" {
        let minor = parts.next().unwrap_or("0");
        format!("0.{minor}")
    } else {
        major.to_string()
    }
}

fn collect_lockfile_majors(lock_toml: &toml::Value) -> BTreeMap<String, BTreeSet<String>> {
    let mut versions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Some(pkgs) = lock_toml.get("package").and_then(toml::Value::as_array) else {
        return versions;
    };
    for pkg in pkgs {
        let Some(name) = pkg.get("name").and_then(toml::Value::as_str) else {
            continue;
        };
        let Some(ver) = pkg.get("version").and_then(toml::Value::as_str) else {
            continue;
        };
        if WORKSPACE_MACRO_CRATES.contains(&name) || UPSTREAM_MACRO_CRATES.contains(&name) {
            versions
                .entry(name.to_string())
                .or_default()
                .insert(major_version(ver));
        }
    }
    versions
}

/// CB-2136: Duplicate Proc-Macro / Build-Dependency Major Versions.
///
/// Fails on duplicate workspace-controlled `*-contracts-macros` major versions,
/// and warns on duplicate upstream `syn` major versions (transitive ecosystem
/// splits are advisory so repos like `pmat` stay green).
pub(crate) fn check_duplicate_proc_macro_versions(project_path: &Path) -> ComplianceCheck {
    let lock_path = project_path.join("Cargo.lock");
    let Some((_, lock_toml)) = read_toml(&lock_path) else {
        return skip_check(CB2136_NAME, "No Cargo.lock");
    };
    let versions = collect_lockfile_majors(&lock_toml);
    let mut ws_dups = Vec::new();
    let mut upstream_dups = Vec::new();
    for (name, majors) in &versions {
        if majors.len() <= 1 {
            continue;
        }
        let desc = format!(
            "{name} ({})",
            majors.iter().cloned().collect::<Vec<_>>().join(", ")
        );
        if WORKSPACE_MACRO_CRATES.contains(&name.as_str()) {
            ws_dups.push(desc);
        } else {
            upstream_dups.push(desc);
        }
    }
    if !ws_dups.is_empty() {
        return ComplianceCheck {
            name: CB2136_NAME.into(),
            status: CheckStatus::Fail,
            message: format!(
                "Duplicate workspace proc-macro majors: {}",
                ws_dups.join("; ")
            ),
            severity: Severity::Error,
        };
    }
    if !upstream_dups.is_empty() {
        return ComplianceCheck {
            name: CB2136_NAME.into(),
            status: CheckStatus::Warn,
            message: format!(
                "Duplicate upstream proc-macro majors: {}",
                upstream_dups.join("; ")
            ),
            severity: Severity::Warning,
        };
    }
    pass_check(
        CB2136_NAME,
        "No duplicate proc-macro major versions in Cargo.lock",
    )
}

fn is_test_named_rs(path: &Path) -> bool {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    stem.ends_with("_tests")
        || stem.ends_with("_test")
        || stem.contains("_tests_")
        || stem.starts_with("tests_")
        || stem == "tests"
}

fn count_prod_loc_in_dir(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0usize;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += count_prod_loc_in_dir(&p);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") && !is_test_named_rs(&p) {
            if let Ok(content) = fs::read_to_string(&p) {
                total += content.lines().count();
            }
        }
    }
    total
}

fn dev_o3_packages(root_toml: &toml::Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(pkgs) = root_toml
        .get("profile")
        .and_then(|p| p.get("dev"))
        .and_then(|d| d.get("package"))
        .and_then(toml::Value::as_table)
    else {
        return out;
    };
    for (name, cfg) in pkgs {
        if cfg.get("opt-level").and_then(toml::Value::as_integer) == Some(3) {
            out.insert(name.clone());
        }
    }
    out
}

fn inspect_member_monolith(dir: &Path, o3_pkgs: &BTreeSet<String>) -> Vec<String> {
    let Some((_, val)) = read_toml(&dir.join("Cargo.toml")) else {
        return Vec::new();
    };
    let pkg_name = val
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(toml::Value::as_str)
        .unwrap_or("unknown");
    let loc = count_prod_loc_in_dir(&dir.join("src"));
    let mut out = Vec::new();
    if loc > MONOLITH_LOC_LIMIT {
        out.push(format!(
            "{pkg_name} has {loc} prod LOC (> {MONOLITH_LOC_LIMIT})"
        ));
    }
    if o3_pkgs.contains(pkg_name) && loc > DEV_O3_LOC_LIMIT {
        out.push(format!(
            "{pkg_name} has [profile.dev.package.{pkg_name}] opt-level = 3 with {loc} prod LOC"
        ));
    }
    out
}

/// CB-2137: Production Crate Monolith & Dev `-O3` on Huge Workspace Crate.
pub(crate) fn check_crate_monolith_and_dev_o3(project_path: &Path) -> ComplianceCheck {
    let root_manifest = project_path.join("Cargo.toml");
    let Some((_, root_toml)) = read_toml(&root_manifest) else {
        return skip_check(CB2137_NAME, "No root Cargo.toml");
    };
    let o3_pkgs = dev_o3_packages(&root_toml);
    let mut dirs = workspace_member_dirs(project_path, &root_toml);
    if dirs.is_empty() {
        return skip_check(
            CB2137_NAME,
            "Single-crate project (workspace monolith check skipped)",
        );
    }
    dirs.sort();
    let warnings: Vec<String> = dirs
        .iter()
        .flat_map(|dir| inspect_member_monolith(dir, &o3_pkgs))
        .collect();
    if warnings.is_empty() {
        return pass_check(
            CB2137_NAME,
            "All workspace crates within prod LOC and dev opt-level bounds",
        );
    }
    ComplianceCheck {
        name: CB2137_NAME.into(),
        status: CheckStatus::Warn,
        message: warnings.join("; "),
        severity: Severity::Warning,
    }
}

fn build_rs_scans_contracts(build_rs: &Path) -> bool {
    let Ok(content) = fs::read_to_string(build_rs) else {
        return false;
    };
    content.contains("contracts/")
        || content.contains("contract-build")
        || content.contains("provable_contracts")
        || content.contains("provable-contracts")
}

/// CB-2138: Redundant Multi-Crate `build.rs` Contract / Glob Scans.
pub(crate) fn check_redundant_build_rs_contract_scans(project_path: &Path) -> ComplianceCheck {
    let root_manifest = project_path.join("Cargo.toml");
    let Some((_, root_toml)) = read_toml(&root_manifest) else {
        return skip_check(CB2138_NAME, "No root Cargo.toml");
    };
    let members = workspace_member_dirs(project_path, &root_toml);
    if members.len() < 2 {
        return skip_check(CB2138_NAME, "Requires multi-crate workspace");
    }
    let scanners: Vec<String> = members
        .iter()
        .filter(|d| build_rs_scans_contracts(&d.join("build.rs")))
        .filter_map(|d| d.file_name().and_then(|n| n.to_str()).map(String::from))
        .collect();
    if scanners.len() >= 2 {
        return ComplianceCheck {
            name: CB2138_NAME.into(),
            status: CheckStatus::Warn,
            message: format!(
                "{} workspace crates run contract-scanning build.rs: {}",
                scanners.len(),
                scanners.join(", ")
            ),
            severity: Severity::Warning,
        };
    }
    pass_check(
        CB2138_NAME,
        "No redundant multi-crate build.rs contract scans",
    )
}

fn pass_check(name: &str, msg: &str) -> ComplianceCheck {
    ComplianceCheck {
        name: name.into(),
        status: CheckStatus::Pass,
        message: msg.into(),
        severity: Severity::Info,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_file(root: &Path, rel: &str, content: &str) {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(p, content).expect("write fixture file");
    }

    #[test]
    fn cb2134_warns_on_virtual_workspace_without_default_members_and_passes_with_it() {
        let dir = TempDir::new().expect("tempdir");
        let members: Vec<String> = (0..10).map(|i| format!("\"crates/c{i}\"")).collect();
        write_file(
            dir.path(),
            "Cargo.toml",
            &format!("[workspace]\nmembers = [{}]\n", members.join(", ")),
        );
        for i in 0..10 {
            let bin = if i < 2 {
                "\n[[bin]]\nname = \"b\"\npath = \"src/main.rs\"\n"
            } else {
                ""
            };
            write_file(
                dir.path(),
                &format!("crates/c{i}/Cargo.toml"),
                &format!("[package]\nname = \"c{i}\"\nversion = \"0.1.0\"\n{bin}"),
            );
        }
        let res = check_virtual_workspace_default_members(dir.path());
        assert_eq!(res.status, CheckStatus::Warn, "{}", res.message);

        write_file(
            dir.path(),
            "Cargo.toml",
            &format!(
                "[workspace]\nmembers = [{}]\ndefault-members = [\"crates/c0\"]\n",
                members.join(", ")
            ),
        );
        let pass = check_virtual_workspace_default_members(dir.path());
        assert_eq!(pass.status, CheckStatus::Pass, "{}", pass.message);
    }

    #[test]
    fn cb2135_flags_unconditional_heavy_dep_and_respects_allow_comment() {
        let dir = TempDir::new().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\naprender-test-lib = \"0.1\"\n",
        );
        let fail = check_unconditional_heavy_deps(dir.path());
        assert_eq!(fail.status, CheckStatus::Fail, "{}", fail.message);

        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = { version = \"24\", optional = true }\n# cb-2135-allow: tonic -- intentional GPU server\ntonic = \"0.12\"\n",
        );
        let pass = check_unconditional_heavy_deps(dir.path());
        assert_eq!(pass.status, CheckStatus::Pass, "{}", pass.message);
    }

    #[test]
    fn cb2135_allow_marker_exempts_only_the_dep_it_names() {
        let dir = TempDir::new().expect("tempdir");
        // The marker names tonic; wgpu in the same manifest must still Fail.
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\n# cb-2135-allow: tonic -- intentional\ntonic = \"0.12\"\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("`wgpu`"), "{}", res.message);
        assert!(!res.message.contains("`tonic`"), "{}", res.message);
    }

    #[test]
    fn cb2135_same_line_marker_exempts_only_the_named_dep() {
        let dir = TempDir::new().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\ntonic = \"0.12\" # cb-2135-allow: tonic\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("`wgpu`"), "{}", res.message);
        assert!(!res.message.contains("`tonic`"), "{}", res.message);
    }

    #[test]
    fn cb2135_default_feature_check_is_exempted_only_by_a_marker_naming_it() {
        let dir = TempDir::new().expect("tempdir");
        // A marker elsewhere in the file that names a different dep must not
        // switch off the default-feature check.
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[features]\ndefault = [\"gpu\"]\n[dependencies]\n# cb-2135-allow: tonic -- intentional\ntonic = \"0.12\"\n",
        );
        let fail = check_unconditional_heavy_deps(dir.path());
        assert_eq!(fail.status, CheckStatus::Fail, "{}", fail.message);
        assert!(
            fail.message.contains("default feature `gpu`"),
            "{}",
            fail.message
        );

        // A marker that names the feature exempts it.
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[features]\ndefault = [\"gpu\"]\n[dependencies]\n# cb-2135-allow: gpu, tonic -- intentional\ntonic = \"0.12\"\n",
        );
        let pass = check_unconditional_heavy_deps(dir.path());
        assert_eq!(pass.status, CheckStatus::Pass, "{}", pass.message);
    }

    #[test]
    fn cb2135_words_after_the_name_list_exempt_nothing() {
        let dir = TempDir::new().expect("tempdir");
        // `wgpu` appears only in the reason text after the leading name list.
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\n# cb-2135-allow: tonic -- wgpu is only used in tests\nwgpu = \"24\"\ntonic = \"0.12\"\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("`wgpu`"), "{}", res.message);
        assert!(!res.message.contains("`tonic`"), "{}", res.message);

        // A comma-separated leading list exempts every name in it.
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\n# cb-2135-allow: tonic, wgpu\nwgpu = \"24\"\ntonic = \"0.12\"\n",
        );
        let pass = check_unconditional_heavy_deps(dir.path());
        assert_eq!(pass.status, CheckStatus::Pass, "{}", pass.message);
    }

    #[test]
    fn cb2135_reason_without_separator_makes_the_marker_malformed() {
        let dir = TempDir::new().expect("tempdir");
        // Without ` -- `, every comma-separated item must be one name. `wgpu is
        // only used in tests` is not one name, so the marker exempts nothing and
        // wgpu must still be reported.
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\n# cb-2135-allow: tonic, wgpu is only used in tests\nwgpu = \"24\"\ntonic = \"0.12\"\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("`wgpu`"), "{}", res.message);
        assert!(res.message.contains("`tonic`"), "{}", res.message);
    }

    #[test]
    fn cb2135_marker_inside_a_toml_string_is_not_a_comment() {
        let dir = TempDir::new().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"# cb-2135-allow: wgpu\"\n[dependencies]\nwgpu = \"24\"\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("`wgpu`"), "{}", res.message);
    }

    #[test]
    fn cb2135_marker_inside_a_multiline_basic_string_is_not_a_comment() {
        let dir = TempDir::new().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"\"\"\n# cb-2135-allow: wgpu\n\"\"\"\n[dependencies]\nwgpu = \"24\"\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("`wgpu`"), "{}", res.message);
    }

    #[test]
    fn cb2135_marker_inside_a_multiline_literal_string_is_not_a_comment() {
        let dir = TempDir::new().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = '''\n# cb-2135-allow: wgpu\n'''\n[dependencies]\nwgpu = \"24\"\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("`wgpu`"), "{}", res.message);
    }

    #[test]
    fn cb2135_comment_after_a_multiline_string_close_exempts_the_named_dep() {
        let dir = TempDir::new().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"\"\"\nsome text\n\"\"\" # cb-2135-allow: wgpu\n[dependencies]\nwgpu = \"24\"\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
    }

    #[test]
    fn cb2135_escaped_quotes_do_not_close_a_basic_multiline_string() {
        let dir = TempDir::new().expect("tempdir");
        // `\"""` is an escaped quote, so the string is still open on the marker line.
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"\"\"\nx \\\"\"\" y\n# cb-2135-allow: wgpu\n\"\"\"\n[dependencies]\nwgpu = \"24\"\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("`wgpu`"), "{}", res.message);
    }

    #[test]
    fn cb2135_single_line_string_leaves_no_state_behind() {
        let dir = TempDir::new().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"\"\"one line\"\"\"\n# cb-2135-allow: wgpu\n[dependencies]\nwgpu = \"24\"\n",
        );
        let res = check_unconditional_heavy_deps(dir.path());
        assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
    }

    #[test]
    fn cb2136_fails_on_duplicate_workspace_macro_and_warns_on_syn() {
        let dir = TempDir::new().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.lock",
            "[[package]]\nname = \"syn\"\nversion = \"1.0.109\"\n[[package]]\nname = \"syn\"\nversion = \"2.0.118\"\n",
        );
        let warn = check_duplicate_proc_macro_versions(dir.path());
        assert_eq!(warn.status, CheckStatus::Warn, "{}", warn.message);

        write_file(
            dir.path(),
            "Cargo.lock",
            "[[package]]\nname = \"aprender-contracts-macros\"\nversion = \"0.64.0\"\n[[package]]\nname = \"aprender-contracts-macros\"\nversion = \"0.75.4\"\n",
        );
        let fail = check_duplicate_proc_macro_versions(dir.path());
        assert_eq!(fail.status, CheckStatus::Fail, "{}", fail.message);
    }

    #[test]
    fn cb2138_warns_when_multiple_workspace_crates_scan_contracts() {
        let dir = TempDir::new().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/a\", \"crates/b\"]\n",
        );
        for c in ["a", "b"] {
            write_file(
                dir.path(),
                &format!("crates/{c}/Cargo.toml"),
                &format!("[package]\nname = \"{c}\"\nversion = \"0.1.0\"\n"),
            );
            write_file(
                dir.path(),
                &format!("crates/{c}/build.rs"),
                "fn main() { let _ = \"contracts/foo.yaml\"; }\n",
            );
        }
        let warn = check_redundant_build_rs_contract_scans(dir.path());
        assert_eq!(warn.status, CheckStatus::Warn, "{}", warn.message);
    }

    #[test]
    fn self_check_pmat_has_zero_failures_across_cb2134_to_cb2138() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        for check in [
            check_virtual_workspace_default_members(repo),
            check_unconditional_heavy_deps(repo),
            check_duplicate_proc_macro_versions(repo),
            check_crate_monolith_and_dev_o3(repo),
            check_redundant_build_rs_contract_scans(repo),
        ] {
            assert_ne!(
                check.status,
                CheckStatus::Fail,
                "{} failed on pmat itself: {}",
                check.name,
                check.message
            );
        }
    }
}
