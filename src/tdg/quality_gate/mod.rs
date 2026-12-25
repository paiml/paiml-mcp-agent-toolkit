//! Quality Gate System for TDG Enforcement (Sprint 66 Phase 2)
//!
//! This module provides quality gates that can enforce quality standards
//! by detecting regressions, enforcing minimum grades, and validating new files.

mod critical_defect;
mod f_grade;
mod grade;
mod newfile;
mod regression;
mod types;

pub use critical_defect::CriticalDefectGate;
pub use f_grade::FGradeGate;
pub use grade::MinimumGradeGate;
pub use newfile::NewFileGate;
pub use regression::RegressionGate;
pub use types::{GateConfig, GateResult, QualityGate, Severity, Violation, ViolationType};

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
}
