#![cfg_attr(coverage_nightly, coverage(off))]

use std::path::Path;

use anyhow::Result;

use super::classify::analyze_dep;
use super::graph::{analyze_dependency_graph, apply_graph_analysis};
use super::output::{print_pareto_report, print_text_report};
use super::pareto::run_pareto_analysis;
use super::parser::{dependency_edges, parse_cargo_toml};
use super::types::{DepCategory, DepsAuditReport, SortMode};

/// Where every size in this report comes from (GH-2723).
pub(super) const SIZE_SOURCE: &str = "built-in table, not measured in this project";

/// Derive the (total, direct, transitive) headline counts from one population.
///
/// These three used to be computed from three different populations — the
/// analyzed (de-duplicated) direct set, the raw `deps + dev_deps` sum which
/// double-counts a dev-dependency that repeats a regular one, and the Cargo.lock
/// package set — so the report could print a Total *smaller* than its own Direct
/// (116 < 119 on this repo). The invariant `total == direct + transitive` now
/// holds by construction.
pub(super) fn summary_counts(
    direct_analyzed: usize,
    lock_packages: usize,
) -> (usize, usize, usize) {
    let total = lock_packages.max(direct_analyzed);
    (total, direct_analyzed, total - direct_analyzed)
}

/// Handle the deps-audit command
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn handle_deps_audit(
    path: &Path,
    format: &str,
    show_all: bool,
    pareto: bool,
    sort_by: &str,
) -> Result<()> {
    let cargo_toml = path.join("Cargo.toml");
    if !cargo_toml.exists() {
        anyhow::bail!("No Cargo.toml found at {}", path.display());
    }

    let (deps, dev_deps) = parse_cargo_toml(&cargo_toml)?;

    // Parse Cargo.lock for graph analysis
    let (all_packages, edges) = dependency_edges(path)?;
    let direct_dep_names: Vec<String> = deps.iter().map(|(n, _, _)| n.clone()).collect();

    // Build and analyze dependency graph
    let graph_analysis = analyze_dependency_graph(&direct_dep_names, &all_packages, &edges);

    let mut all_deps: Vec<_> = deps
        .iter()
        .map(|(name, version, is_dev)| analyze_dep(name, version, *is_dev))
        .collect();

    // Collect names of regular deps to skip duplicates from dev-deps
    let regular_dep_names: std::collections::HashSet<&str> =
        deps.iter().map(|(n, _, _)| n.as_str()).collect();

    let dev_analyses: Vec<_> = dev_deps
        .iter()
        .filter(|(name, _, _)| !regular_dep_names.contains(name.as_str()))
        .map(|(name, version, _)| analyze_dep(name, version, true))
        .collect();

    all_deps.extend(dev_analyses);

    // Apply graph analysis to populate graph metrics
    apply_graph_analysis(&mut all_deps, &graph_analysis);

    // Sort based on user preference
    let sort_mode = SortMode::parse(sort_by);
    all_deps.sort_by(|a, b| match sort_mode {
        SortMode::Transitive => b.transitive_count.cmp(&a.transitive_count),
        SortMode::Size => b.estimated_size_kb.cmp(&a.estimated_size_kb),
        SortMode::PageRank => b
            .pagerank_score
            .partial_cmp(&a.pagerank_score)
            .unwrap_or(std::cmp::Ordering::Equal),
        SortMode::Name => a.name.cmp(&b.name),
        SortMode::Category => {
            let priority = |cat: DepCategory| match cat {
                DepCategory::Removable => 0,
                DepCategory::Heavy => 1,
                DepCategory::Replaceable => 2,
                DepCategory::DevOnly => 3,
                DepCategory::Core => 4,
                DepCategory::Sovereign => 5,
            };
            priority(a.category).cmp(&priority(b.category))
        }
    });

    // Calculate stats
    let sovereign_count = all_deps
        .iter()
        .filter(|d| d.category == DepCategory::Sovereign)
        .count();
    let replaceable_count = all_deps
        .iter()
        .filter(|d| d.category == DepCategory::Replaceable)
        .count();
    let removable_count = all_deps
        .iter()
        .filter(|d| d.category == DepCategory::Removable)
        .count();
    let heavy_count = all_deps
        .iter()
        .filter(|d| d.category == DepCategory::Heavy)
        .count();
    let orphan_count = all_deps.iter().filter(|d| d.is_orphan).count();
    let bridge_count = all_deps.iter().filter(|d| d.is_bridge).count();
    let estimated_savings: usize = all_deps
        .iter()
        .filter(|d| {
            matches!(
                d.category,
                DepCategory::Removable | DepCategory::Heavy | DepCategory::Replaceable
            )
        })
        .map(|d| d.estimated_size_kb)
        .sum();

    // Top critical deps by PageRank
    let mut top_critical: Vec<(String, f32)> = all_deps
        .iter()
        .filter(|d| d.pagerank_score > 0.0)
        .map(|d| (d.name.clone(), d.pagerank_score))
        .collect();
    top_critical.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    top_critical.truncate(10);

    // Removal candidates: orphan deps that are removable or heavy
    let removal_candidates: Vec<String> = all_deps
        .iter()
        .filter(|d| {
            d.is_orphan && matches!(d.category, DepCategory::Removable | DepCategory::Heavy)
        })
        .map(|d| d.name.clone())
        .collect();

    // Generate recommendations
    let mut recommendations = Vec::new();

    if heavy_count > 0 {
        recommendations.push(format!(
            "Consider removing or replacing the {heavy_count} heavy dependencies. With the removable and \
             replaceable ones that is about {estimated_savings}KB by the built-in table (not measured)."
        ));
    }

    // SWC recommendation
    let swc_deps: Vec<_> = all_deps
        .iter()
        .filter(|d| d.name.starts_with("swc_"))
        .collect();
    if !swc_deps.is_empty() {
        recommendations.push(
            "SWC dependencies are large. Consider using tree-sitter-typescript only.".to_string(),
        );
    }

    // Git2 recommendation
    if all_deps.iter().any(|d| d.name == "git2") {
        recommendations.push(
            "git2 (libgit2) is large. Consider shelling out to `git` CLI instead.".to_string(),
        );
    }

    // Octocrab recommendation
    if all_deps.iter().any(|d| d.name == "octocrab") {
        recommendations.push(
            "octocrab is large. Consider using ureq + serde_json for GitHub API.".to_string(),
        );
    }

    // Graph-based recommendations
    if !removal_candidates.is_empty() {
        recommendations.push(format!(
            "No other package needs these {}, so removing one takes it out of the build: {}",
            removal_candidates.len(),
            removal_candidates
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    // High transitive count warning
    let high_transitive: Vec<_> = all_deps
        .iter()
        .filter(|d| d.transitive_count > 50)
        .collect();
    if !high_transitive.is_empty() {
        let names: Vec<_> = high_transitive
            .iter()
            .map(|d| format!("{}({})", d.name, d.transitive_count))
            .collect();
        recommendations.push(format!(
            "High transitive deps (each brings 50+ deps): {}",
            names.join(", ")
        ));
    }

    // Run Pareto analysis if requested (before consuming all_deps)
    if pareto {
        let pareto_entries = run_pareto_analysis(&all_deps, path);
        match format {
            "json" => println!("{}", serde_json::to_string_pretty(&pareto_entries)?),
            "yaml" => println!("{}", crate::yaml::to_string(&pareto_entries)?),
            _ => print_pareto_report(&pareto_entries),
        }
        return Ok(());
    }

    let (total_count, direct_count, transitive_count) =
        summary_counts(all_deps.len(), all_packages.len());

    let report = DepsAuditReport {
        total_deps: total_count,
        direct_deps: direct_count,
        transitive_deps: transitive_count,
        sovereign_deps: sovereign_count,
        replaceable_deps: replaceable_count,
        removable_deps: removable_count,
        heavy_deps: heavy_count,
        orphan_deps: orphan_count,
        bridge_deps: bridge_count,
        estimated_savings_kb: estimated_savings,
        size_source: SIZE_SOURCE.to_string(),
        dependencies: if show_all {
            all_deps
        } else {
            all_deps
                .into_iter()
                .filter(|d| !matches!(d.category, DepCategory::Core | DepCategory::Sovereign))
                .collect()
        },
        recommendations,
        top_critical,
        removal_candidates,
    };

    match format {
        "json" => {
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        "yaml" => {
            println!("{}", crate::yaml::to_string(&report)?);
        }
        _ => {
            print_text_report(&report, show_all);
        }
    }

    Ok(())
}
