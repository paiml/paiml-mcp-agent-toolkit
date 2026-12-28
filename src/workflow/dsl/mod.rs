#![cfg_attr(coverage_nightly, coverage(off))]

mod compiler;

// Test submodules
mod coverage_tests_compiler;
mod coverage_tests_examples;

// Re-export everything publicly so external code doesn't break
pub use compiler::DslCompiler;

// Re-export parent types used by submodules
use super::*;
