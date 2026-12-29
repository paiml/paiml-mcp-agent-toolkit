#![cfg_attr(coverage_nightly, coverage(off))]
//! ComputeBrick Pattern Detection for PMAT Compliance
//!
//! Extracted from comply_handlers.rs for file health compliance (CB-040).
//! Contains CB pattern detection functions and check_compute_brick.

mod concurrency_error_safety;
mod contracts_hygiene;
mod dependency_checks;
mod float_div_zero;
mod lean_best_practices;
mod lean_best_practices_extended;
mod lua_best_practices;
mod markdown_best_practices;
mod model_quality;
mod production_rust;
mod quality_checks;
mod rattle_antt_best_practices;
mod rust_best_practices;
mod rust_best_practices_extended;
mod safety_checks;
mod same_lock_deadlock;
mod scala_best_practices;
mod sql_best_practices;
mod stale_paths;
mod types;
mod workspace_registry_deps;
mod yaml_best_practices;

pub use concurrency_error_safety::*;
pub use contracts_hygiene::*;
pub use dependency_checks::*;
pub use float_div_zero::*;
pub use lean_best_practices::*;
pub use lean_best_practices_extended::*;
pub use lua_best_practices::*;
pub use markdown_best_practices::*;
pub use model_quality::*;
pub use quality_checks::*;
pub use rattle_antt_best_practices::*;
pub use rust_best_practices::*;
pub use rust_best_practices_extended::*;
pub use safety_checks::*;
pub use same_lock_deadlock::*;
pub use scala_best_practices::*;
pub use sql_best_practices::*;
pub use stale_paths::*;
pub use types::*;
pub use workspace_registry_deps::*;
pub use yaml_best_practices::*;

#[cfg(test)]
mod rattle_antt_golden_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_part2;
#[cfg(test)]
mod tests_part3;
#[cfg(test)]
mod tests_part4;
#[cfg(test)]
mod tests_part5;
