//! The parts of a work contract that every demo needs.

pub(crate) fn thresholds_stub() -> serde_json::Value {
    serde_json::json!({
        "min_coverage_pct": 95.0,
        "min_per_file_coverage_pct": 95.0,
        "max_tdg_regression": 0.0,
        "max_function_complexity": 20,
        "max_file_lines": 500,
        "min_spec_score": 95,
        "require_github_sync": false,
        "require_spec_update": false,
        "require_roadmap_update": false,
        "block_on_new_satd": false,
        "block_on_new_dead_code": false,
        "require_lint_pass": false
    })
}
