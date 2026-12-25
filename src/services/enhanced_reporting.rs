#![allow(unused)]
//! Enhanced Reporting System - Phase 6 Day 14-15
//!
//! Provides a unified reporting framework that consolidates multiple analysis
//! outputs into comprehensive, multi-format reports with visualizations.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tracing::info;

// Core impl: new, generate_report, build_metadata, executive summary, health score

// Section building: build_sections, build_*_section, generate_recommendations

// Visualization creation + format_report + format_as_* methods

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::defect_report::Severity;
    use crate::models::unified_ast::Location;
    use crate::roadmap::Priority;
    use crate::services::deep_context::AnalysisResults;
    use crate::services::defect_report_service::ReportFormat;

    #[test]
    fn test_severity_serde_roundtrip() {
        for s in [
            Severity::Low,
            Severity::Medium,
            Severity::High,
            Severity::Critical,
        ] {
            let json = serde_json::to_string(&s).unwrap();
            let back: Severity = serde_json::from_str(&json).unwrap();
            assert_eq!(std::mem::discriminant(&s), std::mem::discriminant(&back));
        }
    }
}
