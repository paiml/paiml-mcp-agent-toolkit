// Toyota Way: Language-Specific AST Strategies
//
// This module contains all language-specific AST parsing strategies,
// consolidating the functionality from individual ast_*.rs files

#[cfg(feature = "c-ast")]
pub mod c;

#[cfg(feature = "cpp-ast")]
pub mod cpp;
