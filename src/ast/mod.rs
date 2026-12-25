//! Unified AST module for cross-language code analysis
//!
//! This module consolidates all AST-related functionality into a clean,
//! maintainable architecture following the strategy pattern.

pub mod core;
pub mod languages;

// Re-export core types for backward compatibility
pub use core::{AstDag, Language, NodeFlags, NodeKey, UnifiedAstNode};

// Re-export language strategies
pub use languages::LanguageStrategy;

/// Prelude module for common imports
pub mod prelude {
    pub use super::core::*;
    pub use super::languages::LanguageStrategy;
}
