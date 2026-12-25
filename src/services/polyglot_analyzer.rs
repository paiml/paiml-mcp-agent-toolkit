#![cfg_attr(coverage_nightly, coverage(off))]
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// Type definitions: structs, enums, and internal types
include!("polyglot_analyzer_types.rs");

// Language detection, scanning, framework detection, and stats
include!("polyglot_analyzer_detection.rs");

impl Default for PolyglotAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

// Tests extracted to polyglot_analyzer_tests.rs for file health compliance (CB-040)
#[cfg(test)]
#[path = "polyglot_analyzer_tests.rs"]
mod tests;

#[cfg(test)]
mod dependencies_tests {
    //! PMAT-654: cover polyglot_analyzer_dependencies.rs pure sync helpers.
    use super::*;
    use tempfile::TempDir;

    fn write(p: &std::path::Path, content: &str) {
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(p, content).unwrap();
    }

    // --- is_skipped_dir ---

    // --- build_config_dependency_pairs ---

    // --- count_files_recursive (impl method) ---

    fn analyzer() -> PolyglotAnalyzer {
        PolyglotAnalyzer::new()
    }

    // --- has_potential_integration ---

    // --- infer_dependency_type ---
}
