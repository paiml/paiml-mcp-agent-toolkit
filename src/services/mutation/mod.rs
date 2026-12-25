#![cfg_attr(coverage_nightly, coverage(off))]
//! Mutation testing engine for PMAT
//!
//! AST-based mutation testing and fuzzing system for language-agnostic
//! test suite quality evaluation.

#![allow(ambiguous_glob_reexports)]

pub mod cargo_mutants_wrapper;
pub mod distributed;
pub mod engine;
pub mod executor;
pub mod guard;
pub mod json_parser; // Sprint 70: cargo-mutants JSON parser
pub mod language;
pub mod ml_predictor;
pub mod operators;
pub mod rust_adapter;
pub mod temp_file;
pub mod types;
pub mod worker_monitor; // Sprint 70: cargo-mutants subprocess wrapper

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod advanced_operators_tests;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod coverage_tests;

pub use distributed::*;
pub use engine::*;
pub use executor::*;
pub use guard::*;
pub use language::*;
pub use operators::*;
pub use rust_adapter::*;
pub use temp_file::*;
pub use types::*;
pub use worker_monitor::*;
