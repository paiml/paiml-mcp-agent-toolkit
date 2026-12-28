#![cfg_attr(coverage_nightly, coverage(off))]
// Error types for pmat repo-score

use thiserror::Error;

#[derive(Error, Debug)]
/// Error variants for repo score operations.
pub enum RepoScoreError {
    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, RepoScoreError>;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_io_error_conversion() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let repo_err: RepoScoreError = io_err.into();
        let msg = repo_err.to_string();
        assert!(msg.contains("IO error"));
    }

    #[test]
    #[allow(clippy::unnecessary_literal_unwrap)]
    fn test_result_type_ok() {
        let result: Result<i32> = Ok(42);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), 42);
    }
}
