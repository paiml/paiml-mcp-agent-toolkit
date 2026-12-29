// Agent iteration and evidence checks: CB-1405 through CB-1408
// Included from check.rs
//
// Spec: docs/specifications/components/agent-integration.md

/// CB-1405: Contract References Present
///
/// Checks that work contracts have research references (arXiv, spec sections,
/// or oracle links). Contracts without references lack traceability.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_agent_references_present(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1405: Contract References";
    let kinds = ["\"arxiv\"", "\"spec_sections\"", "\"five_whys_id\"", "\"references\""];
    let has_reference = |_: &str, text: &str| kinds.iter().any(|kind| text.contains(kind));
    match count_work_contracts(project_path, name, has_reference) {
        Ok((counted, total)) => ComplianceCheck::pass(
            name,
            format!("{counted}/{total} contract(s) have references (arXiv, spec, five-whys)"),
        ),
        Err(nothing) => nothing,
    }
}

/// CB-1406: Chain-of-Thought Audit Trail
///
/// Checks that work contracts have chain-of-thought entries. The audit trail
/// documents decision history for future inspection.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_agent_chain_of_thought(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1406: Chain-of-Thought Audit";
    // At least one entry
    let has_thoughts = |_: &str, text: &str| {
        text.contains("\"chain_of_thought\"")
            && !text.contains("\"chain_of_thought\": []")
            && !text.contains("\"chain_of_thought\":[]")
    };
    match count_work_contracts(project_path, name, has_thoughts) {
        Ok((counted, total)) => ComplianceCheck::pass(
            name,
            format!("{counted}/{total} contract(s) have chain-of-thought audit trail"),
        ),
        Err(nothing) => nothing,
    }
}

/// CB-1407: Five Whys Linked for Defects
///
/// For work contracts related to defects (status=blocked, or tagged as bug/fix),
/// checks that a five_whys_id reference exists in the contract references.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_agent_five_whys_linked(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1407: Five Whys Linked";
    let Some(contracts) = work_contract_texts(project_path) else {
        return ComplianceCheck::skip(name, "No .pmat-work/ directory found");
    };

    let is_defect = |text: &&str| {
        ["\"bug\"", "\"fix\"", "\"defect\"", "\"blocked\""]
            .iter()
            .any(|word| text.contains(word))
    };
    let texts = contracts.iter().filter_map(|(_, text)| text.as_deref());
    let defects: Vec<&str> = texts.filter(is_defect).collect();
    let linked = defects
        .iter()
        .filter(|text| text.contains("\"five_whys_id\""))
        .count();

    if defects.is_empty() {
        ComplianceCheck::pass(name, "No defect-related contracts found (check N/A)")
    } else if linked == defects.len() {
        ComplianceCheck::pass(
            name,
            format!(
                "{linked}/{} defect contract(s) have five_whys_id reference",
                defects.len()
            ),
        )
    } else {
        ComplianceCheck::warn(
            name,
            format!(
                "{}/{} defect contract(s) lack five_whys_id — use pmat five-whys for root cause",
                defects.len() - linked,
                defects.len()
            ),
        )
    }
}

/// CB-1408: Agent Evidence Executability
///
/// Checks that work contracts have valid evidence mechanisms — either
/// "evidence": "command" strings (DbC v5.0 spec format) or
/// "falsification_method": "MethodName" (Popperian claims format).
/// Contracts with placeholder-only evidence are flagged.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_agent_evidence_executable(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1408: Agent Evidence Executable";
    let Some(contracts) = work_contract_texts(project_path) else {
        return ComplianceCheck::skip(name, "No .pmat-work/ directory found");
    };
    if contracts.is_empty() {
        return ComplianceCheck::skip(name, "No work contracts found");
    }
    let readable = contracts.iter().filter_map(|(id, text)| Some((id, text.as_deref()?)));
    let (with, without): (Vec<_>, Vec<_>) =
        readable.partition(|(_, text)| has_executable_evidence(text));
    if without.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!(
                "{}/{} contract(s) have valid evidence mechanisms (falsification methods or commands)",
                with.len(),
                contracts.len()
            ),
        );
    }
    let first_five: Vec<&str> = without.iter().take(5).map(|(id, _)| id.as_str()).collect();
    ComplianceCheck::fail(
        name,
        format!(
            "{} contract(s) lack valid evidence: {}",
            without.len(),
            first_five.join(", ")
        ),
    )
}

/// Whether a contract names a falsification method or a command, not a placeholder.
fn has_executable_evidence(contract: &str) -> bool {
    const METHODS: [&str; 14] = [
        "ManifestIntegrity",
        "MetaFalsification",
        "CoverageGaming",
        "DifferentialCoverage",
        "AbsoluteCoverage",
        "TdgRegression",
        "ComplexityRegression",
        "FileSizeRegression",
        "SpecQuality",
        "GitHubSync",
        "SupplyChainIntegrity",
        "SatdRegression",
        "DeadCodeRegression",
        "UnwrapRegression",
    ];
    const PLACEHOLDERS: [&str; 4] = ["TODO", "FIXME", "placeholder", "TBD"];
    let is_filled = |key: &str| {
        contract.contains(&format!("\"{key}\":")) && !contract.contains(&format!("\"{key}\": \"\""))
    };
    if METHODS.iter().any(|method| contract.contains(method)) || is_filled("falsification_method") {
        return true;
    }
    let is_placeholder = |line: &str| PLACEHOLDERS.iter().any(|word| line.contains(word));
    let mut evidence = contract.lines().filter(|line| line.contains("\"evidence\""));
    is_filled("evidence") && evidence.any(|line| !is_placeholder(line))
}

