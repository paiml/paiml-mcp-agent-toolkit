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
pub mod javascript;
#[cfg(feature = "kotlin-ast")]
pub mod kotlin;
#[cfg(feature = "lean-ast")]
pub mod lean;
#[cfg(any(
    feature = "csharp-ast",
    feature = "java-ast",
    feature = "kotlin-ast",
    feature = "scala-ast"
))]
mod line_text;
#[cfg(feature = "php-ast")]
pub mod php;
pub mod rattle_lexer;
#[cfg(feature = "scala-ast")]
pub mod scala;
#[cfg(feature = "swift-ast")]
pub mod swift;
pub mod typescript;
#[cfg(feature = "wasm-ast")]
pub mod wasm;
