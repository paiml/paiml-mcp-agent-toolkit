#![cfg_attr(coverage_nightly, coverage(off))]

// CC-001: Cross-crate function clone detection
// CC-002: API signature divergence detection

use super::helpers::{copies, is_crate_pair_excluded, named_functions};
use super::types::{CcSeverity, CrateFuncRef, CrateInfo, CrossCrateFinding, DetectionConfig};
use crate::services::agent_context::FunctionEntry;
use std::collections::{BTreeMap, HashSet};

/// CC-001: Detect functions that are copy-pasted across crate boundaries.
///
/// Asks the engine of `pmat analyze duplicates`. Copies within one crate are the
/// business of that command, so only pairs of crates are reported: one finding
/// for each pair that shares a group of copies.
pub(super) fn detect_cc001_function_clones(
    crate_functions: &[(CrateInfo, Vec<FunctionEntry>)],
    threshold: f64,
    config: &DetectionConfig,
) -> Vec<CrossCrateFinding> {
    let functions: Vec<_> = named_functions(crate_functions, config).collect();
    let sources: Vec<_> = functions
        .iter()
        .map(|f| (&*f.func.file_path, &*f.func.source))
        .collect();
    let mut findings = Vec::new();
    for group in copies(&sources, &config.options(threshold)) {
        let mut one_per_crate: BTreeMap<&str, CrateFuncRef<'_>> = BTreeMap::new();
        for (source, _) in &group.functions {
            let function = functions[*source];
            one_per_crate
                .entry(&function.crate_info.name)
                .or_insert(function);
        }
        let of_crates: Vec<_> = one_per_crate.into_values().collect();
        for (i, a) in of_crates.iter().enumerate() {
            for b in &of_crates[i + 1..] {
                let (name_a, name_b) = (&a.crate_info.name, &b.crate_info.name);
                if !is_crate_pair_excluded(name_a, name_b, &config.excluded_crate_pairs) {
                    findings.push(clone_finding(a, b, group.similarity));
                }
            }
        }
    }
    findings.sort_by(|a, b| {
        b.similarity
            .unwrap_or(0.0)
            .total_cmp(&a.similarity.unwrap_or(0.0))
    });
    findings
}

fn clone_finding(a: &CrateFuncRef<'_>, b: &CrateFuncRef<'_>, similarity: f64) -> CrossCrateFinding {
    CrossCrateFinding {
        rule: "CC-001".to_string(),
        severity: [CcSeverity::Warning, CcSeverity::Error][usize::from(similarity >= 0.95)],
        crate_a: a.crate_info.name.clone(),
        crate_b: b.crate_info.name.clone(),
        function_a: a.func.function_name.clone(),
        function_b: b.func.function_name.clone(),
        file_a: a.func.file_path.clone(),
        file_b: b.func.file_path.clone(),
        similarity: Some(similarity),
        recommendation: format!(
            "Extract shared function to common crate (similarity: {:.0}%)",
            similarity * 100.0
        ),
    }
}

/// CC-002: Detect functions with the same name but different signatures across crates.
///
/// When two crates define `rms_norm()` with different parameter types or return types,
/// this is an API divergence risk — callers may silently get wrong behavior.
pub(super) fn detect_cc002_api_divergence(
    crate_functions: &[(CrateInfo, Vec<FunctionEntry>)],
    config: &DetectionConfig,
) -> Vec<CrossCrateFinding> {
    // Public functions by name, across the crates.
    let mut by_name: BTreeMap<&str, Vec<CrateFuncRef<'_>>> = BTreeMap::new();
    for function in named_functions(crate_functions, config) {
        let signature = &function.func.signature;
        if signature.contains("pub ") || !signature.starts_with("fn ") {
            let name = &*function.func.function_name;
            by_name.entry(name).or_default().push(function);
        }
    }

    let mut findings = Vec::new();
    for impls in by_name.values() {
        // A name in 3+ crates is a natural polymorphic pattern, not an API divergence risk.
        let crates: HashSet<&str> = impls.iter().map(|f| &*f.crate_info.name).collect();
        if crates.len() != 2 {
            continue;
        }
        for (i, a) in impls.iter().enumerate() {
            let others = impls[i + 1..].iter();
            let divergent = others.filter(|b| can_diverge(a.crate_info, b.crate_info, config));
            findings.extend(divergent.filter_map(|b| divergence_finding(a, b)));
        }
    }
    findings
}

/// Two crates of which one depends on the other. Without a dependency, different signatures
/// are independent design choices.
fn can_diverge(a: &CrateInfo, b: &CrateInfo, config: &DetectionConfig) -> bool {
    let depends = |a: &CrateInfo, b: &CrateInfo| a.cargo_deps.iter().any(|d| d == &b.name);
    a.name != b.name
        && !is_crate_pair_excluded(&a.name, &b.name, &config.excluded_crate_pairs)
        && (depends(a, b) || depends(b, a))
}

/// A finding when the signatures differ and the numbers of parameters are at most one apart.
/// Completely different arities are independent APIs, not divergence.
fn divergence_finding(a: &CrateFuncRef<'_>, b: &CrateFuncRef<'_>) -> Option<CrossCrateFinding> {
    let [sig_a, sig_b] = [a, b].map(|f| normalize_signature(&f.func.signature));
    let arity_gap = count_signature_params(&sig_a).abs_diff(count_signature_params(&sig_b));
    (arity_gap <= 1 && sig_a != sig_b).then(|| CrossCrateFinding {
        rule: "CC-002".to_string(),
        severity: CcSeverity::Warning,
        crate_a: a.crate_info.name.clone(),
        crate_b: b.crate_info.name.clone(),
        function_a: a.func.function_name.clone(),
        function_b: b.func.function_name.clone(),
        file_a: a.func.file_path.clone(),
        file_b: b.func.file_path.clone(),
        similarity: None,
        recommendation: format!(
            "Align signatures: '{}' vs '{}'",
            a.func.signature, b.func.signature
        ),
    })
}

/// Count parameters in a normalized signature.
fn count_signature_params(sig: &str) -> usize {
    if let Some(start) = sig.find('(') {
        if let Some(end) = sig.rfind(')') {
            let inner = sig[start + 1..end].trim();
            if inner.is_empty() {
                return 0;
            }
            // Handle &self, &mut self
            let params: Vec<&str> = inner.split(',').collect();
            return params
                .iter()
                .filter(|p| {
                    let t = p.trim();
                    t != "&self" && t != "&mut self" && t != "self" && t != "mut self"
                })
                .count();
        }
    }
    0
}

/// Normalize a function signature for comparison.
/// Strips `pub`, `async`, visibility modifiers, and normalizes whitespace.
pub(super) fn normalize_signature(sig: &str) -> String {
    let mut s = sig.to_string();
    // Strip visibility
    for prefix in &["pub(crate) ", "pub(super) ", "pub "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
        }
    }
    // Strip async
    if let Some(rest) = s.strip_prefix("async ") {
        s = rest.to_string();
    }
    // Normalize whitespace
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
