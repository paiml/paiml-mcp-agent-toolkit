// Compliance check logic - handle_check and individual check functions
//
// This is the core compliance checking module, containing handle_check
// and basic check_* functions (version, config, hooks, quality, CB patterns).

use super::active_contracts::{count_work_contracts, work_contract_texts};
use super::check_provable_contracts::has_contract_yamls;
use crate::cli::commands::ComplyOutputFormat;
use crate::cli::handlers::comply_cb_detect::{
    detect_bricks_without_assertions, detect_cb001_wgsl_no_bounds_check,
    detect_cb002_wgsl_barrier_divergence, detect_cb020_unsafe_without_safety,
    detect_cb021_simd_without_target_feature, detect_cb120_nan_unsafe_comparison,
    detect_cb121_lock_poisoning, detect_cb122_serde_safety, detect_cb123_undocumented_ignore,
    detect_cb124_coverage_threshold, detect_cb125_coverage_exclusion_gaming,
    detect_cb126_slow_tests, detect_cb127_slow_coverage, detect_profiler_anomalies,
};
use crate::models::comply_config::{ComplyThresholds, PmatYamlConfig};
use anyhow::Result;
use jiff::Timestamp;
use std::fs;
use std::path::Path;

use super::check_best_practices::{
    check_agent_context_adoption, check_cb1220_ownership_hygiene,
    check_cb1221_modularity_violations, check_cb1227_same_lock_deadlock_with_config,
    check_cb1228_float_div_zero_with_config, check_concurrency_error_safety_with_config,
    check_contracts_folder_hygiene, check_custom_scores, check_doc_contract_drift_with_config,
    check_lean_best_practices_with_config, check_lean_verify_workspace,
    check_lua_best_practices_with_config, check_markdown_best_practices_with_config,
    check_model_quality_with_config, check_rattle_antt_best_practices_with_config,
    check_rust_best_practices_with_config, check_scala_best_practices_with_config,
    check_shell_makefile_quality, check_sql_best_practices_with_config, check_tdg_grade_gate,
    check_yaml_best_practices_with_config,
};
use super::check_commented_code::check_commented_out_code;
use super::check_dead_code::check_dead_code;
use super::check_duplicates::check_duplicates;
use super::check_extended::{
    check_dependency_count, check_edd_compliance, check_file_health, check_golden_trace_drift,
    check_muda_waste_score, check_paiml_deps_workspace, check_reproducibility_level,
    check_sovereign_stack_patterns, check_workspace_member_registry_deps,
};
use super::check_mono_spec::{
    check_memory_profiling, check_mono_spec_structure, check_swe_ci_evoscore,
};
use super::types::*;

/// Check project compliance with current PMAT version.
///
/// Read-only by construction: nothing on this path writes into the project
/// being audited. It used to end with `update_last_check_timestamp`, which
/// CREATED `.pmat/project.toml` (and the `.pmat/` directory) in a tree that had
/// neither — so the audit manufactured the pin it reported one run later
/// (#939). Recording a project's pinned version is `pmat comply init`'s job.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) async fn handle_check(
    project_path: &Path,
    strict: bool,
    failures_only: bool,
    format: ComplyOutputFormat,
    selected: &[String],
    github_snapshot: Option<&Path>,
) -> Result<()> {
    handle_check_with_options(
        project_path,
        strict,
        failures_only,
        format,
        selected,
        github_snapshot,
        false,
    )
    .await
}

fn effective_selected_checks(selected: &[String], verify_lean: bool) -> Vec<String> {
    if !verify_lean || selected.is_empty() {
        return selected.to_vec();
    }
    let mut s = selected.to_vec();
    if !s.iter().any(|id| id.eq_ignore_ascii_case("CB-1059-VERIFY")) {
        s.push("CB-1059-VERIFY".to_string());
    }
    s
}

pub(crate) async fn handle_check_with_options(
    project_path: &Path,
    strict: bool,
    failures_only: bool,
    format: ComplyOutputFormat,
    selected: &[String],
    github_snapshot: Option<&Path>,
    verify_lean: bool,
) -> Result<()> {
    let overrides = CheckOverrides {
        github_snapshot: github_snapshot.map(Path::to_path_buf),
        selected: selected.to_vec(),
        verify_lean,
    };
    let mut report = compute_compliance_report_with(project_path, &overrides)?;
    // PMAT-718: before `failures_only`, so a deselected rule cannot be retained
    // as a failure, and before the summary is re-tallied.
    let effective_selected = effective_selected_checks(selected, verify_lean);
    select_checks(&mut report.checks, &effective_selected)?;
    report.summary = CheckSummary::tally(&report.checks);
    report.is_compliant = report.checks.iter().all(|c| c.status != CheckStatus::Fail);
    if failures_only {
        retain_blocking_checks(&mut report, strict);
    }

    output_compliance_report(&report, format, project_path)?;

    apply_exit_policy(&report, strict)
}

/// The id a rule is selected by: the `CB-NNN` prefix of its name, or the whole
/// name for a check that has no CB id (`Version Currency`, `Git Hooks`, …).
///
/// PMAT-718 (goal-mode.md §7.2, prerequisite P1).
pub(crate) fn check_id(name: &str) -> &str {
    name.split_once(": ").map_or(name, |(id, _)| id)
}

/// Restrict a report to the ids in `selected`.
///
/// PMAT-718 (goal-mode.md §7.2, prerequisite P1). An EMPTY selection means "no
/// `--checks` was given" and selects everything, so every existing caller is
/// unaffected.
///
/// Two properties the spec requires, and neither is decoration:
///
/// * a DESELECTED check reports `Skip`, never disappears. An absent check and a
///   skipped check must not look alike, or a shrinking roster reads as a
///   shrinking problem — `3 checks, 0 fail` and `166 checks, 0 fail` are not
///   the same claim;
/// * an UNKNOWN id is an ERROR. Silently selecting nothing is how a typo'd gate
///   becomes a green gate — the job asks for `CB-2113`, gets `CB-21I3`, selects
///   no rule, and every remaining check skips into a pass.
///
/// Matching is on the id, so `--checks CB-030` selects `CB-030: O(1) Hooks`;
/// a check with no CB id is selected by its whole name.
pub(crate) fn select_checks(checks: &mut [ComplianceCheck], selected: &[String]) -> Result<()> {
    if selected.is_empty() {
        return Ok(());
    }

    let known: std::collections::HashSet<&str> = checks.iter().map(|c| check_id(&c.name)).collect();
    let unknown: Vec<&str> = selected
        .iter()
        .map(String::as_str)
        .filter(|id| !known.contains(id))
        .collect();
    if !unknown.is_empty() {
        anyhow::bail!(
            "--checks names {} no rule provides: {}. \
             Refusing rather than selecting nothing: a typo that silently selects \
             no rule turns this command into a gate that cannot fail.",
            if unknown.len() == 1 { "an id" } else { "ids" },
            unknown.join(", ")
        );
    }

    for c in checks.iter_mut() {
        if !selected.iter().any(|id| id == check_id(&c.name)) {
            c.status = CheckStatus::Skip;
            if !c.message.starts_with("not selected") {
                c.message = "not selected (--checks)".to_string();
            }
        }
    }
    Ok(())
}

/// Reject an input no compliance verdict can honestly be given for.
///
/// A `debug_assert!` is not a guard in a release build: `comply check -p
/// /does/not/exist` sailed past it, and the first thing that touched the
/// filesystem was `load_or_create_project_config`, which tried to
/// `create_dir_all("/does/not/exist/.pmat")`. That surfaced as "Permission
/// denied (os error 13)" and exit 126 — an error about the wrong thing,
/// pointing at a permissions problem the user does not have.
///
/// A path that exists is not yet a project either. An EMPTY directory came back
/// "Project Version: 3.30.0 / Versions Behind: 0 / Status: COMPLIANT",
/// "154 checks (0 fail)", exit 0 — the same headline check count this
/// repository reports, and a better verdict than this repository gets. Every
/// one of those 154 checks had skipped for want of anything to look at, and
/// `load_or_create_project_config` had meanwhile WRITTEN a `.pmat/` directory
/// into the empty tree to invent the version it then reported as current.
fn guard_analysable_project(project_path: &Path) -> Result<()> {
    if !project_path.exists() {
        anyhow::bail!("Path not found: {}", project_path.display());
    }
    if let Some(reason) = no_project_here(project_path) {
        anyhow::bail!(
            "No project found at {}: {reason} — comply has nothing to check here, and an unmeasured project is not a compliant one",
            project_path.display()
        );
    }
    Ok(())
}

/// THE compliance computation. `comply check` and `comply report` are two
/// renderings of this one result, not two implementations of it.
///
/// `comply report` used to run a five-check stub of its own and finish it with
/// a literal `recommendations: vec![]`, while `comply check` computed that same
/// schema field from the same config a few hundred lines away — so on the very
/// inputs where check returned one and two recommendations, report returned
/// none. Worse, report's five checks contained the only ones that cannot fail,
/// so report answered COMPLIANT on a tree where check had just reported a Fail,
/// and report's JSON was byte-identical for an empty project and a 121-file
/// defect-ridden one bar the timestamp. Both commands now share this function,
/// so there is exactly one answer to give.
/// Inputs a rule takes from the command line rather than from the tree.
///
/// PMAT-722: CB-2115's snapshot file. It is deliberately NOT a `.pmat.yaml`
/// option — a committed fixture path would be a bypass token — so it travels
/// out of band from the config, and the enforcement ledger can see the flag
/// on the invoking line and refuse to credit that run as evidence.
#[derive(Debug, Default, Clone)]
pub(crate) struct CheckOverrides {
    pub github_snapshot: Option<std::path::PathBuf>,
    /// PMAT-1296: the `--checks` selection, so a group that holds no selected
    /// rule is never run. Empty means no `--checks`: every group runs.
    pub selected: Vec<String>,
    /// GH-2859: run `lake build` per discovered Lean package (with Mathlib cache guard).
    pub verify_lean: bool,
}

pub(crate) fn compute_compliance_report(project_path: &Path) -> Result<ComplianceReport> {
    compute_compliance_report_with(project_path, &CheckOverrides::default())
}

pub(crate) fn compute_compliance_report_with(
    project_path: &Path,
    overrides: &CheckOverrides,
) -> Result<ComplianceReport> {
    guard_analysable_project(project_path)?;

    crate::status_eprintln!("Checking PMAT compliance for {}", project_path.display());

    let yaml_config = PmatYamlConfig::load(project_path).unwrap_or_default();
    let comply_config = &yaml_config.comply;
    // An advisory-only rule that a config quietly promotes to `error` would be
    // obeyed in the severity column and ignored in the verdict, which is worse
    // than either honest answer. Refuse the configuration instead.
    super::check_evidence_gates::validate_advisory_only_severities(comply_config)
        .map_err(|e| anyhow::anyhow!(e))?;
    announce_suppressions(project_path, comply_config);

    let (config, version_source) = load_project_config_with_source(project_path)?;
    let project_version = &config.pmat.version;

    let mut checks =
        build_all_compliance_checks(project_path, comply_config, project_version, overrides);
    if overrides.verify_lean {
        checks.push(check_lean_verify_workspace(
            project_path,
            Some(comply_config),
        ));
    }
    Ok(build_compliance_report(
        checks,
        project_version,
        version_source,
    ))
}

/// Why this path holds no project, or `None` if it plausibly does.
///
/// Deliberately permissive — one manifest, one VCS directory or one source file
/// anywhere in the tree is enough. The case being refused is the one where a
/// verdict is pure fabrication: nothing to read, so nothing measured.
fn no_project_here(project_path: &Path) -> Option<String> {
    if project_path.is_file() {
        return None;
    }

    const MANIFESTS: [&str; 12] = [
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
        "setup.py",
        "go.mod",
        "build.sbt",
        "pom.xml",
        "build.gradle",
        "Makefile",
        "lakefile.lean",
        ".pmat.yaml",
        ".git",
    ];
    if MANIFESTS.iter().any(|m| project_path.join(m).exists()) {
        return None;
    }

    // No manifest is not decisive on its own: comply checks Markdown, shell and
    // SQL too. Any file the tool could read counts, `.pmat/` excepted — comply
    // writes that itself, so accepting it would let the command manufacture its
    // own evidence of a project on the second run.
    let mut saw_file = false;
    if let Ok(entries) = std::fs::read_dir(project_path) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == ".pmat" {
                continue;
            }
            saw_file = true;
            break;
        }
    }
    if saw_file {
        return None;
    }

    Some(
        "no manifest (Cargo.toml, package.json, pyproject.toml, go.mod, …), no .git, and no files"
            .to_string(),
    )
}

