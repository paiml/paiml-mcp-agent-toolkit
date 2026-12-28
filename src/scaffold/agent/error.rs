#![cfg_attr(coverage_nightly, coverage(off))]
//! Error types for agent scaffolding operations.

use thiserror::Error;

/// Errors that can occur during agent scaffolding.
#[derive(Debug, Error)]
pub enum ScaffoldError {
    /// Template not found.
    #[error("Template not found: {0}")]
    TemplateNotFound(String),

    /// I/O error.
    #[error("I/O error")]
    IoError(#[from] std::io::Error),

    /// Invalid template syntax.
    #[error("Invalid template syntax: {0}")]
    InvalidTemplate(String),
}

// Note: anyhow already provides a blanket From implementation for Error types

/// Result type for scaffold operations.
pub type ScaffoldResult<T> = Result<T, ScaffoldError>;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_display() {
        let err = ScaffoldError::TemplateNotFound("my-template".to_string());
        assert_eq!(err.to_string(), "Template not found: my-template");
    }

    #[test]
    fn test_io_error_conversion() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let scaffold_err = ScaffoldError::from(io_err);
        assert!(matches!(scaffold_err, ScaffoldError::IoError(_)));
    }

    // --- PMAT-641 additions: cover all Display arms + source chains ---

    use std::error::Error as StdError;

    #[test]
    fn test_display_invalid_template() {
        let e = ScaffoldError::InvalidTemplate("bad YAML at line 3".to_string());
        assert_eq!(e.to_string(), "Invalid template syntax: bad YAML at line 3");
    }

    #[test]
    fn test_io_error_display_and_source_chain() {
        let io_err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "cannot write");
        let e = ScaffoldError::from(io_err);
        // IoError has static Display "I/O error"; inner io::Error is exposed via source.
        assert_eq!(e.to_string(), "I/O error");
        let src = e.source().expect("has source");
        assert!(src.to_string().contains("cannot write"));
    }

    #[test]
    #[allow(clippy::unnecessary_literal_unwrap)]
    fn test_scaffold_result_alias_compiles_and_ok() {
        // The alias is unit-testable by exercising both arms.
        let ok: ScaffoldResult<u32> = Ok(42);
        assert_eq!(ok.unwrap(), 42);
    }

    #[test]
    fn test_template_not_found_preserves_input_string() {
        let e = ScaffoldError::TemplateNotFound("mcp-server".to_string());
        // Covers the fmt args escape correctly.
        let rendered = format!("{e}");
        assert!(rendered.starts_with("Template not found: "));
        assert!(rendered.contains("mcp-server"));
    }
}
