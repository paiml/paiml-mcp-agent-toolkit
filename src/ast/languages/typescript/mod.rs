#![cfg_attr(coverage_nightly, coverage(off))]
//! TypeScript and JavaScript language AST parsing strategies

mod javascript;
mod strategy;
// swc takes its place when that feature is on
#[cfg(any(test, not(feature = "typescript-ast-swc")))]
pub(crate) mod treesitter_visitor;
#[cfg(feature = "typescript-ast-swc")]
pub(crate) mod visitor;

#[cfg(test)]
mod tests;

pub use javascript::JavaScriptStrategy;
pub use strategy::TypeScriptStrategy;
