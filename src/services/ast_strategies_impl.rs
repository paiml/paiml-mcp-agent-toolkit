// AST parsing strategies for multi-language code analysis.
//
// Uses a strategy pattern with language-specific implementations:
// Rust (syn), TypeScript/JS (swc), Python (regex), C/C++ (tree-sitter), Kotlin (tree-sitter).
//
// C, C++, and Kotlin strategy implementations are in separate include files:
// - ast_strategies_impl_c.rs
// - ast_strategies_impl_cpp.rs
// - ast_strategies_impl_kotlin.rs

include!("ast_strategies_impl_kotlin.rs");
