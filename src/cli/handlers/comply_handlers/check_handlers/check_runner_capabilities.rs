#![cfg_attr(coverage_nightly, coverage(off))]
//! Capability-only self-hosted runner label check (`CB-2163`).
use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use crate::utils::yaml::from_str as yml;
use serde_json::Value;
use std::path::{Path, PathBuf};
const NAME: &str = "CB-2163: Capability-Only Self-Hosted Runner Labels";
const ALLOWED: &str = "self-hosted linux macos windows x64 arm64 ci release gpu docker";
const HOSTED: &str = "ubuntu-latest ubuntu-24.04 ubuntu-22.04 ubuntu-20.04 windows-latest windows-2022 windows-2019 macos-latest macos-15 macos-14 macos-13";
fn in_list(list: &str, s: &str) -> bool {
    list.split(' ').any(|x| x.eq_ignore_ascii_case(s))
}
fn check_label_list(loc: &str, labels: &[String], hits: &mut Vec<String>) {
    if labels.is_empty() {
        return hits.push(format!("{loc} has empty runs-on"));
    }
    if labels.iter().all(|l| in_list(HOSTED, l)) {
        return;
    }
    for l in labels {
        if l.contains("${{") {
            hits.push(format!("{loc} uses dynamic expression in runs-on"));
        } else if !in_list(ALLOWED, l) {
            hits.push(format!("{loc} uses non-capability label '{l}'"));
        }
    }
}
fn check_val_labels(loc: &str, val: &Value, hits: &mut Vec<String>) {
    match val {
        Value::String(s) => check_label_list(loc, std::slice::from_ref(s), hits),
        Value::Array(a) if a.iter().all(Value::is_string) => {
            let v: Vec<String> = a.iter().filter_map(Value::as_str).map(Into::into).collect();
            check_label_list(loc, &v, hits);
        }
        _ => hits.push(format!("{loc} uses unsupported runs-on entry")),
    }
}
fn check_from_json(loc: &str, s: &str, hits: &mut Vec<String>) {
    let (mut rest, mut tail) = (s, String::new());
    while let Some(pos) = rest.find("fromJSON(") {
        tail.push_str(&rest[..pos]);
        rest = rest[pos + 9..].trim_start();
        let q = rest.chars().next().filter(|&c| c == '\'' || c == '"');
        let Some(end) = q.and_then(|c| rest[1..].find(c)) else {
            return hits.push(format!("{loc} uses non-literal fromJSON in runs-on"));
        };
        match serde_json::from_str::<Vec<String>>(&rest[1..1 + end]) {
            Ok(arr) => check_label_list(loc, &arr, hits),
            Err(_) => hits.push(format!("{loc} uses non-array fromJSON in runs-on")),
        }
        rest = rest[2 + end..].trim_start().trim_start_matches(')');
    }
    tail.push_str(rest);
    if tail
        .split("||")
        .skip(1)
        .any(|b| !b.trim().trim_end_matches("}}").trim().is_empty())
    {
        hits.push(format!("{loc} has trailing fallback outside fromJSON"));
    }
}
fn check_runs_on_str(loc: &str, s: &str, mat: Option<&Value>, hits: &mut Vec<String>) {
    if s.contains("fromJSON(") {
        return check_from_json(loc, s, hits);
    }
    if !s.contains("${{") {
        return check_label_list(loc, &[s.to_string()], hits);
    }
    let inner = s
        .trim()
        .strip_prefix("${{")
        .and_then(|t| t.strip_suffix("}}"));
    let k = inner.and_then(|t| t.trim().strip_prefix("matrix."));
    if let Some(seq) = k.and_then(|k| mat?.get(k)).and_then(Value::as_array) {
        seq.iter().for_each(|i| check_val_labels(loc, i, hits));
    } else {
        hits.push(format!("{loc} uses dynamic expression in runs-on"));
    }
}
fn check_runs_on(loc: &str, val: &Value, mat: Option<&Value>, hits: &mut Vec<String>) {
    match val {
        Value::String(s) => check_runs_on_str(loc, s, mat, hits),
        Value::Array(_) => check_val_labels(loc, val, hits),
        Value::Object(m) => {
            if m.contains_key("group") {
                hits.push(format!("{loc} pins runner group in runs-on"));
            }
            match m.get("labels") {
                Some(l) => check_val_labels(loc, l, hits),
                None => hits.push(format!("{loc} runs-on object missing labels")),
            }
        }
        _ => hits.push(format!("{loc} uses unsupported runs-on type")),
    }
}
fn scan_doc(file: &str, doc: &Value, hits: &mut Vec<String>) {
    let Some(jobs) = doc.get("jobs").and_then(Value::as_object) else {
        return;
    };
    for (k, job) in jobs {
        let loc = format!("{file}: job '{k}'");
        let mat = job.get("strategy").and_then(|s| s.get("matrix"));
        if let Some(ro) = job.get("runs-on") {
            check_runs_on(&loc, ro, mat, hits);
        } else if job.get("uses").is_some() {
            hits.push(format!("{loc} delegates via reusable uses:"));
        }
    }
}
fn workflow_files(root: &Path) -> Option<Vec<(String, PathBuf)>> {
    let rd = std::fs::read_dir(root.join(".github/workflows")).ok()?;
    let mut files: Vec<_> = rd
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, p)| {
            p.is_file() && !n.starts_with('.') && (n.ends_with(".yml") || n.ends_with(".yaml"))
        })
        .collect();
    files.sort();
    (!files.is_empty()).then_some(files)
}
fn build_verdict(n_files: usize, hits: &[String]) -> ComplianceCheck {
    let ok = hits.is_empty();
    let shown = hits.iter().take(8).cloned().collect::<Vec<_>>().join("; ");
    let message = if ok {
        format!("{n_files} workflows pass")
    } else {
        format!("{} hit(s): {shown}", hits.len())
    };
    ComplianceCheck {
        name: NAME.into(),
        status: if ok {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        message,
        severity: if ok { Severity::Info } else { Severity::Error },
    }
}
/// `CB-2163`: Verify all self-hosted workflow `runs-on` labels are portable capabilities.
pub(crate) fn check_cb2163_runner_capabilities(project_path: &Path) -> ComplianceCheck {
    let Some(files) = workflow_files(project_path) else {
        return skip_check(NAME, "No .github/workflows/*.{yml,yaml} files");
    };
    let mut hits = Vec::new();
    for (name, path) in &files {
        let rel = format!(".github/workflows/{name}");
        let Ok(text) = std::fs::read_to_string(path) else {
            hits.push(format!("{rel}: cannot read workflow"));
            continue;
        };
        let q = text.replace("${{", "\"${{").replace("}}", "}}\"");
        match yml(&text).or_else(|_| yml(&q)) {
            Ok(doc) => scan_doc(&rel, &doc, &mut hits),
            Err(_) => hits.push(format!("{rel}: cannot parse workflow YAML")),
        }
    }
    build_verdict(files.len(), &hits)
}
#[cfg(test)]
#[path = "check_runner_capabilities_tests.rs"]
mod tests;
