#![cfg_attr(coverage_nightly, coverage(off))]
//! Enhanced error context for better CLI error messages
//!
//! Provides rich error context with file paths, suggestions, and actionable advice.

use std::path::{Path, PathBuf};
use thiserror::Error;

/// Enhanced error with context and suggestions
#[derive(Debug, Error)]
pub enum ContextError {
    #[error("Failed to read {file_path}")]
    FileNotFound {
        file_path: PathBuf,
        suggestions: Vec<String>,
    },
}

impl ContextError {
    /// Format error with full context and suggestions
    ///
    /// CC=4: Match on enum variants
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn format_detailed(&self) -> String {
        match self {
            ContextError::FileNotFound {
                file_path,
                suggestions,
            } => format_file_not_found(file_path, suggestions),
        }
    }
}

/// Format file not found error
///
/// CC=2: Conditional suggestions
fn format_file_not_found(file_path: &Path, suggestions: &[String]) -> String {
    let mut msg = format!(
        "ERROR: Failed to read {}\n  Location: {}\n  Reason: File not found",
        file_path.file_name().unwrap_or_default().to_string_lossy(),
        file_path.display()
    );

    if !suggestions.is_empty() {
        msg.push_str("\n\n  Suggestions:");
        for suggestion in suggestions {
            msg.push_str(&format!("\n  - {}", suggestion));
        }
    }

    msg
}

/// Helper to create file not found error with roadmap suggestions
///
/// CC=1: Simple constructor
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn roadmap_not_found(path: &Path) -> ContextError {
    ContextError::FileNotFound {
        file_path: path.to_path_buf(),
        suggestions: vec![
            "Run 'pmat maintain roadmap' from project root".to_string(),
            "Ensure you're in the correct directory".to_string(),
            "Check if ROADMAP.md exists in your project".to_string(),
        ],
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_roadmap_not_found_error() {
        let path = PathBuf::from("/home/user/project/ROADMAP.md");
        let error = roadmap_not_found(&path);
        let formatted = error.format_detailed();

        assert!(formatted.contains("ROADMAP.md"));
        assert!(formatted.contains("/home/user/project/ROADMAP.md"));
        assert!(formatted.contains("File not found"));
        assert!(formatted.contains("Suggestions:"));
        assert!(formatted.contains("pmat maintain roadmap"));
    }
}
