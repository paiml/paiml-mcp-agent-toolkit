#![cfg_attr(coverage_nightly, coverage(off))]

use super::types::{
    CcSeverity, CrateFuncRef, CrateInfo, CrossCrateFinding, CrossCrateReport, CrossCrateSummary,
    DetectionConfig,
};
use crate::services::agent_context::{AgentContextIndex, FunctionEntry};
use crate::services::duplicate_functions::{find, Options};
use std::collections::{HashMap, HashSet};

/// Parse --rules filter into a set of enabled rule IDs.
pub(super) fn parse_rules_filter(rules: Option<&str>) -> Option<HashSet<String>> {
    rules.map(|r| {
        r.split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    })
}

pub(super) fn is_rule_enabled(rule: &str, filter: &Option<HashSet<String>>) -> bool {
    match filter {
        None => true,
        Some(set) => set.contains(rule),
    }
}

/// Check if a function name should be excluded from detection.
/// Combines hardcoded generic names with user-configured exclusions.
pub(super) fn is_excluded_function(name: &str, config: &DetectionConfig) -> bool {
    is_generic_impl_name(name) || config.excluded_functions.contains(&name.to_lowercase())
}

/// Check if a crate pair is excluded from analysis.
pub(super) fn is_crate_pair_excluded(
    crate_a: &str,
    crate_b: &str,
    excluded: &HashSet<(String, String)>,
) -> bool {
    excluded.contains(&(crate_a.to_string(), crate_b.to_string()))
        || excluded.contains(&(crate_b.to_string(), crate_a.to_string()))
}

/// Names too generic for meaningful cross-crate clone detection.
/// These are trait impls (Default, Display, From, etc.) that are
/// trivially duplicated and don't represent real copy-paste.
pub(super) fn is_generic_impl_name(name: &str) -> bool {
    matches!(
        name,
        // Trait impls
        "default" | "new" | "fmt" | "clone" | "from" | "into"
            | "drop" | "deref" | "deref_mut" | "as_ref" | "as_mut"
            | "borrow" | "borrow_mut" | "try_from" | "try_into"
            | "hash" | "eq" | "partial_cmp" | "cmp" | "partial_eq"
            | "serialize" | "deserialize" | "display"
            | "index" | "index_mut" | "next" | "size_hint"
            | "poll" | "resume" | "init" | "build"
            // Trivial accessors (too short for meaningful clone detection)
            | "len" | "is_empty" | "is_full" | "capacity"
            | "get" | "set" | "push" | "pop" | "insert" | "remove"
            | "contains" | "clear" | "iter" | "name" | "id"
            | "width" | "height" | "size" | "count"
            // Additional trivial accessors (expanded for false-positive reduction)
            | "shape" | "dim" | "duration" | "alpha" | "beta" | "gamma"
            | "epsilon" | "rows" | "cols" | "dtype" | "ndim" | "rank"
            | "start" | "end" | "min" | "max" | "sum" | "mean"
            | "value" | "key" | "offset" | "stride" | "vocab_size"
    )
}

/// The functions of all crates whose name is not excluded.
pub(super) fn named_functions<'a>(
    crate_functions: &'a [(CrateInfo, Vec<FunctionEntry>)],
    config: &'a DetectionConfig,
) -> impl Iterator<Item = CrateFuncRef<'a>> + 'a {
    crate_functions
        .iter()
        .flat_map(move |(crate_info, functions)| {
            let wanted = |func: &&FunctionEntry| !is_excluded_function(&func.function_name, config);
            let functions = functions.iter().filter(wanted);
            functions.map(move |func| CrateFuncRef { crate_info, func })
        })
}

/// Functions that say the same or nearly the same.
pub(super) struct Copies {
    pub(super) similarity: f64,
    /// The source each function comes from, as a place in the list, and its name.
    pub(super) functions: Vec<(usize, String)>,
}

/// The copies among `sources`, each a path, which names the language, and a text.
pub(super) fn copies(sources: &[(&str, &str)], options: &Options) -> Vec<Copies> {
    let files: Vec<_> = sources
        .iter()
        .enumerate()
        .map(|(i, (path, text))| {
            let ending = path.rsplit('.').next().unwrap_or_default();
            (format!("{i}.{ending}"), (*text).to_string())
        })
        .collect();
    let found = find(&files, options);
    let place = |member: &usize| {
        let function = &found.functions[*member];
        let source = function.file.split('.').next()?.parse().ok()?;
        Some((source, function.name.clone()))
    };
    let groups = found.groups.iter().map(|group| Copies {
        similarity: group.similarity,
        functions: group.members.iter().filter_map(place).collect(),
    });
    groups.collect()
}

pub(super) fn build_report(
    findings: Vec<CrossCrateFinding>,
    crates_analyzed: Vec<String>,
) -> CrossCrateReport {
    let mut rules_triggered: HashMap<String, usize> = HashMap::new();
    let mut errors = 0;
    let mut warnings = 0;
    let mut advisories = 0;

    for f in &findings {
        *rules_triggered.entry(f.rule.clone()).or_insert(0) += 1;
        match f.severity {
            CcSeverity::Error => errors += 1,
            CcSeverity::Warning => warnings += 1,
            CcSeverity::Advisory => advisories += 1,
        }
    }

    CrossCrateReport {
        summary: CrossCrateSummary {
            total_findings: findings.len(),
            errors,
            warnings,
            advisories,
            rules_triggered,
        },
        findings,
        crates_analyzed,
    }
}

/// Load functions from each crate's pmat index (parallel).
pub(super) fn load_all_crate_functions(
    crates: &[CrateInfo],
) -> Vec<(CrateInfo, Vec<FunctionEntry>)> {
    let handles: Vec<_> = crates
        .iter()
        .map(|crate_info| {
            let ci = crate_info.clone();
            std::thread::spawn(move || {
                let index_path = ci.path.join(".pmat").join("context.idx");
                match AgentContextIndex::load(&index_path) {
                    Ok(mut index) => {
                        index.load_all_source();
                        let functions: Vec<FunctionEntry> = index.all_functions().to_vec();
                        crate::status_eprintln!(
                            "  {} — {} functions loaded",
                            ci.name,
                            functions.len()
                        );
                        Some((ci, functions))
                    }
                    Err(e) => {
                        eprintln!("  {} — skipped (no index: {})", ci.name, e);
                        None
                    }
                }
            })
        })
        .collect();

    handles
        .into_iter()
        .filter_map(|h| h.join().ok().flatten())
        .collect()
}
