/// CB-2130..CB-2133: dev/test build & runtime memory hygiene checks (GH #2151).
fn build_dev_ram_hygiene_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) -> Vec<ComplianceCheck> {
    use super::check_dev_ram_hygiene as ram;

    vec![
        filter_check_by_config(
            ram::check_dev_ram_dwarf_hygiene(project_path),
            "cb-2130",
            comply_config,
        ),
        filter_check_by_config(
            ram::check_dev_ram_codegen_hygiene(project_path),
            "cb-2131",
            comply_config,
        ),
        filter_check_by_config(
            ram::check_dev_ram_ci_parity(project_path),
            "cb-2132",
            comply_config,
        ),
        filter_check_by_config(
            ram::check_dev_ram_fixture_hygiene(project_path),
            "cb-2133",
            comply_config,
        ),
    ]
}
