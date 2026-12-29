#![cfg_attr(coverage_nightly, coverage(off))]

// CC-003: Primitive should be upstream detection (with similarity gate)
// CC-004: Cross-crate churn correlation detection

use super::helpers::{is_crate_pair_excluded, named_functions};
use super::types::{CcSeverity, CrateFuncRef, CrateInfo, CrossCrateFinding, DetectionConfig};
use crate::services::agent_context::FunctionEntry;
use crate::services::duplicate_functions::similarity_of;
use std::collections::HashMap;
use std::path::Path;

/// CC-003: Detect when a downstream crate reimplements a function already in an upstream dep.
///
/// Only flags functions whose code is similar (from `cc003_min_similarity`), not
/// just functions of the same name.
pub(super) fn detect_cc003_primitive_upstream(
    crate_functions: &[(CrateInfo, Vec<FunctionEntry>)],
    config: &DetectionConfig,
) -> Vec<CrossCrateFinding> {
    let func_by_name = build_func_by_name(crate_functions, config);

    let mut findings: Vec<CrossCrateFinding> = func_by_name
        .iter()
        .filter(|(_, impls)| impls.len() >= 2)
        .flat_map(|(func_name, impls)| check_cc003_pairs(func_name, impls, config))
        .collect();

    // Deduplicate (A->B and B->A would both trigger, only downstream direction matters)
    findings.sort_by(|a, b| {
        (&a.crate_a, &a.crate_b, &a.function_a).cmp(&(&b.crate_a, &b.crate_b, &b.function_a))
    });
    findings.dedup_by(|a, b| {
        a.crate_a == b.crate_a && a.crate_b == b.crate_b && a.function_a == b.function_a
    });

    findings
}

/// Build function name -> crate references map, excluding generic names.
fn build_func_by_name<'a>(
    crate_functions: &'a [(CrateInfo, Vec<FunctionEntry>)],
    config: &'a DetectionConfig,
) -> HashMap<&'a str, Vec<CrateFuncRef<'a>>> {
    let mut map: HashMap<&str, Vec<CrateFuncRef<'_>>> = HashMap::new();
    for function in named_functions(crate_functions, config) {
        let of_name = map.entry(function.func.function_name.as_str());
        of_name.or_default().push(function);
    }
    map
}

