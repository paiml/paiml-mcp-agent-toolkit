#![cfg_attr(coverage_nightly, coverage(off))]
//! Capability-only self-hosted runner label check (`CB-2163`).

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use std::path::Path;

const NAME: &str = "CB-2163: Capability-Only Self-Hosted Runner Labels";
const ALLOWED: &str = "self-hosted linux macos windows x64 arm64 ci release gpu docker";

fn strip_comment(line: &str) -> &str {
    let (mut sq, mut dq, b) = (false, false, line.as_bytes());
    b.iter()
        .enumerate()
        .position(|(i, &c)| {
            sq ^= c == b'\'' && !dq;
            dq ^= c == b'"' && !sq;
            c == b'#' && !sq && !dq && (i == 0 || b[i - 1].is_ascii_whitespace())
        })
        .map_or(line, |i| &line[..i])
}

fn tokens(s: &str) -> Vec<String> {
    s.split(['[', ']', '{', '}', ',', '\n', '\r'])
        .map(|x| x.trim_matches([' ', '\t', '-', '"', '\'']))
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect()
}

fn check_buf(file: &str, job: &str, line: usize, raw: &str, hits: &mut Vec<String>) {
    let loc = format!("{file}:{line}: job '{job}'");
    let flag = |labels: Vec<String>, hits: &mut Vec<String>| {
        for l in labels {
            if !ALLOWED.split(' ').any(|a| a.eq_ignore_ascii_case(&l)) {
                hits.push(format!("{loc} uses non-capability label '{l}'"));
            }
        }
    };
    if let Some(pos) = raw.find("labels:") {
        return flag(tokens(&raw[pos + 7..]), hits);
    }
    let (mut sets, mut rest, mut cleaned, mut rem) = (Vec::new(), raw, String::new(), raw);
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
    while let Some(s) = rem.find("${{") {
        cleaned.push_str(&rem[..s]);
        rem = rem[s + 3..].find("}}").map_or("", |e| &rem[s + 5 + e..]);
    }
    cleaned.push_str(rem);
    let stat = tokens(&cleaned);
    let has_sh = |v: &[String]| v.iter().any(|l| l.eq_ignore_ascii_case("self-hosted"));
    if has_sh(&stat) && raw.contains("${{") && !raw.contains("fromJSON(") {
        hits.push(format!("{loc} uses dynamic expression in runs-on"));
    }
    sets.push(stat);
    for v in sets {
        if has_sh(&v) {
            flag(v, hits);
        }
    }
}

fn scan_workflow(file: &str, text: &str, hits: &mut Vec<String>) {
    let (mut in_jobs, mut in_ro, mut in_mat, mut ro_line) = (false, false, false, 0usize);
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
            (in_ro, buf) = (false, String::new());
        }
        match (ind, is_job, is_ro) {
            (0, _, _) => (in_jobs, in_mat) = (t == "jobs:", false),
            (_, true, _) => (job, in_mat) = (t.trim_end_matches(':').into(), false),
            (_, _, true) => {
                (in_ro, in_mat, ro_line) = (true, false, idx + 1);
                buf.push_str(t[8..].trim());
            }
            (6, _, _) if in_jobs && t == "matrix:" => in_mat = true,
            _ if in_mat && ind <= 6 => in_mat = false,
            _ if in_mat && t.to_ascii_lowercase().contains("self-hosted") => {
                let v = t.split_once(':').map_or(t, |(_, v)| v);
                check_buf(file, &job, idx + 1, v, hits);
            }
            _ if in_ro => buf.push_str(&format!("\n{t}")),
            _ => {}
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
        let rel = format!(".github/workflows/{name}");
        let Ok(b) = std::fs::read(path) else {
            return skip_check(NAME, &format!("not_measured: cannot read {rel}"));
        };
        scan_workflow(&rel, &String::from_utf8_lossy(&b), &mut hits);
    }
    let ok = hits.is_empty();
    let n = hits.len();
    let message = if ok {
        format!(
            "All self-hosted runs-on jobs use capability labels ({} workflows)",
            files.len()
        )
    } else {
        let shown = hits.iter().take(8).cloned().collect::<Vec<_>>().join("; ");
        let tail = if n > 8 {
            format!(" (+{} more)", n - 8)
        } else {
            String::new()
        };
        format!("{n} hit(s): {shown}{tail}")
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

#[cfg(test)]
#[path = "check_runner_capabilities_tests.rs"]
mod tests;
