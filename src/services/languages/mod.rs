#![cfg_attr(coverage_nightly, coverage(off))]
//! Language Support Module for PMAT
//!
//! This module provides language detection and analysis capabilities
//! for multiple programming languages.

pub mod antt_lexer;
#[cfg(feature = "shell-ast")]
pub mod bash;
#[cfg(feature = "csharp-ast")]
pub mod csharp;
#[cfg(feature = "go-ast")]
pub mod go;
#[cfg(feature = "java-ast")]
pub mod java;
#[cfg(feature = "kotlin-ast")]
pub mod kotlin;
#[cfg(feature = "lean-ast")]
pub mod lean;
#[cfg(any(feature = "csharp-ast", feature = "java-ast", feature = "kotlin-ast"))]
mod line_scan;
#[cfg(feature = "php-ast")]
pub mod php;
pub mod rattle_lexer;
#[cfg(feature = "swift-ast")]
pub mod swift;
#[cfg(feature = "wasm-ast")]
pub mod wasm;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {}