/// One-shot log summarizing the active `.pmat.yaml` configuration.
fn announce_suppressions(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) {
    let config_path = project_path.join(".pmat.yaml");
    if !config_path.exists() {
        return;
    }
    crate::status_eprintln!("  Using configuration from .pmat.yaml");
    if !comply_config.suppressions.is_empty() {
        crate::status_eprintln!(
            "  {} suppression rule(s) loaded",
            comply_config.suppressions.len()
        );
    }
}

/// The exit code `comply check` will use, and the reason for it.
///
/// Pure, so the policy is testable; `apply_exit_policy` is the only thing that
/// calls `std::process::exit`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ExitPolicy {
    pub(crate) code: i32,
    /// Printed to stderr when the code is not 0. `None` means "nothing to
    /// explain": the run was clean.
    pub(crate) reason: Option<String>,
}

/// Decide the exit code: 0 clean, 1 on failures, 2 on `--strict` with
/// warnings but no failures.
///
/// Two things were wrong here (#945). First, the counts came from
/// `report.checks`, which `--failures-only` has already filtered — so
/// `comply check --strict --failures-only` silently dropped every warning and
/// exited 0 where the same run without `--failures-only` exited 2. The counts
/// now come from `report.summary`, which is tallied before that filter, so a
/// display flag can no longer move the exit code.
///
/// Second, code 2 was silent. A compliant project (`is_compliant: true`,
/// `fail: 0`) exited 2 with nothing anywhere saying why, against a `--help`
/// that promises only "exit with error if non-compliant". The escalation is
/// kept — `--strict` means warnings are errors, and that is the flag's only
/// effect — but it now names itself, its counts, and the code the same run
/// would have produced without the flag.
pub(crate) fn exit_policy(report: &ComplianceReport, strict: bool) -> ExitPolicy {
    let failures = report.summary.fail;
    let warnings = report.summary.warn;

    if !report.is_compliant {
        return ExitPolicy {
            code: 1,
            reason: Some(format!(
                "comply: {failures} check(s) failed -> exit 1 (see the Fail entries above)"
            )),
        };
    }
    if strict && warnings > 0 && failures == 0 {
        return ExitPolicy {
            code: 2,
            reason: Some(format!(
                "comply: the report is COMPLIANT ({failures} failures), but --strict treats \
                 warnings as errors: {warnings} warning(s) -> exit 2. \
                 Exit codes: 0 = no failures and no warnings, 1 = failures, \
                 2 = --strict with warnings only. Without --strict this run exits 0."
            )),
        };
    }
    ExitPolicy {
        code: 0,
        reason: None,
    }
}

/// Narrow the report to the checks that BLOCK, for `--failures-only`.
///
/// This used to keep `Fail` and nothing else, wherever `--strict` was set. But
/// `--strict` is the flag that makes a warning fail the run, so on a tree with
/// 12 warnings and 0 failures, `comply check --failures-only --strict` printed
/// an empty check list and exited 2 — the report showed nothing at all, and the
/// twelve things that caused the exit were the twelve it had just dropped.
///
/// The rule is that `--failures-only` shows everything that contributed to the
/// exit code, which is what `--strict` changes. `summary` is deliberately left
/// alone: it is tallied over every check before this runs, so the counts stay
/// honest about what was measured even when the list is narrowed.
fn retain_blocking_checks(report: &mut ComplianceReport, strict: bool) {
    report.checks.retain(|c| match c.status {
        CheckStatus::Fail => true,
        CheckStatus::Warn => strict,
        CheckStatus::Pass | CheckStatus::Skip => false,
    });
}

/// Apply the report's exit policy, explaining any non-zero code on stderr.
fn apply_exit_policy(report: &ComplianceReport, strict: bool) -> Result<()> {
    let policy = exit_policy(report, strict);
    if let Some(reason) = &policy.reason {
        eprintln!("{reason}");
    }
    if policy.code != 0 {
        std::process::exit(policy.code);
    }
    Ok(())
}

/// One rule a group can emit: its lowercase id and its title, the part of the
/// check name after `CB-NNNN: `.
type RuleDecl = (&'static str, &'static str);

