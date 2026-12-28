#![cfg_attr(coverage_nightly, coverage(off))]
//! Quality refactoring engine
//! Toyota Way: Continuous improvement through systematic refactoring

#[cfg(test)]
use super::QualityProfile;
use super::{QddResult, RefactorSpec};
use anyhow::{anyhow, Result};

/// Quality-focused refactoring engine
pub struct QualityRefactoringEngine {}

// --- Method implementations split into include files ---

include!("refactor_engine.rs");
include!("refactor_tests.rs");
