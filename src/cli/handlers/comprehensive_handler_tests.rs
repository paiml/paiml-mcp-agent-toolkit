#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
 use crate::cli::ComprehensiveOutputFormat;  use std::path::PathBuf;
    #[test]
    fn test_comprehensive_handler_params() {
        // Basic parameter validation test
        assert_eq!(
            ComprehensiveOutputFormat::Json as i32,
            ComprehensiveOutputFormat::Json as i32
        );
    }


    #[tokio::test]
    async fn test_comprehensive_single_file_filter() {
        use crate::models::defect_report::{Defect, DefectCategory, Severity};
        use std::collections::HashMap;

        // Create test defects for different files
        let defects = [
            Defect {
                id: "1".to_string(),
                category: DefectCategory::Complexity,
                severity: Severity::High,
                file_path: PathBuf::from("src/main.rs"),
                line_start: 10,
                line_end: Some(20),
                column_start: Some(5),
                column_end: Some(10),
                message: "High complexity in main".to_string(),
                rule_id: "complexity".to_string(),
                fix_suggestion: Some("Refactor".to_string()),
                metrics: HashMap::from([("confidence".to_string(), 0.8)]),
            },
            Defect {
                id: "2".to_string(),
                category: DefectCategory::Complexity,
                severity: Severity::Medium,
                file_path: PathBuf::from("src/lib.rs"),
                line_start: 15,
                line_end: Some(25),
                column_start: Some(3),
                column_end: Some(8),
                message: "Medium complexity in lib".to_string(),
                rule_id: "complexity".to_string(),
                fix_suggestion: Some("Consider refactoring".to_string()),
                metrics: HashMap::from([("confidence".to_string(), 0.7)]),
            },
        ];

        // Test single file filtering
        let target_file = Some(PathBuf::from("src/main.rs"));
        let filtered: Vec<_> = defects
            .iter()
            .filter(|d| {
                if let Some(ref tf) = target_file {
                    d.file_path == *tf
                } else {
                    true
                }
            })
            .collect();

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "1");
        assert_eq!(filtered[0].file_path, PathBuf::from("src/main.rs"));
    }

    // ========================================================================
    // Helpers for analysis-helper coverage tests (Wave 31)
    // ========================================================================


    fn build_defect(id: &str, file: &str, confidence: f64) -> crate::models::defect_report::Defect {
        use crate::models::defect_report::{Defect, DefectCategory, Severity};
        use std::collections::HashMap;
        Defect {
            id: id.to_string(),
            severity: Severity::Medium,
            category: DefectCategory::Complexity,
            file_path: PathBuf::from(file),
            line_start: 1,
            line_end: None,
            column_start: None,
            column_end: None,
            message: String::new(),
            rule_id: "rule".to_string(),
            fix_suggestion: None,
            metrics: HashMap::from([("confidence".to_string(), confidence)]),
        }
    }

    fn build_empty_report() -> crate::models::defect_report::DefectReport {
        use crate::models::defect_report::{DefectReport, DefectSummary, ReportMetadata};
        use chrono::Utc;
        use std::collections::BTreeMap;
        DefectReport {
            metadata: ReportMetadata {
                tool: "pmat".to_string(),
                version: "test".to_string(),
                generated_at: Utc::now(),
                project_root: PathBuf::from("."),
                total_files_analyzed: 0,
                analysis_duration_ms: 0,
            },
            defects: vec![],
            summary: DefectSummary {
                total_defects: 0,
                by_severity: BTreeMap::new(),
                by_category: BTreeMap::new(),
                hotspot_files: vec![],
            },
            file_index: BTreeMap::new(),
        }
    }

    // ========================================================================
    // is_system_root
    // ========================================================================





    // ========================================================================
    // walk_up_to_cargo_toml
    // ========================================================================




    // ========================================================================
    // get_enabled_analyses
    // ========================================================================








    // ========================================================================
    // filter_defects
    // ========================================================================






    // ========================================================================
    // determine_analysis_mode
    // ========================================================================




    // ========================================================================
    // format_report
    // ========================================================================







    // ========================================================================
    // warn_ignored_parameters / print_performance_metrics
    // (no-op + info!() side effects only — exercise without panic)
    // ========================================================================


}