// Generated from the builders' `"cb-NNNN"` literals (PMAT-1296) and their
// `"CB-NNNN: <title>"` names (ONT-11, #1422); the drift tests
// `every_group_declares_every_rule_it_emits` and `every_emitted_rule_carries_its_declared_title`
// keep these equal to what each group emits. `comply check --list` prints them.
const GROUP_IDS_FOUNDATION: &[RuleDecl] = &[
    ("cb-030", "O(1) Hooks"),
    ("cb-031", "Cache Health"),
    ("cb-060", "ComputeBrick Compliance"),
    ("cb-120", "OIP Tarantula Patterns (CB-120 to CB-124)"),
    ("cb-125", "Coverage Quality Patterns (CB-125 to CB-127)"),
    ("cb-040", "File Health"),
    ("cb-300", "Muda Waste Score"),
    ("cb-301", "Reproducibility Level"),
    ("cb-302", "Golden Trace Drift"),
    ("cb-303", "EDD Compliance"),
    ("cb-081", "Dependency Health"),
    ("cb-081-f", "Workspace Member From Registry"),
    ("cb-400", "Shell & Makefile Quality"),
    ("cb-533", "Stale Path References"),
    ("cb-148", "RETIRED — superseded by CB-2110"),
    ("cb-130", "Agent Context Adoption"),
    ("cb-140", "Mono-Spec Structure"),
    ("cb-141", "Memory Profiling"),
    ("cb-142", "SWE-CI EvoScore"),
    ("cb-200", "TDG Grade Gate"),
    // Foundation rules with no CB id: `--checks` selects them by their whole name
    // (`check_id`), so the group must run when one of these names is selected.
    // Their title is that name.
    ("Version Currency", "Version Currency"),
    ("Config Files", "Config Files"),
    ("Git Hooks", "Git Hooks"),
    ("Quality Thresholds", "Quality Thresholds"),
    ("Deprecated Features", "Deprecated Features"),
    ("Cargo.lock Present", "Cargo.lock Present"),
    ("MSRV Defined", "MSRV Defined"),
    ("CI Configured", "CI Configured"),
    ("PAIML Deps Workspace", "PAIML Deps Workspace"),
    ("Sovereign Stack Patterns", "Sovereign Stack Patterns"),
];
const GROUP_IDS_LANGUAGE: &[RuleDecl] = &[
    ("cb-500", "Rust Best Practices (CB-500 to CB-530)"),
    ("cb-600", "Lua Best Practices (CB-600 to CB-619)"),
    ("cb-700", "SQL Best Practices (CB-700 to CB-705)"),
    ("cb-800", "Scala Best Practices (CB-800 to CB-805)"),
    ("cb-900", "Markdown Best Practices (CB-900 to CB-904)"),
    ("cb-950", "YAML Best Practices (CB-950 to CB-954)"),
    ("cb-1000", "MLOps Model Quality (CB-1000 to CB-1008)"),
    ("cb-1050", "Lean 4 Best Practices (CB-1050 to CB-1059)"),
    (
        "cb-1060",
        "Rattle & AnTT Best Practices (CB-1060 to CB-1066)",
    ),
];
const GROUP_IDS_CUSTOM_SCORE: &[RuleDecl] = &[("cb-1100", "Custom Score")];
const GROUP_IDS_PROVABLE_CONTRACTS: &[RuleDecl] = &[
    ("cb-1200", "Provable Contracts"),
    ("cb-1201", "PV Lint"),
    ("cb-1202", "Contract Coverage"),
    ("cb-1203", "Contract Annotations"),
    ("cb-1204", "Build.rs Pipeline"),
    ("cb-1205", "Provability Invariant"),
    ("cb-1206", "Verification Levels"),
    ("cb-1207", "Contract Drift"),
    ("cb-1208", "Binding Existence"),
    ("cb-1209", "Contract Trait Enforcement"),
    ("cb-1210", "Precondition Quality"),
    ("cb-1211", "Codegen Fidelity"),
    ("cb-1214", "Enforcement Quality"),
    ("cb-1215", "Contracts Folder Hygiene"),
    ("cb-1220", "Socio-Technical Ownership"),
    ("cb-1221", "Evolutionary Modularity Violations"),
    ("cb-1222", "Concurrency & Error Safety (LAB)"),
    ("cb-1225", "Doc-Contract Drift (LAB)"),
    ("cb-1226", "Rule Suppression-Rate Actionability (LAB)"),
    ("cb-1227", "Same-Lock Re-Entrant Self-Deadlock (LAB)"),
    (
        "cb-1228",
        "Unguarded Collection-Length Division-by-Zero (LAB)",
    ),
    ("cb-2118", "contracts-armed-gates-monotone"),
    ("cb-2200", "SHACL Static Safety (DX-3)"),
    ("cb-2201", "Repo SHACL Artifact Validation"),
    ("cb-2202", "SHACL Anti-Vacuity & Determinism"),
    ("cb-2203", "In-Process Ontology Parity"),
];
const GROUP_IDS_CONTRACT_SURFACES: &[RuleDecl] = &[
    ("cb-1300", "CLI Arg Contracts"),
    ("cb-1302", "MCP Schema Contracts"),
    ("cb-1303", "Config Contracts"),
    ("cb-1304", "Sovereign Dep Contracts"),
    ("cb-1305", "Contract Surface Classification"),
    ("cb-1306", "TUI Widget Contracts"),
    ("cb-1307", "WASM FFI Contracts"),
    ("cb-1308", "Verification Ladder"),
];
const GROUP_IDS_AGENT_CONTRACTS: &[RuleDecl] = &[
    ("cb-1400", "Agent Contract Existence"),
    ("cb-1401", "Agent Contract Falsifiability"),
    ("cb-1402", "Agent Verification Level"),
    ("cb-1403", "Assume-Guarantee Chain"),
    ("cb-1404", "Agent Comply Usage"),
    ("cb-1405", "Contract References"),
    ("cb-1406", "Chain-of-Thought Audit"),
    ("cb-1407", "Five Whys Linked"),
    ("cb-1408", "Agent Evidence Executable"),
    ("cb-1409", "No L0 Autonomous Code"),
    ("cb-1410", "Sub-Agent Composition"),
];
const GROUP_IDS_COMMIT_ENFORCEMENT: &[RuleDecl] = &[
    ("cb-1320", "README Layout Contract"),
    ("cb-1321", "Dockerfile Contract"),
    ("cb-1322", "SVG Asset Contract"),
    ("cb-1323", "Forjar Config Contract"),
    ("cb-1324", "mdBook Contract"),
    ("cb-1325", "CHANGELOG Contract"),
    ("cb-1326", "Badge Contract"),
    ("cb-1331", "Work Contract Validity"),
    ("cb-1332", "Cache Staleness"),
    ("cb-1333", "Hook Single Writer"),
    ("cb-1334", "Hook Atomic Writes"),
    ("cb-1335", "Hook Determinism"),
    ("cb-1336", "Hook No Injection"),
    ("cb-1337", "Hook Cold-Start Commands"),
    ("cb-1330", "L-Level Ratchet"),
    ("cb-1338", "No Ghost Bindings"),
    ("cb-1339", "No Placeholder Preconditions"),
    ("cb-1340", "Enforcement Penetration"),
    ("cb-1341", "Spec Number Accuracy"),
    ("cb-1343", "Assertion Placement"),
    ("cb-1350", "Differential Obligations"),
    ("cb-1351", "Binding Index Freshness"),
    ("cb-1352", "Assume-Guarantee Chains"),
    ("cb-1353", "A/G Cycle Detection"),
    ("cb-1354", "Contract Query Readiness"),
    ("cb-1342", "Codegen Compiles"),
];
const GROUP_IDS_BINDING_SCOPE: &[RuleDecl] = &[
    ("cb-1600", "Binding Scope Orphan"),
    ("cb-1601", "Binding SHA Drift"),
    ("cb-1602", "Unbind Audit"),
    ("cb-1603", "Inherited Clause Integrity"),
    ("cb-1604", "Postcondition Weakening"),
    ("cb-1605", "Kani Harness Execution"),
    ("cb-1606", "Lean Theorem Linkage"),
    ("cb-1607", "Binding Equation Identifier"),
    ("cb-1608", "Cross-Binding Consistency"),
    ("cb-1609", "Binding YAML Git-Tracked"),
];
const GROUP_IDS_WORK_LADDER: &[RuleDecl] = &[
    ("cb-1610", "Verification Level Parses"),
    ("cb-1611", "Target ≤ Max Attainable"),
    ("cb-1612", "L1 Test Evidence"),
    ("cb-1613", "L3 Falsification Evidence"),
    ("cb-1614", "L4 Kani Evidence"),
    ("cb-1615", "Kani Harness SHA"),
    ("cb-1616", "L5 Lean Proof Zero-Sorry"),
    ("cb-1617", "Downgrade Reason Audit"),
    ("cb-1618", "Level Monotonicity"),
    ("cb-1619", "Achieved Level == Target"),
];
const GROUP_IDS_FALSIFICATION: &[RuleDecl] = &[
    ("cb-1620", "Inherited Roster Coverage"),
    ("cb-1621", "Expected Snapshot Drift"),
    ("cb-1622", "Roster Execution Coverage"),
    ("cb-1623", "No Duplicate ProvableContract Entries"),
    ("cb-1624", "No Manual Deletion of Inherited Entries"),
    ("cb-1625", "Inherited Failure Fatal"),
    ("cb-1626", "Referenced test_id Exists in YAML"),
    ("cb-1627", "Post-bind YAML Drift"),
    ("cb-1628", "Per-run Log Line Emitted"),
    ("cb-1629", "L4 Timeout Gate"),
];
const GROUP_IDS_CODEGEN: &[RuleDecl] = &[
    ("cb-1630", "Contract Codegen Succeeds"),
    ("cb-1631", "Attribute Has Generated Module"),
    ("cb-1632", "Attribute Clause IDs Exist"),
    ("cb-1633", "Manifest SHA Drift"),
    ("cb-1634", "expr Clauses Have binds_to"),
    ("cb-1635", "binds_to Function Actually Modified"),
    ("cb-1636", "Generated Macros Compile (debug + release)"),
    ("cb-1637", "L2+ Public Function Coverage"),
    ("cb-1638", "Generated Modules Git-Tracked"),
    ("cb-1639", "Kani Harnesses Reference Generated Macros"),
];
const GROUP_IDS_COT_PROOF: &[RuleDecl] = &[
    ("cb-1640", "Assumption References Resolve"),
    ("cb-1641", "Step Has Evidence Method"),
    ("cb-1642", "Existing Test Path Resolves"),
    ("cb-1643", "L3+ Steps Have Expr"),
    ("cb-1644", "Agent Run Replayable"),
    ("cb-1645", "Derived YAML Obligations"),
    ("cb-1646", "CoT Derivation SHA"),
    ("cb-1647", "No Orphan CoT Steps"),
    ("cb-1648", "L4 Axiomatic Discharge Bounded"),
    ("cb-1649", "L5 Lean Theorem Mapping"),
];
const GROUP_IDS_MACS: &[RuleDecl] = &[
    ("cb-1650", "Skill Effort Pinned"),
    ("cb-1656", "MCP Manifest Faithful"),
    ("cb-1657", "Doc Model Drift"),
    ("cb-1655", "Canonical Roadmap Fresh"),
    ("cb-1651", "Receipt Provenance Present"),
    ("cb-1653", "Ladder Claim Drift"),
    ("cb-1654", "Refusal Events Acked"),
    ("cb-1658", "CoT Derivation Completeness"),
    ("cb-1663", "AGY Directory Structure"),
    ("cb-1664", "AGY Hooks Schema"),
    ("cb-1665", "AGY Skill Frontmatter"),
    ("cb-1666", "AGY MCP Client Config"),
];
const GROUP_IDS_EVIDENCE: &[RuleDecl] = &[
    ("cb-1700", "Branch Protection"),
    ("cb-1701", "Supply Chain"),
    ("cb-1702", "Review Changeset Size (advisory)"),
    ("cb-1703", "Documented Rule Count"),
];
const GROUP_IDS_GATE_EFFECT: &[RuleDecl] = &[("cb-2100", "Comply Gate Effect")];
const GROUP_IDS_RATCHET: &[RuleDecl] = &[("cb-2102", "Ratchet Baselines")];
const GROUP_IDS_DEAD_CODE: &[RuleDecl] = &[("cb-304", "Dead Code")];
const GROUP_IDS_COMMENTED_CODE: &[RuleDecl] = &[("cb-305", "Commented-Out Code")];
const GROUP_IDS_DUPLICATES: &[RuleDecl] = &[("cb-306", "Copied Functions")];
const GROUP_IDS_DERIVED_FRESH: &[RuleDecl] = &[("cb-2120", "Derived Artifacts Fresh")];
const GROUP_IDS_GATE_SMELLS: &[RuleDecl] = &[
    ("GS-01", "Network Fetch In PR Gate"),
    ("GS-02", "Floating Version"),
    ("GS-07", "No Timeout Or Supersede"),
    ("GS-13", "Hosted Runner In Sovereign Repo"),
    ("GS-03", "Live External Read In PR Job"),
    ("GS-04", "Gate Self-Test On Product Path"),
    ("GS-05", "Roll-Up On Heavy Runner"),
    ("GS-12", "Unreachable Shared Workflow Sha"),
    ("GS-14", "Repo-Global Check On PR Path"),
];
const GROUP_IDS_RUNNER_SMELLS: &[RuleDecl] = &[
    ("RS-01", "No Concurrency Cancel"),
    ("RS-02", "Job Without Timeout"),
    ("RS-03", "Hosted Runner On PR"),
    ("RS-04", "Heavy Suite On Every PR Push"),
    ("RS-05", "pull_request_target Trigger"),
    ("RS-06", "Cargo Without CI Profile"),
    ("RS-07", "Heavy Gate Roll-Up Runner"),
    ("RS-08", "Action Not Pinned To Sha"),
    ("RS-09", "Draft PRs Start CI"),
    ("RS-10", "Too Many PR Workflows"),
    ("RS-11", "Examples Built On PR Path"),
    ("RS-12", "Mutation Outside Nightly"),
];
const GROUP_IDS_COHERENCE: &[RuleDecl] = &[("cb-2101", "Threshold Coherence")];
const GROUP_IDS_TRACEABILITY: &[RuleDecl] = &[("cb-2113", "Commit Traceability")];
const GROUP_IDS_ROADMAP_COHERENCE: &[RuleDecl] = &[("cb-2115", "Roadmap Coherence")];
const GROUP_IDS_TICKET_RELEASE: &[RuleDecl] = &[
    ("cb-2112", "Ticket Linkage"),
    ("cb-2114", "Release Binding"),
];
const GROUP_IDS_SPEC_EPICS: &[RuleDecl] = &[("cb-2110", "Spec Epics")];
const GROUP_IDS_SPEC_REVIEWS: &[RuleDecl] = &[("cb-2111", "Spec Reviews")];
const GROUP_IDS_DEV_RAM_HYGIENE: &[RuleDecl] = &[
    ("cb-2130", "Dev/Test DWARF Hygiene"),
    ("cb-2131", "Dev/Test Codegen & Opt-Level Hygiene"),
    ("cb-2132", "CI-vs-Dev Profile Parity"),
    ("cb-2133", "Test Fixture Memory Hygiene"),
];
const GROUP_IDS_BUILD_PERF: &[RuleDecl] = &[
    ("cb-2134", "Virtual Workspace Missing default-members"),
    (
        "cb-2135",
        "Unconditional Heavy Dep / Test-Lib in Default Build",
    ),
    (
        "cb-2136",
        "Duplicate Proc-Macro / Build-Dependency Major Versions",
    ),
    ("cb-2137", "Production Crate Monolith & Dev -O3"),
    ("cb-2138", "Redundant Multi-Crate build.rs Contract Scans"),
];
const GROUP_IDS_GITHUB_TRIAGE: &[RuleDecl] = &[
    ("cb-2139", "Milestone Naming Convention"),
    ("cb-2140", "Non-Empty Milestone Description"),
    ("cb-2141", "Zero Overdue or Empty Open Milestones"),
    ("cb-2142", "Granular Binary-Cut Milestone Sizing"),
    ("cb-2143", "100% Open Issue & Open PR Milestone Linkage"),
    ("cb-2144", "Canonical Triage Labels, Parent & Backlog Caps"),
    ("cb-2145", "Agent Rule-File Parity & No-Bash-Hooks Policy"),
];
const GROUP_IDS_WASM_BAKED: &[RuleDecl] = &[
    ("cb-2146", "WASM Binary Size & Section Budget Accounting"),
    ("cb-2147", "WASM Baked-Simulation Determinism"),
    (
        "cb-2148",
        "WASM Baked-Simulation Manifest & SHA-256 Integrity",
    ),
    ("cb-2149", "WASM Proposal & Profile Policy Compliance"),
];
const GROUP_IDS_TARANTULA_FAULTS: &[RuleDecl] = &[
    ("cb-2150", "Offline Generated Files Match Generator"),
    ("cb-2151", "CI Gate Jobs Cannot Be Neutered"),
    ("cb-2152", "Workspace Lint Floor Inherited Everywhere"),
    (
        "cb-2153",
        "Untrusted-Input Parsers Deny Unchecked Arithmetic",
    ),
    ("cb-2154", "Feature Matrix Exhaustive & Builds Tests"),
    ("cb-2155", "No Machine-Local Paths in Cargo Configs or WASM"),
    (
        "cb-2157",
        "Executed Red/Green & Anti-Vacuity Falsifier Registry",
    ),
];
const GROUP_IDS_RUST_PERF: &[RuleDecl] = &[
    ("cb-2160", "Release Profile Optimization Hygiene"),
    ("cb-2162", "Actionable Duplicate Majors & Dual-TLS Hygiene"),
];
const GROUP_IDS_RUNNER_CAPABILITIES: &[RuleDecl] =
    &[("cb-2163", "Capability-Only Self-Hosted Runner Labels")];
const GROUP_IDS_STACK_NAMES: &[RuleDecl] = &[("cb-2164", "Current Stack Crate Names")];
// 234 distinct ids across 33 groups; declared in more than one group: none

/// A named compliance-check group, the rule ids it can emit, and the thunk that
/// produces its checks. The ids are known before the group runs (PMAT-1296), so
/// `--checks` can leave a group that holds no selected rule unrun.
type CheckGroup<'a> = (
    &'static str,
    &'static [RuleDecl],
    Box<dyn Fn() -> Vec<ComplianceCheck> + Send + Sync + 'a>,
);

/// Every rule the registry declares, as `(id, group, title)` in declaration
/// order, CB ids upper-cased as `CB-NNNN` and a rule with no CB id under its
/// whole name (ONT-11, #1422). The thunks are built
/// but never run, so listing checks nothing.
pub(crate) fn declared_rules() -> Vec<(String, &'static str, &'static str)> {
    let cfg = crate::models::comply_config::ComplyConfig::default();
    let overrides = CheckOverrides::default();
    compliance_check_groups(Path::new("."), &cfg, "0.0.0", &overrides)
        .into_iter()
        .flat_map(|(group, rules, _)| {
            rules.iter().map(move |(id, title)| {
                let id = if id.starts_with("cb-") {
                    id.to_ascii_uppercase()
                } else {
                    (*id).to_string()
                };
                (id, group, *title)
            })
        })
        .collect()
}

/// `pmat comply check --list`: the rule registry, as JSON (`[{id, group, name}]`)
/// or one rule per line.
pub(crate) fn print_rule_list(format: ComplyOutputFormat) -> Result<()> {
    let rules = declared_rules();
    match format {
        ComplyOutputFormat::Json => {
            let rows: Vec<serde_json::Value> = rules
                .iter()
                .map(
                    |(id, group, name)| serde_json::json!({"id": id, "group": group, "name": name}),
                )
                .collect();
            println!("{}", serde_json::to_string_pretty(&rows)?);
        }
        _ => {
            for (id, group, name) in &rules {
                println!("{id}\t{group}\t{name}");
            }
        }
    }
    Ok(())
}

