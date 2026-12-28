// CB-304 builder. Included from check.rs — no `use` imports here.

/// CB-304: is there dead code that the baseline does not have? A switched-off rule measures nothing.
fn build_dead_code_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
    selected: &[String],
) -> Vec<ComplianceCheck> {
    let check = match comply_config.is_check_enabled("cb-304") {
        true => check_dead_code(project_path, selected),
        false => ComplianceCheck {
            name: "CB-304: Dead Code".into(),
            status: CheckStatus::Skip,
            message: "switched off".into(),
            severity: Severity::Info,
        },
    };
    vec![filter_check_by_config(check, "cb-304", comply_config)]
}
