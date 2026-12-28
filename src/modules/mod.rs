#![cfg_attr(coverage_nightly, coverage(off))]
// Modular monolith with compiler-enforced boundaries
// Each module has a public trait interface and private implementation

pub mod analyzer;
pub mod transformer;
pub mod validator;

use thiserror::Error;

#[derive(Debug, Error)]
/// Error variants for module operations.
pub enum ModuleError {
    #[error("Module not found: {0}")]
    NotFound(String),
    #[error("Module initialization failed: {0}")]
    InitFailed(String),
    #[error("Module execution failed: {0}")]
    ExecutionFailed(String),
}