/// A group that was not run: its declaration index and its not-run rows.
type NotRunGroup = (usize, Vec<ComplianceCheck>);

fn build_all_compliance_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
    project_version: &str,
    overrides: &CheckOverrides,
) -> Vec<ComplianceCheck> {
    run_check_groups(
        compliance_check_groups(project_path, comply_config, project_version, overrides),
        &overrides.selected,
    )
}

/// Every compliance group with the rule ids it can emit (PMAT-1296).
fn compliance_check_groups<'a>(
    project_path: &'a Path,
    comply_config: &'a crate::models::comply_config::ComplyConfig,
    project_version: &'a str,
    overrides: &'a CheckOverrides,
) -> Vec<CheckGroup<'a>> {
    // Data-driven group list: each entry is independent and side-effect-free
    // w.r.t. the others, which lets `run_check_groups` both report live
    // per-group progress AND run the groups concurrently.
    let groups: Vec<CheckGroup> = vec![
        (
            "foundation",
            GROUP_IDS_FOUNDATION,
            Box::new(move || build_foundation_checks(project_path, comply_config, project_version)),
        ),
        (
            "language",
            GROUP_IDS_LANGUAGE,
            Box::new(move || build_language_best_practices(project_path, comply_config)),
        ),
        (
            "custom-score",
            GROUP_IDS_CUSTOM_SCORE,
            Box::new(move || build_custom_score_checks(project_path, comply_config)),
        ),
        (
            "provable-contracts",
            GROUP_IDS_PROVABLE_CONTRACTS,
            Box::new(move || build_provable_contract_checks(project_path, comply_config)),
        ),
        (
            "contract-surfaces",
            GROUP_IDS_CONTRACT_SURFACES,
            Box::new(move || build_contract_surface_checks(project_path, comply_config)),
        ),
        (
            "agent-contracts",
            GROUP_IDS_AGENT_CONTRACTS,
            Box::new(move || build_agent_contract_checks(project_path, comply_config)),
        ),
        (
            "commit-enforcement",
            GROUP_IDS_COMMIT_ENFORCEMENT,
            Box::new(move || build_commit_enforcement_checks(project_path, comply_config)),
        ),
        (
            "binding-scope",
            GROUP_IDS_BINDING_SCOPE,
            Box::new(move || build_binding_scope_checks(project_path, comply_config)),
        ),
        (
            "work-ladder",
            GROUP_IDS_WORK_LADDER,
            Box::new(move || build_work_ladder_checks(project_path, comply_config)),
        ),
        (
            "falsification",
            GROUP_IDS_FALSIFICATION,
            Box::new(move || build_falsification_unification_checks(project_path, comply_config)),
        ),
        (
            "codegen",
            GROUP_IDS_CODEGEN,
            Box::new(move || build_codegen_checks(project_path, comply_config)),
        ),
        (
            "cot-proof",
            GROUP_IDS_COT_PROOF,
            Box::new(move || build_cot_proof_checks(project_path, comply_config)),
        ),
        (
            "macs",
            GROUP_IDS_MACS,
            Box::new(move || build_macs_checks(project_path, comply_config)),
        ),
        (
            "evidence",
            GROUP_IDS_EVIDENCE,
            Box::new(move || build_evidence_gate_checks(project_path, comply_config)),
        ),
        (
            "gate-effect",
            GROUP_IDS_GATE_EFFECT,
            Box::new(move || build_gate_effect_checks(project_path, comply_config)),
        ),
        (
            "ratchet",
            GROUP_IDS_RATCHET,
            Box::new(move || build_ratchet_checks(project_path, comply_config)),
        ),
        (
            "dead-code",
            GROUP_IDS_DEAD_CODE,
            Box::new(move || {
                build_unless_switched_off(GROUP_IDS_DEAD_CODE[0], comply_config, || {
                    check_dead_code(project_path, &overrides.selected)
                })
            }),
        ),
        (
            "duplicates",
            GROUP_IDS_DUPLICATES,
            Box::new(move || {
                build_unless_switched_off(GROUP_IDS_DUPLICATES[0], comply_config, || {
                    check_duplicates(project_path)
                })
            }),
        ),
        (
            "commented-code",
            GROUP_IDS_COMMENTED_CODE,
            Box::new(move || {
                let check = check_commented_out_code(project_path);
                vec![filter_check_by_config(check, "cb-305", comply_config)]
            }),
        ),
        (
            "derived-fresh",
            GROUP_IDS_DERIVED_FRESH,
            Box::new(move || {
                build_derived_fresh_checks(project_path, comply_config, &overrides.selected)
            }),
        ),
        (
            "gate-smells",
            GROUP_IDS_GATE_SMELLS,
            Box::new(move || build_gate_smells_checks(project_path, comply_config)),
        ),
        (
            "runner-smells",
            GROUP_IDS_RUNNER_SMELLS,
            Box::new(move || build_runner_smells_checks(project_path, comply_config)),
        ),
        (
            "coherence",
            GROUP_IDS_COHERENCE,
            Box::new(move || build_coherence_checks(project_path, comply_config)),
        ),
        (
            "traceability",
            GROUP_IDS_TRACEABILITY,
            Box::new(move || build_traceability_checks(project_path, comply_config)),
        ),
        (
            "roadmap-coherence",
            GROUP_IDS_ROADMAP_COHERENCE,
            Box::new(move || {
                build_roadmap_coherence_checks(
                    project_path,
                    comply_config,
                    overrides.github_snapshot.as_deref(),
                )
            }),
        ),
        (
            "ticket-release",
            GROUP_IDS_TICKET_RELEASE,
            Box::new(move || {
                build_ticket_release_checks(
                    project_path,
                    comply_config,
                    overrides.github_snapshot.as_deref(),
                )
            }),
        ),
        (
            "spec-epics",
            GROUP_IDS_SPEC_EPICS,
            Box::new(move || {
                build_spec_epic_checks(
                    project_path,
                    comply_config,
                    overrides.github_snapshot.as_deref(),
                )
            }),
        ),
        (
            "spec-reviews",
            GROUP_IDS_SPEC_REVIEWS,
            Box::new(move || build_spec_review_checks(project_path, comply_config)),
        ),
        (
            "dev-ram-hygiene",
            GROUP_IDS_DEV_RAM_HYGIENE,
            Box::new(move || build_dev_ram_hygiene_checks(project_path, comply_config)),
        ),
        (
            "build-perf",
            GROUP_IDS_BUILD_PERF,
            Box::new(move || build_build_perf_checks(project_path, comply_config)),
        ),
        (
            "github-triage",
            GROUP_IDS_GITHUB_TRIAGE,
            Box::new(move || build_github_triage_checks(project_path, comply_config)),
        ),
        (
            "wasm-baked",
            GROUP_IDS_WASM_BAKED,
            Box::new(move || build_wasm_baked_checks(project_path, comply_config)),
        ),
        (
            "tarantula-faults",
            GROUP_IDS_TARANTULA_FAULTS,
            Box::new(move || build_tarantula_fault_checks(project_path, comply_config)),
        ),
        (
            "rust-perf",
            GROUP_IDS_RUST_PERF,
            Box::new(move || build_rust_perf_checks(project_path, comply_config)),
        ),
        (
            "runner-capabilities",
            GROUP_IDS_RUNNER_CAPABILITIES,
            Box::new(move || {
                vec![filter_check_by_config(
                    super::check_runner_capabilities::check_cb2163_runner_capabilities(
                        project_path,
                    ),
                    "cb-2163",
                    comply_config,
                )]
            }),
        ),
        (
            "stack-names",
            GROUP_IDS_STACK_NAMES,
            Box::new(move || {
                vec![filter_check_by_config(
                    super::check_stack_names::check_cb2164_stack_names(project_path),
                    "cb-2164",
                    comply_config,
                )]
            }),
        ),
    ];
    groups
}

/// Peak RSS one concurrent comply worker costs, in bytes.
///
/// Measured on this repo, `/usr/bin/time -v pmat comply check`, varying only
/// `RAYON_NUM_THREADS` — memory scales LINEARLY with concurrency because each
/// check walks and reads the tree into its own buffers and nothing is shared:
///
/// | threads | peak RSS | wall  |
/// |---------|----------|-------|
/// | 1       |  4.1 GB  | 2:23  |
/// | 4       | 15.5 GB  | 1:12  |
/// | default | 58.7 GB  | 0:38  |
///
/// 4.1 GB x threads predicts 16.4 and 57.4 against 15.5 and 58.7 observed.
const COMPLY_BYTES_PER_WORKER: u64 = 4 * 1024 * 1024 * 1024;

/// Fraction of *available* RAM comply may plan to use (1/8).
///
/// Sizing to all-of-memory-minus-headroom is what an unbounded run effectively
/// did: on a 125 GB workstation that authorised 24 workers and ~96 GB, which is
/// hostile to every other build on the box even though it technically fits.
/// A compliance check is a background chore, not the machine's purpose.
const COMPLY_MEMORY_DIVISOR: u64 = 8;

/// Default ceiling on concurrent groups, regardless of how big the machine is.
///
/// Past ~4 workers the wall-clock return falls off fast while memory keeps
/// climbing linearly: 1 -> 2:23 at 4.1 GB, 4 -> 1:12 at 15.5 GB, unbounded ->
/// 0:38 at 58.7 GB. The second halving costs 11 GB; the third costs 43 GB.
/// Anyone who wants that trade can take it with `PMAT_COMPLY_JOBS`.
const COMPLY_MAX_DEFAULT_JOBS: usize = 4;

/// How many comply groups may run at once.
///
/// Concurrency used to be rayon's default — one worker per CPU — which sizes
/// the run by the wrong resource. Comply's binding constraint is MEMORY, not
/// CPU: at ~4 GB per worker a 16-core box peaks near 64 GB and a 64-core box
/// would ask for 256 GB. On this workstation an unbounded run reached 58.7 GB
/// against pmat itself and ~94 GB against aprender, driving load average to 75,
/// starving every other build, and tripping the OOM guard.
///
/// The bound is whichever runs out first of: available RAM / 8, the CPU count,
/// the number of groups (more workers than groups is pure waste), and a default
/// ceiling. `PMAT_COMPLY_JOBS` overrides all of it.
fn comply_concurrency(groups: usize) -> usize {
    if let Ok(raw) = std::env::var("PMAT_COMPLY_JOBS") {
        if let Ok(n) = raw.trim().parse::<usize>() {
            if n > 0 {
                return n;
            }
        }
    }
    comply_concurrency_bound(
        available_memory_bytes(),
        crate::utils::parallelism::logical_parallelism(),
        groups,
    )
}

/// The bound itself, with every machine reading passed in.
///
/// Split out from [`comply_concurrency`] so the MEMORY half is testable. It was
/// not, and that mattered: the tests around this pinned only the ceiling and the
/// group count, both of which stay green if the memory term is deleted
/// outright — on the very machine class the bug was reported from (#1014: a
/// 48-core box asked for ~192 GB), the ceiling alone looks like a fix. The one
/// property worth pinning is that a machine with little free RAM gets FEWER
/// workers than its CPU count would buy, and that is not observable through the
/// `/proc/meminfo` read.
///
/// `available` is `None` where the reading cannot be taken (every non-Linux
/// platform); the CPU-and-ceiling bound applies alone there, which is no worse
/// than the behaviour this replaced. Never 0: one worker always runs, even on a
/// machine with no headroom, because refusing to check anything is worse than
/// checking slowly.
fn comply_concurrency_bound(available: Option<u64>, cpus: usize, groups: usize) -> usize {
    let by_memory = available
        .map(|avail| ((avail / COMPLY_MEMORY_DIVISOR) / COMPLY_BYTES_PER_WORKER).max(1) as usize)
        .unwrap_or(COMPLY_MAX_DEFAULT_JOBS);
    by_memory
        .min(cpus.max(1))
        .min(groups.max(1))
        .min(COMPLY_MAX_DEFAULT_JOBS)
        .max(1)
}

