// TDG handlers - extracted for file health (CB-040)
// See handle_analyze_tdg() in tdg_analysis.rs for full documentation.

// Helper utilities: percentile, primary factor identification, filtering

// Output formatting: table, json, markdown, sarif

// Core analysis: single file, multiple files, project

// Main entry point and orchestration

#[cfg(test)]
mod tdg_formatting_tests {
    //! PMAT-649: cover tdg_formatting.rs pure helpers.
    use crate::models::tdg::{TDGComponents, TDGHotspot, TDGScore, TDGSeverity, TDGSummary};

    fn summary_zero() -> TDGSummary {
        TDGSummary {
            total_files: 0,
            critical_files: 0,
            warning_files: 0,
            average_tdg: 0.0,
            p95_tdg: 0.0,
            p99_tdg: 0.0,
            estimated_debt_hours: 0.0,
            hotspots: Vec::new(),
        }
    }

    fn summary_with(total: usize, critical: usize, warning: usize, avg: f64) -> TDGSummary {
        TDGSummary {
            total_files: total,
            critical_files: critical,
            warning_files: warning,
            average_tdg: avg,
            p95_tdg: avg * 1.2,
            p99_tdg: avg * 1.5,
            estimated_debt_hours: 100.0,
            hotspots: Vec::new(),
        }
    }

    fn hotspot(path: &str, tdg: f64) -> TDGHotspot {
        TDGHotspot {
            path: path.to_string(),
            tdg_score: tdg,
            primary_factor: "Complexity".to_string(),
            estimated_hours: 5.0,
        }
    }

    // --- format_empty_results: all 4 format arms ---





    // --- format_output_from_summary dispatches to each format ---





    // --- format_table_output ---





    // --- format_json_output ---



    // --- format_markdown_output ---





    // --- format_sarif_output ---





    // --- format_tdg_single_file_output ---

    fn score_with(value: f64, severity: TDGSeverity) -> TDGScore {
        TDGScore {
            value,
            components: TDGComponents::default(),
            severity,
            percentile: 50.0,
            confidence: 0.8,
        }
    }



}
