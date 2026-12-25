#![cfg_attr(coverage_nightly, coverage(off))]
//! Core types for PMAT-REPORT-V1 Universal Rich Reporting
//!
//! Implements the Unified Finding and Report structures per specification.
//! Toyota Way: Mieruka (Visual Management) - all findings include visual indicators

// Severity, AndonStatus, TrendDirection enums with impls

// SourceLocation, FixSuggestion, Finding, FindingCluster,
// CodeCommunity, AnomalyPoint, MetricTrend structs

// RichReport struct and impl

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use crate::contracts::OutputFormat;
    use crate::models::defect_report::Severity;
    include!("types_tests.rs");
}