/// Available RAM in bytes, or `None` where it cannot be read.
///
/// `MemAvailable` rather than `MemFree`: the kernel's own estimate of what a
/// new workload can claim without swapping, which is the number this decision
/// actually needs. Linux only — every other platform gets `None` and the
/// CPU-count fallback, which is no worse than the behaviour this replaces.
fn available_memory_bytes() -> Option<u64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = meminfo.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

/// Run each check group concurrently, emitting a live per-group status line
/// (name · count · fail/warn tally · elapsed) to stderr as each completes, plus
/// a final summary. Replaces the previous silent sequential scan: a long
/// compliance run is now observable (you can see which group is slow) and
/// wall-time drops from Σ(group) to max(group). Groups are independent and
/// each reads its own inputs, so concurrency is safe.
fn run_check_groups(groups: Vec<CheckGroup>, selected: &[String]) -> Vec<ComplianceCheck> {
    use rayon::prelude::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (to_run, skipped) = partition_by_selection(groups, selected);
    if !skipped.is_empty() {
        crate::status_eprintln!(
            "  comply: {} group(s) hold no selected rule and are not run (--checks)",
            skipped.len()
        );
    }

    let total = to_run.len();
    let jobs = comply_concurrency(total);
    crate::status_eprintln!(
        "  comply: {total} group(s), {jobs} at a time (~{} GB peak; \
         PMAT_COMPLY_JOBS overrides)",
        (jobs as u64 * COMPLY_BYTES_PER_WORKER) / (1024 * 1024 * 1024)
    );
    let overall = std::time::Instant::now();
    let done = AtomicUsize::new(0);

    // A DEDICATED pool, not the global one. Comply nests rayon — groups run in
    // parallel and `run_checks_parallel` splits the checks inside a group again
    // — so capping only the outer loop would let the inner level re-expand to
    // one worker per CPU and put the memory straight back. Both levels run
    // inside `pool.install`, so they draw from the same bounded set of threads.
    //
    // If the pool cannot be built we fall back to the global one rather than
    // failing the run: an unbounded compliance check is bad, refusing to check
    // at all is worse.
    let work = || {
        let mut grouped: Vec<(usize, Vec<ComplianceCheck>)> = to_run
            .into_par_iter()
            .map(|(idx, (name, _ids, run))| {
                let start = std::time::Instant::now();
                let checks = run();
                let fails = checks
                    .iter()
                    .filter(|c| c.status == CheckStatus::Fail)
                    .count();
                let warns = checks
                    .iter()
                    .filter(|c| c.status == CheckStatus::Warn)
                    .count();
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                crate::status_eprintln!(
                    "  [{n:>2}/{total}] {name:<19} {:>3} checks · {fails} fail · {warns} warn · {:.1}s",
                    checks.len(),
                    start.elapsed().as_secs_f64()
                );
                (idx, checks)
            })
            .collect();
        grouped.sort_by_key(|(idx, _)| *idx);
        grouped
    };

    let grouped = match rayon::ThreadPoolBuilder::new()
        .num_threads(jobs)
        .thread_name(|i| format!("comply-{i}"))
        .build()
    {
        Ok(pool) => pool.install(work),
        Err(_) => work(),
    };

    // Declaration order is restored inside `work` so report output is
    // deterministic regardless of completion order; the groups that were not run
    // take their declared place too.
    let mut grouped = grouped;
    grouped.extend(skipped);
    grouped.sort_by_key(|(idx, _)| *idx);
    let all: Vec<ComplianceCheck> = grouped.into_iter().flat_map(|(_, c)| c).collect();

    let fails = all.iter().filter(|c| c.status == CheckStatus::Fail).count();
    crate::status_eprintln!(
        "  ── comply: {} checks in {:.1}s ({fails} fail) ──",
        all.len(),
        overall.elapsed().as_secs_f64()
    );
    all
}

/// Split `groups` into the ones to run and, for the rest, their not-run rows,
/// each tagged with its declaration index.
///
/// PMAT-1296: a group that holds no selected rule is not run. Its rules are
/// still reported, as Skip, so a deselected rule is never absent (PMAT-718).
fn partition_by_selection<'a>(
    groups: Vec<CheckGroup<'a>>,
    selected: &[String],
) -> (Vec<(usize, CheckGroup<'a>)>, Vec<NotRunGroup>) {
    let holds_a_selected_rule = |rules: &[RuleDecl]| {
        selected.is_empty()
            || rules
                .iter()
                .any(|(id, _)| selected.iter().any(|s| s.eq_ignore_ascii_case(id)))
    };
    let mut skipped: Vec<(usize, Vec<ComplianceCheck>)> = Vec::new();
    let mut to_run: Vec<(usize, CheckGroup)> = Vec::new();
    for (idx, group) in groups.into_iter().enumerate() {
        if holds_a_selected_rule(group.1) {
            to_run.push((idx, group));
        } else {
            skipped.push((idx, not_run_rows(group.0, group.1)));
        }
    }
    (to_run, skipped)
}

/// One Skip row per rule of a group that was not run under `--checks` (PMAT-1296):
/// the rule is reported, never absent, and the row says why it has no verdict.
fn not_run_rows(group: &str, rules: &[RuleDecl]) -> Vec<ComplianceCheck> {
    rules
        .iter()
        .map(|(id, _)| ComplianceCheck {
            name: format!(
                "{}: not run",
                if id.starts_with("cb-") {
                    id.to_ascii_uppercase()
                } else {
                    (*id).to_string()
                }
            ),
            status: CheckStatus::Skip,
            message: format!("not selected (--checks); its group `{group}` was not run"),
            severity: Severity::Info,
        })
        .collect()
}

fn build_compliance_report(
    checks: Vec<ComplianceCheck>,
    project_version: &str,
    version_source: VersionSource,
) -> ComplianceReport {
    debug_assert!(
        !project_version.is_empty(),
        "project_version must not be empty"
    );
    let failures = checks
        .iter()
        .filter(|c| c.status == CheckStatus::Fail)
        .count();
    let breaking_changes = get_breaking_changes_since(project_version);
    let versions_behind = calculate_versions_behind(project_version);

    let mut recommendations = vec![];
    if versions_behind > 0 {
        recommendations.push(format!(
            "Run 'pmat comply migrate' to update to v{}",
            PMAT_VERSION
        ));
    }
    if !breaking_changes.is_empty() {
        recommendations.push("Review breaking changes with 'pmat comply diff'".to_string());
    }

    ComplianceReport {
        project_version: project_version.to_string(),
        project_version_source: version_source,
        current_version: PMAT_VERSION.to_string(),
        is_compliant: failures == 0,
        versions_behind,
        summary: CheckSummary::tally(&checks),
        checks,
        breaking_changes,
        recommendations,
        timestamp: Timestamp::now(),
        // `comply check` has no --include-history; only `comply report` does.
        history: None,
    }
}

fn output_compliance_report(
    report: &ComplianceReport,
    format: ComplyOutputFormat,
    project_path: &Path,
) -> Result<()> {
    match format {
        ComplyOutputFormat::Text => print_compliance_text(report),
        ComplyOutputFormat::Json => println!("{}", serde_json::to_string_pretty(report)?),
        ComplyOutputFormat::Markdown => print_compliance_markdown(report),
        ComplyOutputFormat::Sarif => output_sarif_or_fallback(report, project_path)?,
    }
    Ok(())
}

/// `-f sarif` emits SARIF — pmat's own compliance findings, always.
///
/// This used to try the external `pv` binary and, when that was unavailable
/// (which is the normal case: it needs a sibling contracts directory AND `pv`
/// on PATH), silently print pmat's plain JSON report instead. The document
/// carried no `$schema`, no `version` and no `runs[]`, so GitHub's
/// upload-sarif action rejected it — and it was byte-identical to `-f json`
/// apart from the timestamp, so nothing in the output said the fallback had
/// happened. Even on the happy path the SARIF described pv's YAML contract
/// lint and never the 154 compliance checks the command was run for; pv's runs
/// are now MERGED into pmat's document rather than replacing it.
fn output_sarif_or_fallback(report: &ComplianceReport, project_path: &Path) -> Result<()> {
    debug_assert!(
        project_path.exists(),
        "project_path must exist: {}",
        project_path.display()
    );
    let mut sarif = build_sarif(report, project_path);
    if let Some(pv_runs) = pv_lint_runs(project_path) {
        if let Some(runs) = sarif["runs"].as_array_mut() {
            runs.extend(pv_runs);
        }
    }
    println!("{}", serde_json::to_string_pretty(&sarif)?);
    Ok(())
}

/// The SARIF rule id for a check: its `CB-nnn` clause when it has one, else a
/// slug of its name, so a consumer can suppress a single finding.
fn sarif_rule_id(name: &str) -> String {
    for token in name.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        let upper = token.to_ascii_uppercase();
        if upper.starts_with("CB-") && upper[3..].chars().all(|c| c.is_ascii_digit()) {
            return upper;
        }
    }
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("pmat/{}", slug.trim_matches('-'))
}

/// The SARIF `(level, kind)` for a check result, or `None` when the check
/// should produce no result at all.
///
/// Only PASSING checks produce nothing. A skipped check used to be dropped
/// alongside them, on the reasoning that "a SARIF run reports findings, not a
/// roll call" — but a skip is not the absence of a finding, it is the absence
/// of a MEASUREMENT, and the two are opposite claims. `rules[]` declares every
/// check including the skipped ones, so a consumer that saw a declared rule
/// with no result concluded the check had run and was clean. On a machine where
/// 40 of 155 checks skip for want of gitignored `.pmat/` state, that is 40
/// unmeasured checks rendered as 40 green ones.
///
/// SARIF 2.1.0 has the vocabulary for this: `kind: "notApplicable"` says the
/// rule did not apply, and `level: "none"` keeps it out of the failure counts.
/// With skips carried explicitly, the mapping is total and absence now means
/// exactly one thing — the check ran and passed.
fn sarif_result_shape(check: &ComplianceCheck) -> Option<(&'static str, &'static str)> {
    match check.status {
        CheckStatus::Fail => Some((
            match check.severity {
                Severity::Critical | Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Info => "note",
            },
            "fail",
        )),
        CheckStatus::Warn => Some(("warning", "fail")),
        CheckStatus::Skip => Some(("none", "notApplicable")),
        CheckStatus::Pass => None,
    }
}

/// A SARIF 2.1.0 document for pmat's own compliance report.
fn build_sarif(report: &ComplianceReport, project_path: &Path) -> serde_json::Value {
    // Every result is about the project as a whole: `ComplianceCheck` carries a
    // name, status, message and severity, and no file. This used to be encoded
    // as `project_path` verbatim, which put the ABSOLUTE path of whoever ran it
    // into the document — "/home/<user>/src/<checkout>". That output
    // is uploaded to code scanning, so it published a developer's home
    // directory, and it made the document differ between two checkouts of the
    // same commit. `%SRCROOT%` is the standard base id for repository-relative
    // locations, and "." under it is the root without naming anyone's disk.
    let _ = project_path;

    let rules: Vec<serde_json::Value> = report
        .checks
        .iter()
        .map(|check| {
            serde_json::json!({
                "id": sarif_rule_id(&check.name),
                "name": check.name,
                "shortDescription": { "text": check.name },
            })
        })
        .collect();

    let results: Vec<serde_json::Value> = report
        .checks
        .iter()
        .filter_map(|check| {
            let (level, kind) = sarif_result_shape(check)?;
            Some(serde_json::json!({
                "ruleId": sarif_rule_id(&check.name),
                "level": level,
                "kind": kind,
                "message": { "text": format!("{}: {}", check.name, check.message) },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": ".", "uriBaseId": "%SRCROOT%" }
                    }
                }],
            }))
        })
        .collect();

    serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "pmat",
                    "version": PMAT_VERSION,
                    "informationUri": "https://github.com/paiml/paiml-mcp-agent-toolkit",
                    "rules": rules,
                }
            },
            "results": results,
        }]
    })
}

