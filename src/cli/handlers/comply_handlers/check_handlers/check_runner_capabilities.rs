#![cfg_attr(coverage_nightly, coverage(off))]
//! Capability-only self-hosted runner label check (`CB-2163`).
use super::types::{skip_check, CheckStatus as S, ComplianceCheck, Severity as V};
use crate::utils::yaml::from_str as yml;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
const NAME: &str = "CB-2163: Capability-Only Self-Hosted Runner Labels";
const ALLOWED: &str = "self-hosted linux macos windows x64 arm64 ci release gpu docker";
const HOSTED: &str = "ubuntu-latest ubuntu-24.04 ubuntu-24.04-arm ubuntu-22.04 ubuntu-22.04-arm ubuntu-20.04 windows-latest windows-2025 windows-2022 windows-2019 windows-11-arm macos-latest macos-15 macos-15-intel macos-14 macos-14-large macos-13 macos-13-large";
fn expr(s: &str) -> Option<&str> {
    let t = s.trim().strip_prefix("${{")?.strip_suffix("}}")?.trim();
    (!t.contains("}}")).then_some(t)
}
fn check_label_list(loc: &str, labels: &[String], h: &mut Vec<String>) {
    let has = |l: &str, s: &str| l.split(' ').any(|x| x.eq_ignore_ascii_case(s));
    if labels.is_empty() {
        return h.push(format!("{loc} has empty runs-on"));
    }
    if !labels.iter().all(|l| has(HOSTED, l)) {
        for l in labels.iter().filter(|l| !has(ALLOWED, l)) {
            h.push(format!("{loc} uses non-capability label '{l}'"));
        }
    }
}
fn check_val_labels(loc: &str, v: &Value, h: &mut Vec<String>) {
    match v {
        Value::String(s) => check_label_list(loc, std::slice::from_ref(s), h),
        Value::Array(a) if a.iter().all(Value::is_string) => {
            let ls: Vec<String> = a.iter().filter_map(Value::as_str).map(Into::into).collect();
            check_label_list(loc, &ls, h);
        }
        _ => h.push(format!("{loc} uses unsupported runs-on entry")),
    }
}
fn parse_from_json_branch(b: &str) -> Option<Vec<String>> {
    let (pfx, rest) = b.rsplit_once("fromJSON(")?;
    if !(pfx.trim().is_empty() || pfx.trim_end().ends_with("&&")) {
        return None;
    }
    let a = rest.strip_suffix(')')?.trim();
    let q = a.chars().next().filter(|&c| c == '\'' || c == '"')?;
    serde_json::from_str(a.strip_prefix(q)?.strip_suffix(q)?).ok()
}
fn check_from_json(loc: &str, s: &str, hits: &mut Vec<String>) {
    let Some(inner) = expr(s) else {
        return hits.push(format!("{loc} has literal text around fromJSON"));
    };
    for b in inner.split("||").map(str::trim) {
        match parse_from_json_branch(b) {
            Some(arr) => check_label_list(loc, &arr, hits),
            None => hits.push(format!("{loc} uses non-literal/non-array fromJSON")),
        }
    }
}
fn val_arr(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}
fn check_matrix(loc: &str, k: &str, m: &Value, h: &mut Vec<String>) {
    for key in ["include", k] {
        if m.get(key).is_some_and(|v| !v.is_array()) {
            h.push(format!("{loc} uses non-array matrix.{key}"));
        }
    }
    let inc = val_arr(m.get("include")).iter().filter_map(|e| e.get(k));
    let vs: Vec<&Value> = val_arr(m.get(k)).iter().chain(inc).collect();
    if vs.is_empty() {
        h.push(format!("{loc} uses empty or unresolved matrix.{k}"));
    }
    vs.into_iter().for_each(|v| check_val_labels(loc, v, h));
}
fn check_runs_on_str(loc: &str, s: &String, m0: Option<&Value>, h: &mut Vec<String>) {
    if s.contains("fromJSON(") {
        check_from_json(loc, s, h);
    } else if !s.contains("${{") {
        check_label_list(loc, std::slice::from_ref(s), h);
    } else if let (Some(k), Some(m)) = (expr(s).and_then(|t| t.strip_prefix("matrix.")), m0) {
        check_matrix(loc, k, m, h);
    } else {
        h.push(format!("{loc} uses dynamic expression in runs-on"));
    }
}
fn check_runs_on_obj(loc: &str, m: &Map<String, Value>, h: &mut Vec<String>) {
    if m.contains_key("group") {
        h.push(format!("{loc} pins runner group in runs-on"));
    }
    match m.get("labels") {
        Some(l) => check_val_labels(loc, l, h),
        None => h.push(format!("{loc} runs-on object missing labels")),
    }
}
fn check_runs_on(loc: &str, v: &Value, mat: Option<&Value>, h: &mut Vec<String>) {
    match v {
        Value::String(s) => check_runs_on_str(loc, s, mat, h),
        Value::Array(_) => check_val_labels(loc, v, h),
        Value::Object(m) => check_runs_on_obj(loc, m, h),
        _ => h.push(format!("{loc} uses unsupported runs-on type")),
    }
}
fn scan_doc(file: &str, doc: &Value, hits: &mut Vec<String>) {
    let Some(jobs) = doc.get("jobs").and_then(Value::as_object) else {
        return hits.push(format!("{file}: missing or non-mapping jobs"));
    };
    for (k, job) in jobs {
        let loc = format!("{file}: job '{k}'");
        if !job.is_object() {
            hits.push(format!("{loc} is not a mapping"));
        } else if let Some(ro) = job.get("runs-on") {
            check_runs_on(&loc, ro, job.pointer("/strategy/matrix"), hits);
        } else if job.get("uses").is_some() {
            hits.push(format!("{loc} delegates via reusable uses:"));
        } else {
            hits.push(format!("{loc} missing runs-on"));
        }
    }
}
fn is_wf(n: &str, p: &Path) -> bool {
    p.is_file() && !n.starts_with('.') && (n.ends_with(".yml") || n.ends_with(".yaml"))
}
fn workflow_files(root: &Path) -> Result<Option<Vec<(String, PathBuf)>>, String> {
    let rd = match std::fs::read_dir(root.join(".github/workflows")) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!(".github/workflows: cannot read dir ({e})")),
    };
    let mut files = Vec::new();
    for entry in rd {
        let e = entry.map_err(|e| format!(".github/workflows: dir entry error ({e})"))?;
        let n = e.file_name().to_string_lossy().into_owned();
        if is_wf(&n, &e.path()) {
            files.push((n, e.path()));
        }
    }
    files.sort();
    Ok((!files.is_empty()).then_some(files))
}
fn verdict(n: usize, h: &[String]) -> ComplianceCheck {
    let s = h.iter().take(8).cloned().collect::<Vec<_>>().join("; ");
    let (status, severity, message) = match h.is_empty() {
        true => (S::Pass, V::Info, format!("{n} workflows pass")),
        false => (S::Warn, V::Warning, format!("{} hit(s): {s}", h.len())),
    };
    ComplianceCheck {
        name: NAME.into(),
        status,
        message,
        severity,
    }
}
fn scan_file(name: &str, path: &Path, hits: &mut Vec<String>) {
    let rel = format!(".github/workflows/{name}");
    let q = |t: String| yml(&t).or_else(|_| yml(&t.replace("${{", "\"${{").replace("}}", "}}\"")));
    match std::fs::read_to_string(path).ok().and_then(|t| q(t).ok()) {
        Some(doc) => scan_doc(&rel, &doc, hits),
        None => hits.push(format!("{rel}: cannot read or parse workflow YAML")),
    }
}
/// `CB-2163`: Verify all self-hosted workflow `runs-on` labels are portable capabilities.
pub(crate) fn check_cb2163_runner_capabilities(project_path: &Path) -> ComplianceCheck {
    let files = match workflow_files(project_path) {
        Ok(Some(f)) => f,
        Ok(None) => return skip_check(NAME, "No .github/workflows/*.{yml,yaml} files"),
        Err(msg) => return verdict(0, &[msg]),
    };
    let mut hits = Vec::new();
    files.iter().for_each(|(n, p)| scan_file(n, p, &mut hits));
    verdict(files.len(), &hits)
}
#[cfg(test)]
#[path = "check_runner_capabilities_tests.rs"]
mod tests;