/// Check all upstream/downstream pairs for a given function name.
fn check_cc003_pairs(
    func_name: &str,
    impls: &[CrateFuncRef<'_>],
    config: &DetectionConfig,
) -> Vec<CrossCrateFinding> {
    let mut findings = Vec::new();

    for i in 0..impls.len() {
        for j in 0..impls.len() {
            if i == j {
                continue;
            }
            if let Some(finding) = check_cc003_single_pair(func_name, &impls[i], &impls[j], config)
            {
                findings.push(finding);
            }
        }
    }

    findings
}

/// Check a single upstream/downstream pair for CC-003 violation.
fn check_cc003_single_pair(
    func_name: &str,
    upstream: &CrateFuncRef<'_>,
    downstream: &CrateFuncRef<'_>,
    config: &DetectionConfig,
) -> Option<CrossCrateFinding> {
    if upstream.crate_info.name == downstream.crate_info.name {
        return None;
    }
    if is_crate_pair_excluded(
        &upstream.crate_info.name,
        &downstream.crate_info.name,
        &config.excluded_crate_pairs,
    ) {
        return None;
    }

    // Downstream must depend on upstream
    let has_dep = downstream
        .crate_info
        .cargo_deps
        .iter()
        .any(|d| d == &upstream.crate_info.name);
    if !has_dep {
        return None;
    }

    // Both must have non-trivial source
    let up_src = &upstream.func.source;
    let down_src = &downstream.func.source;
    if up_src.is_empty()
        || down_src.is_empty()
        || up_src.lines().count() < config.min_body_lines
        || down_src.lines().count() < config.min_body_lines
    {
        return None;
    }

    // Functions too small to compare have the name in common, and no similarity.
    let similarity = similarity_of(
        (&upstream.func.file_path, up_src),
        (&downstream.func.file_path, down_src),
        &config.options(config.cc003_min_similarity),
    );
    if similarity.is_some_and(|same| same < config.cc003_min_similarity) {
        return None;
    }

    Some(CrossCrateFinding {
        rule: "CC-003".to_string(),
        severity: CcSeverity::Warning,
        crate_a: upstream.crate_info.name.clone(),
        crate_b: downstream.crate_info.name.clone(),
        function_a: func_name.to_string(),
        function_b: func_name.to_string(),
        file_a: upstream.func.file_path.clone(),
        file_b: downstream.func.file_path.clone(),
        similarity,
        recommendation: format!(
            "Use {}::{} directly instead of reimplementing in {}",
            upstream.crate_info.name, func_name, downstream.crate_info.name
        ),
    })
}

/// CC-004: Detect shotgun surgery — correlated file changes across crate boundaries.
///
/// When the same file basename is modified in multiple crates within a short time window,
/// it suggests copy-paste maintenance where a fix in one crate requires the same fix in others.
pub(super) fn detect_cc004_churn_correlation(
    crate_functions: &[(CrateInfo, Vec<FunctionEntry>)],
    window_days: u32,
) -> Vec<CrossCrateFinding> {
    let mut findings = Vec::new();

    // Get recent commits per crate
    let mut crate_changes: Vec<(&CrateInfo, HashMap<String, Vec<String>>)> = Vec::new();

    for (crate_info, _) in crate_functions {
        let changes = get_recent_file_changes(&crate_info.path, window_days);
        if !changes.is_empty() {
            crate_changes.push((crate_info, changes));
        }
    }

    if crate_changes.len() < 2 {
        return findings;
    }

    // Find basenames that changed in multiple crates
    // changes maps: basename -> Vec<date_string>
    let mut basename_crates: HashMap<String, Vec<(&CrateInfo, usize)>> = HashMap::new();

    for (crate_info, changes) in &crate_changes {
        for (basename, dates) in changes {
            basename_crates
                .entry(basename.clone())
                .or_default()
                .push((crate_info, dates.len()));
        }
    }

    for (basename, crate_entries) in &basename_crates {
        if crate_entries.len() < 2 {
            continue;
        }

        // Report pairs
        for i in 0..crate_entries.len() {
            for j in (i + 1)..crate_entries.len() {
                let (crate_a, count_a) = crate_entries[i];
                let (crate_b, count_b) = crate_entries[j];

                findings.push(CrossCrateFinding {
                    rule: "CC-004".to_string(),
                    severity: CcSeverity::Advisory,
                    crate_a: crate_a.name.clone(),
                    crate_b: crate_b.name.clone(),
                    function_a: basename.clone(),
                    function_b: basename.clone(),
                    file_a: format!("{} ({} changes)", basename, count_a),
                    file_b: format!("{} ({} changes)", basename, count_b),
                    similarity: None,
                    recommendation: format!(
                        "Correlated changes in '{}' across {} and {} — possible shotgun surgery",
                        basename, crate_a.name, crate_b.name
                    ),
                });
            }
        }
    }

    findings
}

/// Get files changed in the last N days from git log, grouped by basename.
fn get_recent_file_changes(crate_path: &Path, window_days: u32) -> HashMap<String, Vec<String>> {
    let since = format!("{}.days", window_days);
    let output = std::process::Command::new("git")
        .args([
            "log",
            "--format=%cd",
            "--date=short",
            "--name-only",
            &format!("--since={since}"),
        ])
        .current_dir(crate_path)
        .output();

    let Ok(output) = output else {
        return HashMap::new();
    };
    if !output.status.success() {
        return HashMap::new();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut result: HashMap<String, Vec<String>> = HashMap::new();
    let mut current_date = String::new();

    for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        // Date lines look like "2026-02-15"
        if line.len() == 10 && line.chars().nth(4) == Some('-') {
            current_date = line.to_string();
        } else if let Some(source_file) = source_file_name(line) {
            let dates = result.entry(source_file.to_string()).or_default();
            dates.push(current_date.clone());
        }
    }

    result
}

/// The name of the file at this path, when it holds source code.
fn source_file_name(path: &str) -> Option<&str> {
    let name = Path::new(path).file_name()?.to_str()?;
    let extensions = [".rs", ".py", ".ts", ".go"];
    extensions.iter().any(|e| name.ends_with(e)).then_some(name)
}