/// pv's SARIF `runs[]`, when the external contract linter is available and
/// produced a SARIF document. Anything else is reported on stderr rather than
/// swallowed.
fn pv_lint_runs(project_path: &Path) -> Option<Vec<serde_json::Value>> {
    let raw = try_pv_lint_sarif(project_path)?;
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(value) => value.get("runs").and_then(|runs| runs.as_array()).cloned(),
        Err(e) => {
            eprintln!("Warning: `pv lint --format sarif` output was not JSON ({e}); reporting pmat's compliance checks only");
            None
        }
    }
}

fn try_pv_lint_sarif(project_path: &Path) -> Option<String> {
    debug_assert!(
        project_path.exists(),
        "project_path must exist: {}",
        project_path.display()
    );
    let contracts_dir = resolve_contracts_dir(project_path)?;
    let output = std::process::Command::new("pv")
        .args([
            "lint",
            &contracts_dir.display().to_string(),
            "--format",
            "sarif",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let sarif = String::from_utf8(output.stdout).ok()?;
    if sarif.is_empty() {
        None
    } else {
        Some(sarif)
    }
}

#[cfg(test)]
mod build_compliance_report_tests {
    use super::*;

    fn check(name: &str, status: CheckStatus) -> ComplianceCheck {
        ComplianceCheck {
            name: name.into(),
            status,
            message: format!("msg for {name}"),
            severity: Severity::Info,
        }
    }

    /// A minimal report carrying just the checks under test.
    fn report_of(checks: Vec<ComplianceCheck>) -> ComplianceReport {
        ComplianceReport {
            project_version: "1.0".into(),
            project_version_source: VersionSource::PinnedByProject,
            summary: CheckSummary::tally(&checks),
            current_version: "1.0".into(),
            is_compliant: checks.iter().all(|c| c.status != CheckStatus::Fail),
            versions_behind: 0,
            checks,
            breaking_changes: vec![],
            recommendations: vec![],
            timestamp: Timestamp::now(),
            history: None,
        }
    }

    #[test]
    fn test_compliant_when_no_failures() {
        let checks = vec![check("a", CheckStatus::Pass), check("b", CheckStatus::Warn)];
        let report = build_compliance_report(checks, "1.0.0", VersionSource::PinnedByProject);
        assert!(report.is_compliant);
        assert_eq!(report.checks.len(), 2);
    }

    #[test]
    fn test_non_compliant_when_any_fail() {
        let checks = vec![check("a", CheckStatus::Pass), check("b", CheckStatus::Fail)];
        let report = build_compliance_report(checks, "1.0.0", VersionSource::PinnedByProject);
        assert!(!report.is_compliant);
    }

    // ── PMAT-718 / goal-mode.md §7.2 P1: `comply check --checks <CSV>`.

    #[test]
    fn a_deselected_check_is_skipped_not_dropped() {
        // The roster must keep its size. A check that vanishes when it is not
        // selected makes "3 checks, 0 fail" indistinguishable from
        // "166 checks, 0 fail" — a shrinking roster reading as a shrinking
        // problem is the whole failure mode this guards.
        let mut checks = vec![
            check("CB-2113: Traceability", CheckStatus::Pass),
            check("CB-030: O(1) Hooks", CheckStatus::Pass),
        ];
        select_checks(&mut checks, &["CB-2113".to_string()]).expect("known id");

        assert_eq!(checks.len(), 2, "a deselected check must not disappear");
        let deselected = &checks[1];
        assert_eq!(
            deselected.status,
            CheckStatus::Skip,
            "a deselected check must report Skip, not its unrun verdict"
        );
        assert!(
            deselected.message.contains("not selected"),
            "a Skip must say WHY it skipped, or it is indistinguishable from a \
             rule that had nothing to look at: {}",
            deselected.message
        );
    }

    #[test]
    fn an_unknown_id_is_an_error() {
        // How a typo'd gate becomes a green gate: the job asks for CB-2113,
        // gets CB-21I3, selects nothing, and every check skips into a pass.
        let mut checks = vec![check("CB-2113: Traceability", CheckStatus::Pass)];
        let err = select_checks(&mut checks, &["CB-21I3".to_string()])
            .expect_err("an id matching no check must be refused, never ignored");
        assert!(
            err.to_string().contains("CB-21I3"),
            "the error must name the id that matched nothing: {err}"
        );
    }

    #[test]
    fn a_selected_check_keeps_its_own_verdict() {
        // Control. Selection must not become "pass everything": the selected
        // rule's real status survives untouched.
        let mut checks = vec![
            check("CB-2113: Traceability", CheckStatus::Fail),
            check("CB-030: O(1) Hooks", CheckStatus::Pass),
        ];
        select_checks(&mut checks, &["CB-2113".to_string()]).expect("known id");
        assert_eq!(checks[0].status, CheckStatus::Fail);
    }

    #[test]
    fn an_empty_selection_selects_everything() {
        // Control. `--checks` absent must be byte-identical to today, or every
        // existing caller silently starts skipping its whole roster.
        let mut checks = vec![
            check("CB-2113: Traceability", CheckStatus::Fail),
            check("Git Hooks", CheckStatus::Pass),
        ];
        select_checks(&mut checks, &[]).expect("no selection");
        assert_eq!(checks[0].status, CheckStatus::Fail);
        assert_eq!(checks[1].status, CheckStatus::Pass);
    }

    #[test]
    fn a_check_with_no_cb_id_is_selected_by_its_name() {
        // Not every check is a CB rule: `Git Hooks`, `Version Currency` and
        // friends have no id, so their name IS the id.
        let mut checks = vec![
            check("Git Hooks", CheckStatus::Pass),
            check("CB-030: O(1) Hooks", CheckStatus::Pass),
        ];
        select_checks(&mut checks, &["Git Hooks".to_string()]).expect("known id");
        assert_eq!(checks[0].status, CheckStatus::Pass);
        assert_eq!(checks[1].status, CheckStatus::Skip);
    }

    /// The wiring, not the logic. `select_checks` being right proves nothing if
    /// no argv reaches it — the repo has shipped a correct gate nothing invoked
    /// more than once. Parsed through the production route, `Cli::try_parse_from`.
    ///
    /// Lib target on purpose: CI runs `cargo test --lib` only, so a guard in
    /// `tests/` would never execute (see
    /// `analysis_utilities/quality_gate_exit_status_guard_tests.rs`).
    #[test]
    fn the_checks_argument_reaches_the_command_as_a_split_list() {
        use crate::cli::commands::ComplyCommands;
        let parsed = crate::cli::commands::on_big_stack(|| {
            use clap::Parser;
            crate::cli::Cli::try_parse_from([
                "pmat",
                "comply",
                "check",
                "--checks",
                "CB-2113,CB-030",
            ])
            .map(|cli| format!("{:?}", cli.command))
            .map_err(|e| e.to_string())
        })
        .expect("`comply check --checks CB-2113,CB-030` must parse");

        assert!(
            parsed.contains("CB-2113") && parsed.contains("CB-030"),
            "both ids must survive parsing: {parsed}"
        );
        assert!(
            parsed.contains("\"CB-2113\"") && parsed.contains("\"CB-030\""),
            "the CSV must be SPLIT on commas, not carried as one string — \
             without value_delimiter the whole list is a single unknown id and \
             every run errors: {parsed}"
        );

        // And the field is actually on the Check variant.
        let _ = |c: ComplyCommands| match c {
            ComplyCommands::Check { checks, .. } => checks,
            _ => vec![],
        };
    }

    #[test]
    fn failures_only_keeps_just_the_failures() {
        let mut report = report_of(vec![
            check("p", CheckStatus::Pass),
            check("w", CheckStatus::Warn),
            check("s", CheckStatus::Skip),
            check("f", CheckStatus::Fail),
        ]);
        retain_blocking_checks(&mut report, false);
        assert_eq!(report.checks.len(), 1);
        assert_eq!(report.checks[0].name, "f");
    }

    /// `--failures-only --strict` must not hide what made the run exit non-zero.
    ///
    /// `--strict` is defined as "warnings are errors", and the filter kept
    /// `Fail` only regardless. So a tree with 12 warnings and 0 failures printed
    /// an EMPTY check list and exited 2: every one of the twelve reasons had
    /// just been dropped from the report that was supposed to explain them.
    #[test]
    fn failures_only_under_strict_shows_the_warnings_that_caused_the_exit() {
        let mut report = report_of(vec![
            check("p", CheckStatus::Pass),
            check("s", CheckStatus::Skip),
            check("w", CheckStatus::Warn),
        ]);
        assert_eq!(
            exit_policy(&report, true).code,
            2,
            "precondition: --strict must fail this report"
        );

        retain_blocking_checks(&mut report, true);

        let names: Vec<&str> = report.checks.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["w"],
            "the warning that caused exit 2 must survive the filter"
        );
    }

    /// Narrowing the LIST must not rewrite the COUNTS.
    ///
    /// The summary is what tells a reader how much was measured. If filtering
    /// the displayed checks also re-tallied it, `--failures-only` would report
    /// "1 check, 1 failure" on a run that examined 154 — an absence of output
    /// reading as an absence of work.
    #[test]
    fn narrowing_the_list_leaves_the_summary_alone() {
        let mut report = report_of(vec![
            check("p", CheckStatus::Pass),
            check("s", CheckStatus::Skip),
            check("w", CheckStatus::Warn),
            check("f", CheckStatus::Fail),
        ]);
        let before = report.summary;

        retain_blocking_checks(&mut report, false);

        assert_eq!(report.checks.len(), 1);
        assert_eq!(report.summary.total, before.total, "total was rewritten");
        assert_eq!(report.summary.pass, before.pass, "pass was rewritten");
        assert_eq!(report.summary.skip, before.skip, "skip was rewritten");
        assert_eq!(report.summary.warn, before.warn, "warn was rewritten");
    }

    #[test]
    fn test_failures_only_false_keeps_all_checks() {
        let checks = vec![
            check("p", CheckStatus::Pass),
            check("w", CheckStatus::Warn),
            check("f", CheckStatus::Fail),
        ];
        let report = build_compliance_report(checks, "1.0.0", VersionSource::PinnedByProject);
        assert_eq!(report.checks.len(), 3);
    }

    #[test]
    fn test_project_version_propagates() {
        let report = build_compliance_report(vec![], "2.5.0", VersionSource::PinnedByProject);
        assert_eq!(report.project_version, "2.5.0");
        assert!(!report.current_version.is_empty());
    }

    #[test]
    fn test_empty_checks_compliant() {
        // No failures = compliant by definition
        let report = build_compliance_report(vec![], "1.0.0", VersionSource::PinnedByProject);
        assert!(report.is_compliant);
        assert_eq!(report.checks.len(), 0);
    }

    #[test]
    fn test_apply_exit_policy_returns_ok_when_compliant_no_warnings() {
        let report = ComplianceReport {
            project_version: "1.0".into(),
            project_version_source: VersionSource::PinnedByProject,
            summary: CheckSummary::default(),
            current_version: "1.0".into(),
            is_compliant: true,
            versions_behind: 0,
            checks: vec![],
            breaking_changes: vec![],
            recommendations: vec![],
            timestamp: Timestamp::now(),
            history: None,
        };
        // strict=false, no warnings → Ok
        assert!(apply_exit_policy(&report, false).is_ok());
    }

    #[test]
    fn test_apply_exit_policy_returns_ok_when_strict_but_no_warnings() {
        let report = ComplianceReport {
            project_version: "1.0".into(),
            project_version_source: VersionSource::PinnedByProject,
            summary: CheckSummary::default(),
            current_version: "1.0".into(),
            is_compliant: true,
            versions_behind: 0,
            checks: vec![check("p", CheckStatus::Pass)],
            breaking_changes: vec![],
            recommendations: vec![],
            timestamp: Timestamp::now(),
            history: None,
        };
        // is_compliant=true, no warnings even with strict → Ok (no exit)
        assert!(apply_exit_policy(&report, true).is_ok());
    }

    fn report_with(summary: CheckSummary, checks: Vec<ComplianceCheck>) -> ComplianceReport {
        ComplianceReport {
            project_version: "1.0".into(),
            project_version_source: VersionSource::PinnedByProject,
            is_compliant: summary.fail == 0,
            summary,
            current_version: "1.0".into(),
            versions_behind: 0,
            checks,
            breaking_changes: vec![],
            recommendations: vec![],
            timestamp: Timestamp::now(),
            history: None,
        }
    }

    /// #945: exit 2 on a COMPLIANT project was silent, against a `--help` that
    /// promises only "exit with error if non-compliant". The escalation stays —
    /// it is `--strict`'s only effect — but it must say so.
    #[test]
    fn strict_warning_escalation_explains_itself() {
        let summary = CheckSummary {
            total: 154,
            pass: 27,
            warn: 12,
            fail: 0,
            skip: 115,
        };
        let report = report_with(summary, vec![check("w", CheckStatus::Warn)]);

        let strict = exit_policy(&report, true);
        assert_eq!(strict.code, 2);
        let reason = strict.reason.expect("exit 2 must explain itself");
        assert!(reason.contains("--strict"), "{reason}");
        assert!(reason.contains("12 warning(s)"), "{reason}");
        assert!(reason.contains("COMPLIANT"), "{reason}");
        assert!(
            reason.contains("Without --strict this run exits 0"),
            "{reason}"
        );

        // The same report without --strict is a clean, silent 0.
        assert_eq!(
            exit_policy(&report, false),
            ExitPolicy {
                code: 0,
                reason: None
            }
        );
    }

    /// #945: the counts came from `report.checks`, which `--failures-only` has
    /// already filtered — so `comply check --strict --failures-only` exited 0
    /// on a tree where `comply check --strict` exited 2 (verified on the 3.30.0
    /// binary: rc 0 vs rc 2, both reporting `warn: 12`). A display flag must
    /// not move the exit code.
    #[test]
    fn failures_only_does_not_change_the_exit_code() {
        let summary = CheckSummary {
            total: 154,
            pass: 27,
            warn: 12,
            fail: 0,
            skip: 115,
        };
        // What `--failures-only` leaves behind WITHOUT --strict: no failures,
        // so no checks. (With --strict the warnings are now kept — see
        // `failures_only_under_strict_shows_the_warnings_that_caused_the_exit`.
        // The point here is that the exit code does not move either way.)
        let filtered = report_with(summary, vec![]);
        let unfiltered = report_with(summary, vec![check("w", CheckStatus::Warn)]);

        assert_eq!(exit_policy(&filtered, true).code, 2);
        assert_eq!(
            exit_policy(&filtered, true).code,
            exit_policy(&unfiltered, true).code
        );
    }

    #[test]
    fn failures_exit_1_whether_or_not_strict() {
        let summary = CheckSummary {
            total: 3,
            pass: 1,
            warn: 1,
            fail: 1,
            skip: 0,
        };
        let report = report_with(summary, vec![check("f", CheckStatus::Fail)]);
        for strict in [false, true] {
            let policy = exit_policy(&report, strict);
            assert_eq!(policy.code, 1, "strict={strict}");
            assert!(policy.reason.expect("reason").contains("1 check(s) failed"));
        }
    }

    /// `comply check -f sarif` used to print pmat's plain JSON report whenever
    /// the external `pv` linter was unavailable: no `$schema`, no `version`, no
    /// `runs[]` — a document GitHub's upload-sarif action rejects, and
    /// byte-identical to `-f json` apart from the timestamp.
    #[test]
    fn sarif_is_sarif_and_carries_pmats_own_checks() {
        let report = ComplianceReport {
            project_version: "1.0".into(),
            project_version_source: VersionSource::PinnedByProject,
            summary: CheckSummary::default(),
            current_version: "1.0".into(),
            is_compliant: false,
            versions_behind: 0,
            checks: vec![
                check("Version Currency", CheckStatus::Pass),
                ComplianceCheck {
                    name: "CB-030: O(1) Hooks".into(),
                    status: CheckStatus::Fail,
                    message: "hook missing".into(),
                    severity: Severity::Error,
                },
                ComplianceCheck {
                    name: "Quality Thresholds".into(),
                    status: CheckStatus::Warn,
                    message: "close to the limit".into(),
                    severity: Severity::Warning,
                },
                check("Disabled Check", CheckStatus::Skip),
            ],
            breaking_changes: vec![],
            recommendations: vec![],
            timestamp: Timestamp::now(),
            history: None,
        };

        let sarif = build_sarif(&report, Path::new("."));
        assert_eq!(sarif["version"], "2.1.0");
        assert!(sarif["$schema"].is_string(), "SARIF needs a $schema");
        let runs = sarif["runs"].as_array().expect("SARIF needs runs[]");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0]["tool"]["driver"]["name"], "pmat");

        // One result per Fail/Warn/Skip. Only a PASS produces nothing, so
        // absence in results[] means exactly one thing.
        let results = runs[0]["results"].as_array().expect("results[]");
        assert_eq!(results.len(), 3, "{results:#?}");
        assert_eq!(results[0]["ruleId"], "CB-030");
        assert_eq!(results[0]["level"], "error");
        assert_eq!(results[0]["kind"], "fail");
        assert!(results[0]["message"]["text"]
            .as_str()
            .expect("message")
            .contains("hook missing"));
        assert_eq!(results[1]["ruleId"], "pmat/quality-thresholds");
        assert_eq!(results[1]["level"], "warning");
        assert_eq!(results[2]["ruleId"], "pmat/disabled-check");
        assert_eq!(results[2]["kind"], "notApplicable");

        // The document must NOT be the plain compliance report.
        assert!(sarif.get("checks").is_none());
        assert!(sarif.get("is_compliant").is_none());
    }

    /// A check that did not RUN must not be indistinguishable from one that ran
    /// clean.
    ///
    /// `sarif_level` returned `None` for `Skip` as well as `Pass`, so a skipped
    /// check vanished from `results[]` — while `rules[]` still declared it. A
    /// consumer reading that document sees a rule it was told about, finds no
    /// result against it, and concludes the check ran and passed. On a machine
    /// where 40 of 155 checks skip for want of gitignored `.pmat/` state, the
    /// upload showed 40 green checks nobody had measured.
    #[test]
    fn a_skipped_check_is_not_erased_from_the_sarif() {
        let report = report_of(vec![
            check("Ran And Passed", CheckStatus::Pass),
            check("Never Ran", CheckStatus::Skip),
        ]);

        let sarif = build_sarif(&report, Path::new("."));
        let results = sarif["runs"][0]["results"]
            .as_array()
            .expect("results[]")
            .clone();

        let skipped: Vec<_> = results
            .iter()
            .filter(|r| r["ruleId"] == "pmat/never-ran")
            .collect();
        assert_eq!(
            skipped.len(),
            1,
            "the skipped check must be carried, not dropped: {results:#?}"
        );
        assert_eq!(
            skipped[0]["kind"], "notApplicable",
            "a skip is an absent measurement, not an absent finding: {skipped:#?}"
        );
        assert_eq!(
            skipped[0]["level"], "none",
            "an unmeasured check must not count as a failure: {skipped:#?}"
        );

        // The counter-test: a PASS still produces nothing, so absence in
        // results[] now means "ran and passed" and nothing else.
        assert!(
            !results.iter().any(|r| r["ruleId"] == "pmat/ran-and-passed"),
            "a passing check should not be rolled call: {results:#?}"
        );
    }

    /// The document must not carry the absolute path of whoever produced it.
    ///
    /// Every result's `artifactLocation.uri` was `project_path` verbatim, so
    /// `comply check -f sarif` emitted "/home/<user>/src/<repo>" once per
    /// finding. That output is uploaded to code scanning, publishing a home
    /// directory, and it makes the same commit produce different SARIF on two
    /// machines.
    #[test]
    fn the_sarif_carries_no_absolute_machine_path() {
        let report = report_of(vec![check("Some Rule", CheckStatus::Fail)]);
        let sarif = build_sarif(&report, Path::new("/home/someone/src/their-repo"));
        let text = serde_json::to_string(&sarif).expect("serialize");

        assert!(
            !text.contains("/home/someone"),
            "the producer's absolute path leaked into the SARIF: {text}"
        );
        assert!(
            !text.contains("their-repo"),
            "the producer's checkout name leaked into the SARIF: {text}"
        );
    }

    /// Two checkouts of one commit must produce one document.
    ///
    /// Embedding `project_path` made the SARIF depend on where the repository
    /// happened to be cloned, so a diff between a developer's run and CI's was
    /// noise on every result.
    #[test]
    fn the_sarif_is_identical_from_two_checkout_paths() {
        let checks = vec![
            check("Some Rule", CheckStatus::Fail),
            check("Never Ran", CheckStatus::Skip),
        ];
        let a = build_sarif(&report_of(checks.clone()), Path::new("/build/one"));
        let b = build_sarif(&report_of(checks), Path::new("/somewhere/else/two"));
        assert_eq!(
            a["runs"][0]["results"], b["runs"][0]["results"],
            "the same checks produced different SARIF from two checkout paths"
        );
    }

    /// #939: resolving the project's pinned version CREATED
    /// `.pmat/project.toml`, so `comply check` reported
    /// "not pinned by this project" on run 1 and "pinned in .pmat/project.toml"
    /// on run 2 of the identical command. Reading a pin must not write one.
    #[test]
    fn resolving_the_pinned_version_writes_nothing() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"x\"\n").expect("write");

        let (config, source) = load_project_config_with_source(dir.path()).expect("load");
        assert_eq!(source, VersionSource::InstalledPmatDefault);
        assert!(!config.pmat.version.is_empty());
        assert!(
            !dir.path().join(".pmat").exists(),
            "comply check must not create .pmat/ in the project it audits"
        );

        // And the verdict is stable across repeated reads.
        let (_, again) = load_project_config_with_source(dir.path()).expect("load again");
        assert_eq!(source, again);
    }

    /// #939, end to end: the whole compliance run on unchanged source must
    /// return the identical verdict twice. It did not — run 1 reported
    /// `fail: 2` (`Cargo.lock Present`, `CB-301 Reproducibility`) and run 2 of
    /// the identical command reported `fail: 0`, because run 1 had written the
    /// lockfile and the version pin it then read back as evidence.
    #[test]
    fn a_second_run_on_unchanged_source_returns_the_identical_verdict() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nname = \"idem\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n",
        )
        .expect("write manifest");
        std::fs::write(dir.path().join("src/lib.rs"), "//! x\n").expect("write lib");

        let first = compute_compliance_report(dir.path()).expect("run 1");
        let second = compute_compliance_report(dir.path()).expect("run 2");

        assert_eq!(first.summary, second.summary, "verdict moved on its own");
        assert_eq!(first.is_compliant, second.is_compliant);
        assert_eq!(
            first.project_version_source, second.project_version_source,
            "the audit pinned the version it then reported as pinned"
        );
        assert!(
            !dir.path().join("Cargo.lock").exists(),
            "comply check must not write Cargo.lock into the audited project"
        );
        assert!(
            !dir.path().join(".pmat/project.toml").exists(),
            "comply check must not pin the audited project - that is `comply init`"
        );
    }

    #[test]
    fn a_real_pin_is_reported_as_pinned() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".pmat")).expect("mkdir");
        std::fs::write(
            dir.path().join(".pmat/project.toml"),
            "[pmat]\nversion = \"1.2.3\"\n",
        )
        .expect("write");

        let (config, source) = load_project_config_with_source(dir.path()).expect("load");
        assert_eq!(source, VersionSource::PinnedByProject);
        assert_eq!(config.pmat.version, "1.2.3");
    }

    #[test]
    fn sarif_rule_ids_prefer_the_cb_clause() {
        assert_eq!(sarif_rule_id("CB-1204: Verification Ladder"), "CB-1204");
        assert_eq!(
            sarif_rule_id("Cargo.lock Present"),
            "pmat/cargo-lock-present"
        );
        assert_eq!(
            sarif_rule_id("OIP Tarantula Patterns (CB-120 to CB-124)"),
            "CB-120"
        );
    }
}

