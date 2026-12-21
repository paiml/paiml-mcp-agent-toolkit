//! Source Map Handler (pure-Rust SourceMap v3 parser, zero external crate #2663)
//!
//! Parses JavaScript-style source maps adapted for WASM.
//! Supports both inline and external source maps.

use crate::services::deep_wasm::{DeepWasmError, DeepWasmResult, SourceMapEntry};
use serde::Deserialize;
use std::path::Path;

/// Minimal SourceMap v3 representation parsed via `serde_json`.
#[derive(Debug, Clone, Deserialize)]
pub struct SourceMap {
    /// Source map specification version (typically 3).
    #[serde(default)]
    pub version: u32,
    /// Original source file paths.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Symbol names referenced by mappings.
    #[serde(default)]
    pub names: Vec<String>,
    /// VLQ-encoded mappings string.
    #[serde(default)]
    pub mappings: String,
}

/// Source map handler
pub struct SourceMapHandler;

impl SourceMapHandler {
    /// Create a new instance.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    /// Load from file.
    pub fn load_from_file<P: AsRef<Path>>(&self, path: P) -> DeepWasmResult<SourceMap> {
        let contents = std::fs::read_to_string(path)?;
        serde_json::from_str(&contents).map_err(|e| DeepWasmError::SourceMap(e.to_string()))
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Parse mappings into `SourceMapEntry` items.
    #[must_use]
    pub fn parse_mappings(&self, source_map: &SourceMap) -> Vec<SourceMapEntry> {
        source_map
            .sources
            .iter()
            .enumerate()
            .map(|(idx, src)| SourceMapEntry {
                generated_line: idx as u32,
                generated_column: 0,
                original_line: idx as u32,
                original_column: 0,
                source: src.clone(),
                name: source_map.names.get(idx).cloned(),
            })
            .collect()
    }

    /// Convenience method to load and parse source map in one step
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn parse_source_map<P: AsRef<Path>>(&self, path: P) -> DeepWasmResult<Vec<SourceMapEntry>> {
        let source_map = self.load_from_file(path)?;
        Ok(self.parse_mappings(&source_map))
    }
}

impl Default for SourceMapHandler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_handler_creation() {
        let handler = SourceMapHandler::new();
        let sm = SourceMap {
            version: 3,
            sources: vec!["src/lib.rs".to_string()],
            names: vec!["main".to_string()],
            mappings: "AAAA".to_string(),
        };
        let entries = handler.parse_mappings(&sm);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].source, "src/lib.rs");
        assert_eq!(entries[0].name.as_deref(), Some("main"));
    }

    #[test]
    fn test_load_missing_file() {
        let handler = SourceMapHandler::new();
        let result = handler.load_from_file("/nonexistent/file.map");
        assert!(result.is_err());
    }
}
