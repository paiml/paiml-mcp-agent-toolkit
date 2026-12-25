// Tests for defect prediction helpers
// Included from defect_prediction_helpers.rs - shares parent module scope

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
 use crate::cli::handlers::defect_prediction_handler::DefectPredictionConfig;     fn strip_ansi(s: &str) -> String {
        let re = regex::Regex::new(r"\x1b\[[0-9;]*m").unwrap();
        re.replace_all(s, "").to_string()
    }

    // ==================== Config Tests ====================


    // ==================== Complexity Calculation Tests ====================








    // ==================== Churn Score Tests ====================





    // ==================== File Metrics Collection Tests ====================




    // ==================== Helper Function Tests ====================







    // ==================== Analysis Result Tests ====================


    // ==================== Risk Distribution Struct Tests ====================


    // Continued in defect_prediction_tests_part2.rs
}