#[cfg(test)]
mod tests_agent_iteration {
    use super::*;

    // --- CB-1408 tests ---

    #[test]
    fn test_cb1408_skip_no_work_dir() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let result = check_agent_evidence_executable(tmp.path());
        assert_eq!(result.status, CheckStatus::Skip);
    }

    #[test]
    fn test_cb1408_pass_with_falsification_methods() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let work_dir = tmp.path().join(".pmat-work").join("PMAT-006");
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::write(
            work_dir.join("contract.json"),
            r#"{"claims": [{"falsification_method": "ManifestIntegrity"},
                           {"falsification_method": "AbsoluteCoverage"}]}"#,
        )
        .unwrap();
        let result = check_agent_evidence_executable(tmp.path());
        assert_eq!(result.status, CheckStatus::Pass);
        assert!(result.message.contains("1/1"));
    }

    #[test]
    fn test_cb1408_pass_with_evidence_commands() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let work_dir = tmp.path().join(".pmat-work").join("PMAT-006b");
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::write(
            work_dir.join("contract.json"),
            r#"{"require": [{"description": "builds", "evidence": "cargo build"}]}"#,
        )
        .unwrap();
        let result = check_agent_evidence_executable(tmp.path());
        assert_eq!(result.status, CheckStatus::Pass);
    }

    #[test]
    fn test_cb1408_fail_no_evidence_or_methods() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let work_dir = tmp.path().join(".pmat-work").join("PMAT-007");
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::write(
            work_dir.join("contract.json"),
            r#"{"title": "No evidence at all", "status": "in_progress"}"#,
        )
        .unwrap();
        let result = check_agent_evidence_executable(tmp.path());
        assert_eq!(result.status, CheckStatus::Fail);
        assert!(result.message.contains("lack valid evidence"));
    }

    // --- CB-1405 tests ---

    #[test]
    fn test_cb1405_skip_no_work_dir() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let result = check_agent_references_present(tmp.path());
        assert_eq!(result.status, CheckStatus::Skip);
    }

    #[test]
    fn test_cb1405_pass_with_references() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let work_dir = tmp.path().join(".pmat-work").join("PMAT-012");
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::write(
            work_dir.join("contract.json"),
            r#"{"references": {"arxiv": "2602.22302", "spec_sections": ["§3"]}}"#,
        )
        .unwrap();
        let result = check_agent_references_present(tmp.path());
        assert_eq!(result.status, CheckStatus::Pass);
        assert!(result.message.contains("1/1"));
    }

    // --- CB-1406 tests ---

    #[test]
    fn test_cb1406_skip_no_work_dir() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let result = check_agent_chain_of_thought(tmp.path());
        assert_eq!(result.status, CheckStatus::Skip);
    }

    #[test]
    fn test_cb1406_pass_with_cot() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let work_dir = tmp.path().join(".pmat-work").join("PMAT-013");
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::write(
            work_dir.join("contract.json"),
            r#"{"chain_of_thought": [{"step": "Analyzed root cause", "timestamp": "2026-04-03"}]}"#,
        )
        .unwrap();
        let result = check_agent_chain_of_thought(tmp.path());
        assert_eq!(result.status, CheckStatus::Pass);
        assert!(result.message.contains("1/1"));
    }

    // --- CB-1407 tests ---

    fn check_cb1407_pass(file: &str, content: &str) {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let work_dir = tmp.path().join(".pmat-work").join(file);
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::write(
            work_dir.join("contract.json"),
            content,
        )
        .unwrap();
        let result = check_agent_five_whys_linked(tmp.path());
        assert_eq!(result.status, CheckStatus::Pass);
    }

    #[test]
    fn test_cb1407_pass_no_defects() {
        check_cb1407_pass("PMAT-014", r#"{"title": "New feature", "type": "feature"}"#);
    }

    #[test]
    fn test_cb1407_warn_defect_without_whys() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let work_dir = tmp.path().join(".pmat-work").join("PMAT-015");
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::write(
            work_dir.join("contract.json"),
            r#"{"title": "fix bug", "type": "fix"}"#,
        )
        .unwrap();
        let result = check_agent_five_whys_linked(tmp.path());
        assert_eq!(result.status, CheckStatus::Warn);
    }

    #[test]
    fn test_cb1407_pass_defect_with_whys() {
        check_cb1407_pass("PMAT-016", r#"{"title": "fix bug", "type": "fix",
                "references": {"five_whys_id": "5W-2026-001"}}"#);
    }

}
