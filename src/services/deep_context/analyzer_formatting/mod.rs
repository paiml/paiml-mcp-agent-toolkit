// DeepContextAnalyzer formatting methods - extracted for file health (CB-040)
// Split into semantic submodules for maintainability
//
// The DeepContextAnalyzer struct is defined in the parent module (deep_context/mod.rs)
// and these submodules add formatting impl blocks to it.

#[cfg(test)]
mod analysis_sections_tests;
mod sarif;

use super::{AnalysisResults, DeepContext, DeepContextAnalyzer};
