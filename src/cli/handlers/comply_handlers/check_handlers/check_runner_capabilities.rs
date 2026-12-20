#![cfg_attr(coverage_nightly, coverage(off))]
//! Capability-only self-hosted runner label check (`CB-2163`).

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use serde_json::Value;
use std::path::{Path, PathBuf};

const NAME: &str = "CB-2163: Capability-Only Self-Hosted Runner Labels";
const ALLOWED: &str = "self-hosted linux macos windows x64 arm64 ci release gpu docker";
fn is_hosted(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.starts_with("ubuntu-") || l.starts_with("windows-") || l.starts_with("macos-")
}
fn mkey(s: &str) -> Option<&str> {
    s.trim()
        .strip_prefix("${{")?
        .strip_suffix("}}")?
        .trim()
        .strip_prefix("matrix.")
}
fn seq_strings(val: &Value) -> Vec<String> {
    match val {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).map(Into::into).collect(),
        _ => Vec::new(),
    }
}
fn check_label_list(loc: &str, labels: &[String], hits: &mut Vec<String>) {
    if labels.is_empty() || labels.iter().all(|l| is_hosted(l)) {
        return;
    }
    for l in labels {
        if l.contains("${{") && !l.contains("fromJSON(") {
            hits.push(format!("{loc} uses dynamic expression in runs-on"));
        } else if !ALLOWED.split(' ').any(|a| a.eq_ignore_ascii_case(l)) {
            hits.push(format!("{loc} uses non-capability label '{l}'"));
        }
    }
}
fn check_from_json(loc: &str, mut rest: &str, hits: &mut Vec<String>) {
    while let Some(pos) = rest.find("fromJSON(") {
        rest = rest[pos + 9..].trim_start();
        let Some(q) = rest.chars().next().filter(|&c| c == '\'' || c == '"') else {
            hits.push(format!("{loc} uses non-literal fromJSON in runs-on"));
            continue;
        };
        let Some(end) = rest[1..].find(q) else { break };
        if let Ok(arr) = serde_json::from_str::<Vec<String>>(&rest[1..1 + end]) {
            check_label_list(loc, &arr, hits);
        }
        rest = &rest[2 + end..];
    }
}
fn check_runs_on_str(loc: &str, s: &str, mat: Option<&Value>, hits: &mut Vec<String>) {
    if s.contains("fromJSON(") {
        check_from_json(loc, s, hits);
    } else if s.contains("${{") {
        if let Some(seq) = mkey(s).and_then(|k| mat?.get(k)).and_then(Value::as_array) {
            seq.iter()
                .for_each(|i| check_label_list(loc, &seq_strings(i), hits));
        } else {
            hits.push(format!("{loc} uses dynamic expression in runs-on"));
        }
    } else {
        check_label_list(loc, &[s.to_string()], hits);
    }
}
fn check_runs_on(loc: &str, val: &Value, mat: Option<&Value>, hits: &mut Vec<String>) {
    match val {
        Value::String(s) => check_runs_on_str(loc, s, mat, hits),
        Value::Array(_) => check_label_list(loc, &seq_strings(val), hits),
        Value::Object(m) => {
            if let Some(l) = m.get("labels") {
                check_label_list(loc, &seq_strings(l), hits);
            }
        }
        _ => {}
    }
}
fn scan_doc(file: &str, doc: &Value, hits: &mut Vec<String>) {
    let Some(jobs) = doc.get("jobs").and_then(Value::as_object) else {
        return;
    };
    for (k, job) in jobs {
        let loc = format!("{file}: job '{k}'");
        if let Some(ro) = job.get("runs-on") {
            check_runs_on(
                &loc,
                ro,
                job.get("strategy").and_then(|s| s.get("matrix")),
                hits,
            );
        }
    }
}
fn workflow_files(root: &Path) -> Result<Vec<(String, PathBuf)>, ComplianceCheck> {
    let Ok(rd) = std::fs::read_dir(root.join(".github/workflows")) else {
        return Err(skip_check(NAME, "No .github/workflows directory present"));
    };
    let mut files: Vec<_> = rd
        .filter_map(Result::ok)
        .filter(|e| e.path().is_file())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| !n.starts_with('.') && (n.ends_with(".yml") || n.ends_with(".yaml")))
        .collect();
    if files.is_empty() {
        return Err(skip_check(NAME, "No .github/workflows/*.{yml,yaml} files"));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}
fn build_verdict(n_files: usize, hits: &[String]) -> ComplianceCheck {
    let (ok, n) = (hits.is_empty(), hits.len());
    let tail = if n > 8 {
        format!(" (+{} more)", n - 8)
    } else {
        String::new()
    };
    let shown = hits.iter().take(8).cloned().collect::<Vec<_>>().join("; ");
    let msg = if ok {
        format!("All self-hosted runs-on jobs use capability labels ({n_files} workflows)")
    } else {
        format!("{n} hit(s): {shown}{tail}")
    };
    ComplianceCheck {
        name: NAME.into(),
        status: if ok {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        message: msg,
        severity: if ok { Severity::Info } else { Severity::Error },
    }
}
/// `CB-2163`: Verify all self-hosted workflow `runs-on` labels are portable capabilities.
pub(crate) fn check_cb2163_runner_capabilities(project_path: &Path) -> ComplianceCheck {
    let files = match workflow_files(project_path) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let mut hits = Vec::new();
    for (name, path) in &files {
        let rel = format!(".github/workflows/{name}");
        let Ok(bytes) = std::fs::read(path) else {
            return skip_check(NAME, &format!("not_measured: cannot read {rel}"));
        };
        let text = String::from_utf8_lossy(&bytes);
        let parsed = crate::utils::yaml::from_str::<Value>(&text).or_else(|_| {
            crate::utils::yaml::from_str::<Value>(
                &text.replace("${{", "\"${{").replace("}}", "}}\""),
            )
        });
        let Ok(doc) = parsed else {
            return skip_check(NAME, &format!("not_measured: cannot parse {rel}"));
        };
        scan_doc(&rel, &doc, &mut hits);
    }
    build_verdict(files.len(), &hits)
}
#[cfg(test)]
#[path = "check_runner_capabilities_tests.rs"]
mod tests;
