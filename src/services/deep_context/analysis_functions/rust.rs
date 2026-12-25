#![allow(unused)]
// Rust-specific analysis functions - extracted for file health (CB-040)

use super::metrics::RUST_UNIFIED_CACHE;
use crate::services::unified_rust_analyzer::UnifiedRustAnalyzer;

/// Toyota Way Single Responsibility: Handle Rust file analysis
/// OPTIMIZATION: Uses UnifiedRustAnalyzer to parse file once and extract both AST and complexity
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn analyze_rust_language(
    file_path: &std::path::Path,
) -> anyhow::Result<Vec<crate::services::context::AstItem>> {
    // Use unified analyzer for single-pass parsing
    let analyzer = UnifiedRustAnalyzer::new(file_path.to_path_buf());
    let analysis = analyzer
        .analyze()
        .await
        .map_err(|e| anyhow::anyhow!("Unified Rust analysis failed: {}", e))?;

    // Store complexity metrics in process-global cache for cross-task sharing
    RUST_UNIFIED_CACHE.insert(file_path.to_path_buf(), analysis.file_metrics.clone());

    Ok(analysis.ast_items)
}
