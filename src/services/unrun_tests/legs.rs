//! Which CI invocations actually EXECUTE tests, derived from the workflow files.
//!
//! Derived, not hand-listed. A hand-listed set of legs stops covering legs added
//! later, which is the same failure mode `orphan-ledger` exists to prevent one
//! level up. It also cannot notice a leg being *removed*, which would silently
//! widen the unrun set without a single line of this analysis changing.
//!
//! `cargo check` is deliberately not a leg. It neither lints nor runs a test
//! body, and treating it as coverage is the exact hole this repository already
//! found for features: `mcp-integration` was compile-checked for months while
//! 910 of its tests, including three regression tests, had never executed.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// One `cargo test` invocation, resolved.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Leg {
    /// `feature-matrix.yml:feature-tests` — where it came from, with `[value]` for a matrix value.
    pub origin: String,
    /// Flags typed on the command line, before closure expansion.
    pub features: Vec<String>,
    pub default_features: bool,
    pub all_features: bool,
    /// Does this invocation build the lib test target?
    pub runs_lib: bool,
}

/// Scan every workflow for `cargo test` invocations.
#[must_use]
pub fn from_workflows(workflows_dir: &Path) -> Vec<Leg> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(workflows_dir) else {
        return out;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| matches!(p.extension().and_then(|s| s.to_str()), Some("yml" | "yaml")))
        .collect();
    files.sort();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let name = f
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
            .to_string();
        out.extend(from_workflow(&name, &text));
    }
    out.sort();
    out.dedup();
    out
}

/// A file that is no YAML gives no leg, so the unrun set can only grow.
fn from_workflow(file: &str, text: &str) -> Vec<Leg> {
    let workflow: Value = crate::yaml::from_str(text).unwrap_or_default();
    let mut out = Vec::new();
    for (id, job) in workflow["jobs"].as_object().into_iter().flatten() {
        let matrix = matrix_values(&job["strategy"]["matrix"]);
        for cmd in test_commands(job) {
            out.extend(expand(file, id, &cmd, &matrix));
        }
    }
    out
}

/// The values of each key of a `strategy.matrix`: of its lists (`features: [a, b]`) and of the
/// entries of its `include:`. An expression is not a value.
fn matrix_values(matrix: &Value) -> BTreeMap<String, Vec<String>> {
    let lists = matrix.as_object().into_iter().flatten();
    let included = matrix["include"].as_array().into_iter().flatten();
    let entries = included.filter_map(Value::as_object).flatten();
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (key, value) in lists.chain(entries) {
        let values = match value.as_array() {
            Some(list) => list.iter().filter_map(Value::as_str).collect(),
            None => Vec::from_iter(value.as_str()),
        };
        let values = values.into_iter().filter(|v| !v.contains("${{"));
        out.entry(key.clone())
            .or_default()
            .extend(values.map(str::to_string));
    }
    out
}

/// Every `cargo test` command line in the `run:` scripts of a job, without comments.
fn test_commands(job: &Value) -> Vec<String> {
    let steps = job["steps"].as_array().into_iter().flatten();
    let mut out = Vec::new();
    for script in steps.filter_map(|step| step["run"].as_str()) {
        let code: Vec<&str> = script
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .collect();
        let joined = code.join("\n").replace("\\\n", " ");
        let commands = joined.lines().filter(|line| line.contains("cargo test"));
        out.extend(commands.map(str::to_string));
    }
    out
}

fn expand(file: &str, job: &str, cmd: &str, matrix: &BTreeMap<String, Vec<String>>) -> Vec<Leg> {
    let base = Leg {
        origin: format!("{file}:{job}"),
        features: Vec::new(),
        default_features: !cmd.contains("--no-default-features"),
        all_features: cmd.contains("--all-features"),
        // No target selector means every target, lib included.
        runs_lib: cmd.contains("--lib") || !cmd.contains("--test ") && !cmd.contains("--bins"),
    };
    let Some(spec) = feature_spec(cmd) else {
        return vec![base];
    };
    for (key, values) in matrix {
        let needle = format!("${{{{ matrix.{key} }}}}");
        if !spec.contains(&needle) {
            continue;
        }
        return values
            .iter()
            .map(|v| Leg {
                origin: format!("{file}:{job}[{v}]"),
                features: split_features(&spec.replace(&needle, v)),
                ..base.clone()
            })
            .collect();
    }
    if spec.contains("${{") {
        // An expression we cannot resolve. Contributing it as a leg would
        // silently mark tests as run; drop it, so the unrun set can only grow.
        return Vec::new();
    }
    vec![Leg {
        features: split_features(&spec),
        ..base
    }]
}

fn feature_spec(cmd: &str) -> Option<String> {
    let idx = cmd.find("--features")?;
    let rest = cmd[idx + "--features".len()..].trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    let (quote, rest) = match rest.chars().next() {
        Some(q @ ('\'' | '"')) => (Some(q), &rest[1..]),
        _ => (None, rest),
    };
    let end = match quote {
        Some(q) => rest.find(q)?,
        None => rest.find(char::is_whitespace).unwrap_or(rest.len()),
    };
    Some(rest[..end].to_string())
}

fn split_features(spec: &str) -> Vec<String> {
    spec.split([',', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}