// Provable-contracts enforcement helpers (shared by CB-1201 through CB-1209)
include!("check_pv_enforcement_helpers.rs");
// Provable-contracts enforcement checks (CB-1201, CB-1203)
include!("check_pv_enforcement.rs");
include!("check_armed_gates.rs");
// Provable-contracts verification ladder (CB-1204 through CB-1207)
include!("check_pv_verification_ladder.rs");
// Provable-contracts quality gate (CB-1202, CB-1208, CB-1209)
include!("check_pv_quality_gate.rs");
include!("check_pv_quality.rs");
include!("check_contract_surfaces.rs");
include!("check_agent_contracts.rs");
include!("check_agent_iteration.rs");
include!("check_agent_autonomous.rs");
include!("check_commit_enforcement.rs");
include!("check_commit_enforcement_p2.rs");
include!("check_commit_enforcement_p3.rs");
include!("check_commit_enforcement_p4.rs");
include!("check_commit_enforcement_p5.rs");
include!("check_commit_enforcement_p6.rs");
include!("check_commit_enforcement_p7.rs");
include!("check_commit_enforcement_p8.rs");
include!("check_commit_enforcement_p9.rs");
include!("check_commit_enforcement_p10.rs");

// Split into submodule files for file_health (CB-040) compliance
include!("check_builders_foundation.rs");
include!("check_builders_contracts.rs");
include!("check_builders_commits.rs");
include!("check_builders_work.rs");
include!("check_builders_evidence.rs");
include!("check_gate_effect.rs");
include!("check_builders_gate_effect.rs");
include!("check_metrics_ratchet.rs");
include!("check_builders_ratchet.rs");
include!("check_derived_fresh.rs");
include!("check_builders_derived_fresh.rs");
include!("check_builders_dead_code.rs");
include!("check_gate_smells.rs");
include!("check_gate_smells_wave2.rs");
include!("check_builders_gate_smells.rs");
include!("check_runner_smells.rs");
include!("check_builders_runner_smells.rs");
include!("check_threshold_coherence.rs");
include!("check_builders_coherence.rs");
include!("check_traceability.rs");
include!("check_builders_traceability.rs");
include!("check_roadmap_inputs.rs");
include!("check_roadmap_coherence.rs");
include!("check_builders_roadmap_coherence.rs");
include!("check_ticket_linkage.rs");
include!("check_release_binding.rs");
include!("check_builders_ticket_release.rs");
include!("check_individual_basic.rs");
include!("check_individual_cb.rs");
include!("check_individual_ci.rs");

