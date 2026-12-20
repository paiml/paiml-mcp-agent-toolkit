#![cfg_attr(coverage_nightly, coverage(off))]
//! Capability-only self-hosted runner label check (`CB-2163`).

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use std::path::Path;

const NAME: &str = "CB-2163: Capability-Only Self-Hosted Runner Labels";
const ALLOWED: &str = "self-hosted linux macos windows x64 arm64 ci release gpu docker";

fn strip_comment(line: &str) -> &str {
    let (mut sq, mut dq, b) = (false, false, line.as_bytes());
    let cut = b.iter().enumerate().position(|(i, &c)| {
        if c == b'\'' && !dq {
            sq = !sq;
        } else if c == b'"' && !sq {
            dq = !dq;
        }
        c == b'#' && !sq && !dq && (i == 0 || b[i - 1].is_ascii_whitespace())
    });
    cut.map_or(line, |i| &line[..i])
}

fn check_buf(file: &str, job: &str, line: usize, raw: &str, hits: &mut Vec<String>) {
    let (mut sets, mut rest) = (Vec::new(), raw);
    while let Some(pos) = rest.find("fromJSON(") {
        rest = rest[pos + 9..].trim_start();
        let Some(q) = rest.chars().next().filter(|&c| c == '\'' || c == '"') else {
            continue;
        };
        let Some(end) = rest[1..].find(q) else { break };
        if let Ok(a) = serde_json::from_str::<Vec<String>>(&rest[1..1 + end]) {
            sets.push(a);
        }
        rest = &rest[2 + end..];
    }
    let (mut cleaned, mut rem) = (String::new(), raw);
    while let Some(s) = rem.find("${{") {
        cleaned.push_str(&rem[..s]);
        rem = rem[s + 3..].find("}}").map_or("", |e| &rem[s + 5 + e..]);
    }
    cleaned.push_str(rem);
    let stat: Vec<String> = cleaned
        .split(['[', ']', ',', '\n', '\r'])
        .map(|s| s.trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '"' | '\'')))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if !stat.is_empty() {
        sets.push(stat);
    }
    for labels in sets {
        if !labels.iter().any(|l| l.eq_ignore_ascii_case("self-hosted")) {
            continue;
        }
        for l in labels.into_iter().filter(|l| {
            !ALLOWED
                .split_whitespace()
                .any(|a| a.eq_ignore_ascii_case(l))
        }) {
            hits.push(format!(
                "{file}:{line}: job '{job}' uses non-capability runner label '{l}'"
            ));
        }
    }
}

fn scan_workflow(file: &str, text: &str, hits: &mut Vec<String>) {
    let (mut in_jobs, mut in_ro, mut ro_line) = (false, false, 0usize);
    let (mut job, mut buf) = (String::new(), String::new());
    for (idx, raw) in text.split('\n').enumerate() {
        let line = strip_comment(raw);
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let ind = line.len() - line.trim_start_matches(' ').len();
        let is_ro = in_jobs && ind == 4 && t.starts_with("runs-on:");
        let is_job = in_jobs && ind == 2 && t.ends_with(':');
        if in_ro && (ind == 0 || is_job || is_ro || (ind <= 4 && !t.starts_with('-'))) {
            check_buf(file, &job, ro_line, &buf, hits);
            in_ro = false;
            buf.clear();
        }
        if ind == 0 {
            in_jobs = t == "jobs:";
        } else if is_job {
            job = t.trim_end_matches(':').into();
        } else if is_ro {
            in_ro = true;
            ro_line = idx + 1;
            buf.push_str(t[8..].trim());
        } else if in_ro {
            buf.push('\n');
            buf.push_str(t);
        }
    }
    if in_ro {
        check_buf(file, &job, ro_line, &buf, hits);
    }
}

/// `CB-2163`: Verify all self-hosted workflow `runs-on` labels are portable capabilities.
pub(crate) fn check_cb2163_runner_capabilities(project_path: &Path) -> ComplianceCheck {
    let Ok(entries) = std::fs::read_dir(project_path.join(".github/workflows")) else {
        return skip_check(NAME, "No .github/workflows directory present");
    };
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().is_file())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| !n.starts_with('.') && (n.ends_with(".yml") || n.ends_with(".yaml")))
        .collect();
    if files.is_empty() {
        return skip_check(NAME, "No .github/workflows/*.{yml,yaml} files");
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut hits = Vec::new();
    for (name, path) in &files {
        let Ok(b) = std::fs::read(path) else {
            return skip_check(
                NAME,
                &format!("not_measured: cannot read .github/workflows/{name}"),
            );
        };
        scan_workflow(
            &format!(".github/workflows/{name}"),
            &String::from_utf8_lossy(&b),
            &mut hits,
        );
    }
    let (status, severity, message) = if hits.is_empty() {
        let m = format!(
            "All self-hosted runs-on jobs use capability labels only ({} workflow(s) scanned)",
            files.len()
        );
        (CheckStatus::Pass, Severity::Info, m)
    } else {
        let shown = hits.iter().take(8).cloned().collect::<Vec<_>>().join("; ");
        let n = hits.len();
        let tail = if n > 8 {
            format!(" (+{} more)", n - 8)
        } else {
            String::new()
        };
        (
            CheckStatus::Fail,
            Severity::Error,
            format!("{n} hit(s): {shown}{tail}"),
        )
    };
    ComplianceCheck {
        name: NAME.into(),
        status,
        message,
        severity,
    }
}

#[cfg(test)]
#[path = "check_runner_capabilities_tests.rs"]
mod tests;
