fn build_provable_contract_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) -> Vec<ComplianceCheck> {
    use rayon::prelude::*;
    type CheckTask<'a> = (&'static str, Box<dyn Fn() -> ComplianceCheck + Sync + 'a>);
    let tasks: Vec<CheckTask<'_>> = vec![
        ("cb-1200", Box::new(|| super::check_provable_contracts::check_provable_contracts(project_path))),
        ("cb-1201", Box::new(|| check_pv_lint(project_path, &comply_config.thresholds))),
        ("cb-2118", Box::new(|| check_armed_gates_monotone(project_path))),
        ("cb-1202", Box::new(|| check_contract_coverage(project_path))),
        ("cb-1203", Box::new(|| check_annotation_coverage(project_path))),
        ("cb-1204", Box::new(|| check_build_rs_pipeline(project_path))),
        ("cb-1205", Box::new(|| check_provability_invariant(project_path))),
        ("cb-1206", Box::new(|| check_verification_levels(project_path, &comply_config.thresholds))),
        ("cb-1207", Box::new(|| check_contract_drift(project_path))),
        ("cb-1208", Box::new(|| check_binding_existence(project_path, &comply_config.thresholds))),
        ("cb-1209", Box::new(|| check_contract_trait_enforcement(project_path, &comply_config.thresholds))),
        ("cb-1210", Box::new(|| check_precondition_quality(project_path))),
        ("cb-1211", Box::new(|| check_codegen_fidelity(project_path))),
        ("cb-1214", Box::new(|| check_enforcement_quality(project_path))),
        ("cb-1215", Box::new(|| check_contracts_folder_hygiene(project_path))),
        ("cb-1220", Box::new(|| check_cb1220_ownership_hygiene(project_path))),
        ("cb-1221", Box::new(|| check_cb1221_modularity_violations(project_path))),
        ("cb-1222", Box::new(|| check_concurrency_error_safety_with_config(project_path, Some(comply_config)))),
        ("cb-1225", Box::new(|| check_doc_contract_drift_with_config(project_path, Some(comply_config)))),
        ("cb-1226", Box::new(|| crate::cli::handlers::comply_handlers::rule_actionability::check_cb1226_rule_actionability(project_path, comply_config))),
        ("cb-1227", Box::new(|| check_cb1227_same_lock_deadlock_with_config(project_path, Some(comply_config)))),
        ("cb-1228", Box::new(|| check_cb1228_float_div_zero_with_config(project_path, Some(comply_config)))),
        ("cb-2200", Box::new(|| super::check_shacl::check_shacl_static_safety(project_path))),
        ("cb-2201", Box::new(|| super::check_shacl::check_shacl_artifact_validation(project_path))),
        ("cb-2202", Box::new(|| super::check_shacl::check_shacl_anti_vacuity_determinism(project_path))),
        ("cb-2203", Box::new(|| super::check_shacl::check_shacl_in_process_ontology(project_path))),
    ];
    tasks
        .into_par_iter()
        .map(|(id, run)| filter_check_by_config(run(), id, comply_config))
        .collect()
}

/// CB-1300..CB-1308: contract surface type checks (Component 23) — CLI args, MCP schemas, config drift, sovereign dep versions, anti-leak classification, TUI widgets, WASM FFI, L5 ladder.
fn build_contract_surface_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) -> Vec<ComplianceCheck> {
    vec![
        filter_check_by_config(
            check_cli_arg_contracts(project_path),
            "cb-1300",
            comply_config,
        ),
        filter_check_by_config(
            check_mcp_schema_contracts(project_path),
            "cb-1302",
            comply_config,
        ),
        filter_check_by_config(
            check_config_contracts(project_path),
            "cb-1303",
            comply_config,
        ),
        filter_check_by_config(
            check_sovereign_dep_contracts(project_path),
            "cb-1304",
            comply_config,
        ),
        filter_check_by_config(
            check_contract_surface_classification(project_path),
            "cb-1305",
            comply_config,
        ),
        filter_check_by_config(
            check_tui_widget_contracts(project_path),
            "cb-1306",
            comply_config,
        ),
        filter_check_by_config(
            check_wasm_ffi_contracts(project_path),
            "cb-1307",
            comply_config,
        ),
        filter_check_by_config(
            check_verification_ladder(project_path),
            "cb-1308",
            comply_config,
        ),
    ]
}

/// CB-1400..CB-1410: agent contract-first enforcement (Component 10).
fn build_agent_contract_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) -> Vec<ComplianceCheck> {
    vec![
        filter_check_by_config(
            check_agent_contract_existence(project_path),
            "cb-1400",
            comply_config,
        ),
        filter_check_by_config(
            check_agent_contract_falsifiability(project_path),
            "cb-1401",
            comply_config,
        ),
        filter_check_by_config(
            check_agent_verification_level(project_path),
            "cb-1402",
            comply_config,
        ),
        filter_check_by_config(
            check_assume_guarantee_chain(project_path),
            "cb-1403",
            comply_config,
        ),
        filter_check_by_config(
            check_agent_comply_usage(project_path),
            "cb-1404",
            comply_config,
        ),
        filter_check_by_config(
            check_agent_references_present(project_path),
            "cb-1405",
            comply_config,
        ),
        filter_check_by_config(
            check_agent_chain_of_thought(project_path),
            "cb-1406",
            comply_config,
        ),
        filter_check_by_config(
            check_agent_five_whys_linked(project_path),
            "cb-1407",
            comply_config,
        ),
        filter_check_by_config(
            check_agent_evidence_executable(project_path),
            "cb-1408",
            comply_config,
        ),
        filter_check_by_config(
            check_no_l0_autonomous_code(project_path),
            "cb-1409",
            comply_config,
        ),
        filter_check_by_config(
            check_subagent_contract_composition(project_path),
            "cb-1410",
            comply_config,
        ),
    ]
}