include!("check_handlers_tests_inline.rs");
include!("check_pv_enforcement_helpers_tests.rs");
include!("check_pv_lint_verdict_tests.rs");
include!("check_armed_gates_tests.rs");
include!("check_gate_smells_tests.rs");
include!("check_runner_smells_tests.rs");
include!("check_derived_fresh_tests.rs");

include!("check_path_guard_tests.rs");
include!("check_empty_project_guard_tests.rs");
include!("check_readonly_and_exemption_tests.rs");
include!("check_traceability_tests.rs");
include!("check_roadmap_coherence_tests.rs");
include!("check_ticket_release_tests.rs");
include!("check_spec_inputs.rs");
include!("check_spec_epics.rs");
include!("check_builders_spec_epics.rs");
include!("check_spec_epic_tests.rs");
include!("check_spec_reviews.rs");
include!("check_builders_spec_reviews.rs");
include!("check_spec_review_tests.rs");
include!("check_builders_dev_ram_hygiene.rs");
include!("check_select_groups_tests.rs");

/// CB-2134..CB-2138: default-build compile-time & resource defect checks (GH #2172).
fn build_build_perf_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) -> Vec<ComplianceCheck> {
    use super::check_build_perf as bp;

    vec![
        filter_check_by_config(
            bp::check_virtual_workspace_default_members(project_path),
            "cb-2134",
            comply_config,
        ),
        filter_check_by_config(
            bp::check_unconditional_heavy_deps(project_path),
            "cb-2135",
            comply_config,
        ),
        filter_check_by_config(
            bp::check_duplicate_proc_macro_versions(project_path),
            "cb-2136",
            comply_config,
        ),
        filter_check_by_config(
            bp::check_crate_monolith_and_dev_o3(project_path),
            "cb-2137",
            comply_config,
        ),
        filter_check_by_config(
            bp::check_redundant_build_rs_contract_scans(project_path),
            "cb-2138",
            comply_config,
        ),
    ]
}

/// CB-2139..CB-2145: GitHub milestone, triage linkage & agent rule-file hygiene (GH #2350).
fn build_github_triage_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) -> Vec<ComplianceCheck> {
    const IDS: [&str; 7] = [
        "cb-2139", "cb-2140", "cb-2141", "cb-2142", "cb-2143", "cb-2144", "cb-2145",
    ];
    super::check_github_triage::run_all_github_triage_checks(project_path)
        .into_iter()
        .zip(IDS)
        .map(|(check, id)| filter_check_by_config(check, id, comply_config))
        .collect()
}

/// CB-2146..CB-2149: WASM binary quality & baked-simulation checks (GH #2429).
fn build_wasm_baked_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) -> Vec<ComplianceCheck> {
    const IDS: [&str; 4] = ["cb-2146", "cb-2147", "cb-2148", "cb-2149"];
    super::check_wasm_baked::run_all_wasm_baked_checks(project_path)
        .into_iter()
        .zip(IDS)
        .map(|(check, id)| filter_check_by_config(check, id, comply_config))
        .collect()
}

/// CB-2150..CB-2155, CB-2157: Tarantula Faults LAB checks (GH #2508–#2511).
fn build_tarantula_fault_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) -> Vec<ComplianceCheck> {
    const IDS: [&str; 7] = [
        "cb-2150", "cb-2151", "cb-2152", "cb-2153", "cb-2154", "cb-2155", "cb-2157",
    ];
    super::check_tarantula_faults::run_all_tarantula_fault_checks(project_path)
        .into_iter()
        .zip(IDS)
        .map(|(check, id)| filter_check_by_config(check, id, comply_config))
        .collect()
}

/// CB-2160 & CB-2162: Narrowed foreign-repo-safe Rust optimization LAB checks (GH #2527).
fn build_rust_perf_checks(
    project_path: &Path,
    comply_config: &crate::models::comply_config::ComplyConfig,
) -> Vec<ComplianceCheck> {
    const IDS: [&str; 2] = ["cb-2160", "cb-2162"];
    super::check_rust_perf::run_all_rust_perf_checks(project_path)
        .into_iter()
        .zip(IDS)
        .map(|(check, id)| filter_check_by_config(check, id, comply_config))
        .collect()
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod comply_concurrency_tests {
    use super::*;
    use serial_test::serial;

    const KEY: &str = "PMAT_COMPLY_JOBS";

    /// Restores `PMAT_COMPLY_JOBS` on drop, so a failing assertion cannot leak
    /// the override into the rest of the suite. `#[serial]` on top of it because
    /// the process environment is shared state and these tests write to it —
    /// without both, a green run proves nothing about which value was read.
    struct JobsEnvGuard(Option<String>);

    impl JobsEnvGuard {
        fn set(value: &str) -> Self {
            let prev = std::env::var(KEY).ok();
            std::env::set_var(KEY, value);
            Self(prev)
        }
    }

    impl Drop for JobsEnvGuard {
        fn drop(&mut self) {
            match self.0.take() {
                Some(v) => std::env::set_var(KEY, v),
                None => std::env::remove_var(KEY),
            }
        }
    }

    /// The bound exists because an unbounded run peaked at 58.7 GB against this
    /// repo and ~94 GB against aprender, drove load average to 75 and tripped
    /// the machine's OOM guard. Memory scales LINEARLY with workers (~4 GB
    /// each), so "one worker per CPU" asks a 64-core box for 256 GB.
    #[test]
    #[serial]
    fn concurrency_is_bounded_regardless_of_machine_size() {
        let _guard = JobsEnvGuard::set("");
        std::env::remove_var(KEY);
        let jobs = comply_concurrency(13);
        assert!(
            jobs >= 1,
            "at least one worker must always run — refusing to check is worse than checking slowly"
        );
        assert!(
            jobs <= COMPLY_MAX_DEFAULT_JOBS,
            "default concurrency {jobs} exceeded the ceiling {COMPLY_MAX_DEFAULT_JOBS}; \
             on this machine that is ~{} GB of peak RSS",
            (jobs as u64 * COMPLY_BYTES_PER_WORKER) / (1024 * 1024 * 1024)
        );
    }

    /// More workers than groups is pure waste — they would idle while still
    /// costing their share of memory if anything were scheduled onto them.
    #[test]
    #[serial]
    fn concurrency_never_exceeds_the_group_count() {
        let _guard = JobsEnvGuard::set("");
        std::env::remove_var(KEY);
        assert_eq!(comply_concurrency(1), 1);
        assert!(comply_concurrency(2) <= 2);
    }

    /// The estimate is a default, not a policy. Anyone who knows their machine
    /// can raise or lower it.
    #[test]
    #[serial]
    fn env_override_wins() {
        let _guard = JobsEnvGuard::set("7");
        assert_eq!(
            comply_concurrency(13),
            7,
            "PMAT_COMPLY_JOBS must override the computed bound"
        );
    }

    /// The MEMORY half, which nothing pinned before (#1014).
    ///
    /// This is the bug as reported: a 48-core machine sized the run by CPU count
    /// and asked for ~4 GB x 48 = ~192 GB. The property is not "at most four
    /// workers" — that is the ceiling, and the ceiling alone would still let a
    /// 4-core laptop with 2 GB free start four 4 GB workers. It is that the
    /// bound falls with AVAILABLE MEMORY, independently of how many cores the
    /// box has.
    ///
    /// RED, replacing the `by_memory` term with `COMPLY_MAX_DEFAULT_JOBS`
    /// (i.e. deleting the memory bound and keeping only the ceiling):
    /// ```text
    /// 2 GB available on a 48-core box authorised 4 workers (~16 GB): the
    /// bound must fall with memory, not with core count
    /// ```
    /// Every other test in this module stays green under that mutation, which
    /// is why this one exists.
    #[test]
    fn the_bound_falls_with_available_memory_not_core_count() {
        const GB: u64 = 1024 * 1024 * 1024;
        let cramped = comply_concurrency_bound(Some(2 * GB), 48, 13);
        assert_eq!(
            cramped,
            1,
            "2 GB available on a 48-core box authorised {cramped} workers (~{} GB): the \
             bound must fall with memory, not with core count",
            (cramped as u64 * COMPLY_BYTES_PER_WORKER) / GB
        );

        // Counter-test: the memory term is a BOUND, not a cap that ignores the
        // machine. A box with room to spare still gets the ceiling, so the fix
        // cannot be "always one worker".
        assert_eq!(
            comply_concurrency_bound(Some(512 * GB), 48, 13),
            COMPLY_MAX_DEFAULT_JOBS,
            "a machine with ample free RAM must still reach the default ceiling"
        );

        // Monotone in memory, across the whole range: more headroom never buys
        // fewer workers.
        let mut prev = 0;
        for gb in [1_u64, 8, 16, 32, 64, 128, 256] {
            let jobs = comply_concurrency_bound(Some(gb * GB), 48, 13);
            assert!(
                jobs >= prev,
                "{gb} GB authorised {jobs} workers, less than the {prev} authorised by less \
                 memory"
            );
            assert!(jobs >= 1, "{gb} GB authorised no workers at all");
            prev = jobs;
        }
    }

    /// Where the reading cannot be taken (every non-Linux platform), the run is
    /// still bounded — by the ceiling, the core count and the group count. An
    /// unreadable `/proc/meminfo` must not read as "unlimited memory".
    #[test]
    fn an_unreadable_memory_reading_is_still_bounded() {
        assert_eq!(
            comply_concurrency_bound(None, 48, 13),
            COMPLY_MAX_DEFAULT_JOBS,
            "no memory reading must fall back to the ceiling, never to the core count"
        );
        assert_eq!(
            comply_concurrency_bound(None, 1, 13),
            1,
            "a single-core machine gets one worker whatever the memory reading"
        );
    }

    /// A garbage or zero override falls back to the computed bound rather than
    /// producing a zero-thread pool.
    #[test]
    #[serial]
    fn zero_or_garbage_override_falls_back() {
        for bad in ["0", "not-a-number", ""] {
            let _guard = JobsEnvGuard::set(bad);
            let jobs = comply_concurrency(13);
            assert!(
                (1..=COMPLY_MAX_DEFAULT_JOBS).contains(&jobs),
                "override {bad:?} produced {jobs} workers"
            );
        }
    }
}
