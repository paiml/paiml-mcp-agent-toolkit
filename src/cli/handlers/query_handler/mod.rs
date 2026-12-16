//! Query Handler - Semantic code search for agents (PMAT-470)
//!
//! Provides RAG-powered code search with quality annotations.
//! Designed as a grep replacement for AI agents.

#![cfg_attr(coverage_nightly, coverage(off))]

mod enrichments;
mod formatting;
mod git_history;
pub(crate) mod index_lock;
mod indexing;
mod modes;
mod options;
mod shared_index;

use crate::cli::QueryOutputFormat;
use std::path::{Path, PathBuf};

use enrichments::{apply_all_enrichments, fetch_git_data, merge_raw_results};
use formatting::emit_query_output;
use indexing::{
    backfill_results_source, collect_siblings, emit_index_stats, load_query_index,
    prepare_index_for_mode,
};
use modes::{
    emit_docs_section, handle_coverage_gaps_mode, handle_docs_search,
    handle_extract_candidates_mode, handle_ptx_modes, handle_raw_search_mode,
    handle_suggest_rename_mode, SuggestRenameOptions,
};
use options::apply_files_filter;
use options::{
    apply_post_enrichment_sort, apply_result_filters, build_query_options, effective_limit,
    engine_fetch_limit, MergeContext, QueryProfile,
};

include!("query_execution.rs");

/// `pmat index`: rebuild the local index, or with `publish_shared` write the
/// per-repository base that worktrees read in place.
pub fn run_index(
    project_path: &Path,
    publish_shared: bool,
    max_files: usize,
) -> anyhow::Result<()> {
    if publish_shared {
        return publish_shared_index(project_path);
    }
    let project = project_path.to_path_buf();
    indexing::load_query_index(&project, true, &[], false, max_files)?;
    Ok(())
}

/// Write the shared base for `project_path` and report where it went.
fn publish_shared_index(project_path: &Path) -> anyhow::Result<()> {
    let base = shared_index::shared_base_dir(project_path)
        .ok_or_else(|| anyhow::anyhow!("{} is not in a git repository", project_path.display()))?;
    let written =
        shared_index::publish_index_to_shared(project_path, &base).map_err(anyhow::Error::msg)?;
    println!("Published shared index to {}", written.display());
    Ok(())
}

// Own file, not a `#[cfg(test)]` block inside the include, so no item follows a
// test module inside `query_execution.rs` (clippy::items_after_test_module).
#[cfg(test)]
#[path = "docs_section_gate_tests.rs"]
mod docs_section_gate_tests;

#[cfg(test)]
#[path = "index_lock_tests.rs"]
mod index_lock_tests;

#[cfg(test)]
#[path = "workspace_cache_tests.rs"]
mod workspace_cache_tests;

#[cfg(test)]
mod tests {
    use super::git_history::{
        classify_commit_type, compute_decay_score, compute_impact_risk, format_timestamp,
        parse_git_log,
    };
    use super::options::{FileAnnotation, FileHotspot};
    use super::*;
    use tempfile::TempDir;

    include!("query_tests.rs");
}
