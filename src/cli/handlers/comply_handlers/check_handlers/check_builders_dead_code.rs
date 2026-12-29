// The builder of CB-304 and CB-306. Included from check.rs — no `use` imports here.

/// Runs a check that reads the whole project. A switched-off rule measures nothing.
fn build_unless_switched_off(
    (id, title): RuleDecl,
    comply_config: &crate::models::comply_config::ComplyConfig,
    check: impl Fn() -> ComplianceCheck,
) -> Vec<ComplianceCheck> {
    let check = match comply_config.is_check_enabled(id) {
        true => check(),
        false => ComplianceCheck {
            name: format!("{}: {title}", id.to_uppercase()),
            status: CheckStatus::Skip,
            message: "switched off".into(),
            severity: Severity::Info,
        },
    };
    vec![filter_check_by_config(check, id, comply_config)]
}
