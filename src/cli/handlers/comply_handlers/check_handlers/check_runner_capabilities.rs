#![cfg_attr(coverage_nightly, coverage(off))]
//! Capability-only self-hosted runner label check (`CB-2163`).
use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use crate::utils::yaml::from_str as yml;
use serde_json::Value;
use std::path::{Path, PathBuf};
use CheckStatus::{Fail, Pass};
use Severity::{Error, Info};
const NAME: &str = "CB-2163: Capability-Only Self-Hosted Runner Labels";
const ALLOWED: &str = "self-hosted linux macos windows x64 arm64 ci release gpu docker";
const HOSTED: &str = "ubuntu-latest ubuntu-24.04 ubuntu-22.04 ubuntu-20.04 windows-latest windows-2022 windows-2019 macos-latest macos-15 macos-14 macos-13";
fn in_list(list: &str, s: &str) -> bool {
    list.split(' ').any(|x| x.eq_ignore_ascii_case(s))
}
fn expr_inner(s: &str) -> Option<&str> {
    let t = s.trim();
    t.strip_prefix("${{")?.strip_suffix("}}").map(str::trim)
}
fn check_label_list(loc: &str, labels: &[String], hits: &mut Vec<String>) {
    if labels.is_empty() {
        return hits.push(format!("{loc} has empty runs-on"));
    }
    if labels.iter().all(|l| in_list(HOSTED, l)) {
        return;
    }
    for l in labels.iter().filter(|l| !in_list(ALLOWED, l)) {
        hits.push(format!("{loc} uses non-capability label '{l}'"));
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
    let a = b.rsplit_once("fromJSON(")?.1.strip_suffix(')')?.trim();
    let q = a.chars().next().filter(|&c| c == '\'' || c == '"')?;
    serde_json::from_str(a.strip_prefix(q)?.strip_suffix(q)?).ok()
}
fn check_from_json(loc: &str, s: &str, hits: &mut Vec<String>) {
    let Some(inner) = expr_inner(s) else {
        return hits.push(format!("{loc} has literal text around fromJSON"));
    };
    for b in inner.split("||").map(str::trim) {
        match parse_from_json_branch(b) {
            Some(arr) => check_label_list(loc, &arr, hits),
            None => hits.push(format!("{loc} uses non-literal/non-array fromJSON")),
        }
    }
}
fn check_matrix(loc: &str, k: &str, m: &Value, h: &mut Vec<String>) {
    let b = m.get(k).and_then(Value::as_array).into_iter().flatten();
    let i = m
        .get("include")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let vs: Vec<&Value> = b.chain(i.filter_map(|e| e.get(k))).collect();
    if vs.is_empty() {
        h.push(format!("{loc} uses empty or unresolved matrix.{k}"));
    }
    vs.into_iter().for_each(|v| check_val_labels(loc, v, h));
}
fn check_runs_on(loc: &str, v: &Value, mat: Option<&Value>, h: &mut Vec<String>) {
    match v {
        Value::String(s) if s.contains("fromJSON(") => check_from_json(loc, s, h),
        Value::String(s) if !s.contains("${{") => check_label_list(loc, std::slice::from_ref(s), h),
        Value::String(s) => match (expr_inner(s).and_then(|t| t.strip_prefix("matrix.")), mat) {
            (Some(k), Some(m)) => check_matrix(loc, k, m, h),
            _ => h.push(format!("{loc} uses dynamic expression in runs-on")),
        },
        Value::Array(_) => check_val_labels(loc, v, h),
        Value::Object(m) => {
            if m.contains_key("group") {
                h.push(format!("{loc} pins runner group in runs-on"));
            }
            match m.get("labels") {
                Some(l) => check_val_labels(loc, l, h),
                None => h.push(format!("{loc} runs-on object missing labels")),
            }
        }
        _ => h.push(format!("{loc} uses unsupported runs-on type")),
    }
}
fn scan_doc(file: &str, doc: &Value, hits: &mut Vec<String>) {
    let Some(jobs) = doc.get("jobs").and_then(Value::as_object) else {
        return;
    };
    for (k, job) in jobs {
        let loc = format!("{file}: job '{k}'");
        if let Some(ro) = job.get("runs-on") {
            check_runs_on(&loc, ro, job.pointer("/strategy/matrix"), hits);
        } else if job.get("uses").is_some() {
            hits.push(format!("{loc} delegates via reusable uses:"));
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
fn verdict(n: usize, hits: &[String]) -> ComplianceCheck {
    let (status, severity, message) = if hits.is_empty() {
        (Pass, Info, format!("{n} workflows pass"))
    } else {
        let s = hits.iter().take(8).cloned().collect::<Vec<_>>().join("; ");
        (Fail, Error, format!("{} hit(s): {s}", hits.len()))
    };
    ComplianceCheck {
        name: NAME.into(),
        status,
        message,
        severity,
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
    for (name, path) in &files {
        let rel = format!(".github/workflows/{name}");
        let doc = std::fs::read_to_string(path).ok().and_then(|t| {
            yml(&t)
                .or_else(|_| yml(&t.replace("${{", "\"${{").replace("}}", "}}\"")))
                .ok()
        });
        match doc {
            Some(doc) => scan_doc(&rel, &doc, &mut hits),
            None => hits.push(format!("{rel}: cannot read or parse workflow YAML")),
        }
    }
    verdict(files.len(), &hits)
}
#[cfg(test)]
#[path = "check_runner_capabilities_tests.rs"]
mod tests;
