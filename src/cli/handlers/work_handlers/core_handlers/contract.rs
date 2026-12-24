#![cfg_attr(coverage_nightly, coverage(off))]
// Work contract and quality gate helpers

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

use crate::cli::handlers::work_contract::{
    ClauseKind, FileManifest, SubcontractingViolation, WorkContract,
};
use crate::cli::handlers::work_falsification::{
    baseline_numbers, capture_baseline, run_falsification_tests,
};
use crate::cli::handlers::work_ledger::{
    FalsificationLedger, FalsificationReceipt, FalsificationTrigger,
};
use crate::cli::handlers::work_quality_handlers::run_quality_gates_since;

use super::helpers::filter_unoverriden_failures;
use super::resolution::{print_blocked_result, print_warning_failures};

/// Create a work contract with baseline metrics and DbC triad (helper for handle_work_start)
#[allow(clippy::too_many_arguments)]
pub(super) async fn create_work_contract(
    project_path: &Path,
    item_id: &str,
    profile_override: Option<&str>,
    without: &[String],
    iteration: u32,
    implements: &[String],
    agent: Option<crate::cli::handlers::work_ledger::AgentProvenance>,
    level: Option<crate::cli::handlers::work_verification_level::VerificationLevel>,
) -> Result<()> {
    crate::cli::handlers::work_contract::check_excluded_ids(project_path, without)?;

    println!();
    println!("📋 Creating Work Contract (Popperian Falsification)...");

    // Component 27: resolve --implements tokens before touching the filesystem.
    // Fail fast with a clear aggregate message rather than creating a partially-bound contract.
    let bindings = if implements.is_empty() {
        Vec::new()
    } else {
        crate::cli::handlers::work_contract_binding::resolve_all(project_path, implements)?
    };

    let baseline_commit = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(project_path)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    // Write --profile override to config.toml if specified
    if let Some(profile_str) = profile_override {
        write_profile_override(project_path, profile_str)?;
    }
    crate::cli::handlers::work_contract::check_contract_settings(project_path, without)?;

    // Create v5.0 contract with DbC triad
    let mut contract = match WorkContract::with_dbc(
        item_id.to_string(),
        baseline_commit.clone(),
        project_path,
        without,
        iteration,
    ) {
        Ok(c) => c,
        // A flat contract would test the weaker limits without a word.
        Err(e) if e.is::<SubcontractingViolation>() => return Err(e),
        Err(e) => {
            println!("   ⚠️  DbC contract creation failed: {}", e);
            println!("   Falling back to v4.0 flat contract");
            let mut contract = WorkContract::new(item_id.to_string(), baseline_commit);
            contract.leave_out(project_path, without);
            for claim in &contract.excluded_claims {
                println!("   Left out: {} ({})", claim.id, claim.flag);
            }
            contract
        }
    };

    // MACS F1: record who started the work (declared-first provenance).
    contract.agent = agent;

    // Component 27: attach bindings before baseline + gates so downstream
    // machinery (future: inherited clauses) sees them.
    if !bindings.is_empty() {
        println!(
            "   🔗 Bound to {} provable-contract equation(s):",
            bindings.len()
        );
        for b in &bindings {
            println!(
                "      - {} (sha: {}...)",
                b.key(),
                &b.sha[..b.sha.len().min(12)]
            );
        }
        contract.implements = bindings;
    }
    // #1186: the claim follows the evidence — explicit --level, else L2 when
    // bound, else L1 — so `complete` can honour it without a hand edit.
    contract.verification_level = crate::cli::handlers::work_contract::initial_verification_level(
        level,
        !contract.implements.is_empty(),
    );
    println!("   🪜 Verification claim: {}", contract.verification_level);

    // Display profile and triad info
    if contract.is_dbc() {
        print_dbc_summary(&contract, without);
    }

    // Capture baseline metrics
    match capture_baseline(project_path).await {
        Ok((tdg, coverage, rust_score)) => {
            contract.baseline_tdg = tdg;
            contract.baseline_coverage = coverage;
            contract.baseline_rust_score = rust_score;
        }
        Err(e) => {
            println!("   ⚠️  Could not capture baseline metrics: {}", e);
        }
    }

    build_and_attach_manifest(project_path, &mut contract);

    // DBC §meyer_triad: Evaluate require clauses at Start phase
    if contract.is_dbc() {
        evaluate_require_clauses_at_start(project_path, &contract);
    }

    save_contract(project_path, &contract);
    Ok(())
}

/// Print what `work start` knows about the preconditions (Meyer triad §Start phase).
fn evaluate_require_clauses_at_start(project_path: &Path, contract: &WorkContract) {
    let lines = require_lines(project_path, contract);
    if !lines.is_empty() {
        println!("\n{}", lines.join("\n"));
    }
}

/// One line for each precondition, and the verdict. `work start` looks only for the `Cargo.toml`
/// of `require.compiles`. The others had a check mark and "precondition accepted".
fn require_lines(project_path: &Path, contract: &WorkContract) -> Vec<String> {
    use crate::cli::colors as c;
    let clauses: Vec<_> = contract
        .require
        .iter()
        .filter(|clause| clause.kind == ClauseKind::Require)
        .collect();
    if clauses.is_empty() {
        return Vec::new();
    }
    let count = clauses.len();
    let mut lines = vec![format!(
        "   {} Evaluating {count} require clause(s)...",
        c::label("🔍")
    )];
    let found = project_path.join("Cargo.toml").exists();
    let (mut checked, mut violated) = (0, false);
    for clause in clauses {
        let id = &clause.id;
        lines.push(if id != "require.compiles" {
            let line = format!("- {id}: {}, not checked here", clause.description);
            format!("      {}", c::dim(&line))
        } else if found {
            format!(
                "      {} {id}: {}",
                c::pass(""),
                c::dim("Cargo.toml exists")
            )
        } else {
            violated |= clause.blocking;
            format!(
                "      {} {id}: {}",
                c::fail(""),
                c::dim("Cargo.toml not found")
            )
        });
        checked += usize::from(id == "require.compiles");
    }
    lines.push(if violated {
        let warning = "Some require clauses failed — work may not complete cleanly";
        format!("   {}", c::warn(warning))
    } else {
        let verdict = format!("{checked} of {count} require clauses checked, none violated");
        format!("   {}", c::pass(&verdict))
    });
    lines
}

/// Display DbC triad summary after contract creation
fn print_dbc_summary(contract: &WorkContract, without: &[String]) {
    if let Some(profile) = &contract.profile {
        println!(
            "\n   Profile: {} ({})",
            profile.name(),
            if contract.version == "5.0" {
                "DbC v5.0"
            } else {
                "v4.0"
            }
        );
    }

    println!(
        "   require:   {} clauses (checked at start)",
        contract.require.len()
    );
    println!(
        "   invariant: {} clauses (checked at each checkpoint)",
        contract.invariant.len()
    );
    println!(
        "   ensure:    {} clauses (checked at completion)",
        contract.ensure.len()
    );

    if !contract.excluded_claims.is_empty() {
        println!(
            "   excluded:  {} claims (via --without)",
            contract.excluded_claims.len()
        );
    }

    if let Some(quality) = &contract.contract_quality {
        println!(
            "   quality:   {:.0}% ({}) [{}/{}]",
            quality.score * 100.0,
            quality.rating,
            quality.active_claims,
            quality.applicable_claims
        );
    }

    if !without.is_empty() {
        for id in without {
            println!("   --without {}", id);
        }
    }
}

/// Write the profile to .pmat-work/config.toml, and leave the other settings there as they are.
fn write_profile_override(project_path: &Path, profile: &str) -> Result<()> {
    let config_dir = project_path.join(".pmat-work");
    std::fs::create_dir_all(&config_dir)?;
    let config_path = config_dir.join("config.toml");
    let text = match std::fs::read_to_string(&config_path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("read {}", config_path.display())),
    };
    let not_changed = || format!("{} is not changed", config_path.display());
    let old: toml::Table = toml::from_str(&text).with_context(not_changed)?;
    let mut new = old.clone();
    let dbc = new
        .entry("dbc")
        .or_insert_with(|| toml::Table::new().into());
    let dbc = dbc.as_table_mut().context("`dbc` is not a section");
    dbc.with_context(not_changed)?
        .insert("profile".to_string(), profile.into());
    let text = crate::utils::toml_text::update(&text, &old, &new).with_context(not_changed)?;
    std::fs::write(&config_path, text)?;
    println!("   Profile override: {profile} (written to config.toml)");
    Ok(())
}

#[cfg(test)]
mod require_tests {
    use super::*;
    use crate::cli::handlers::work_contract::{claims_for_profile, ContractProfile, DbcConfig};

    /// `work start` named the violation, started the work all the same and tested the lower limit.
    #[tokio::test]
    async fn an_iteration_that_asks_for_less_is_refused() {
        let project = tempfile::tempdir().expect("tempdir");
        let root = project.path();
        std::fs::create_dir(root.join(".pmat-work")).expect("mkdir");
        let set = |profile: &str, percent: u32| {
            let text = format!(
                "[dbc]\nprofile = \"{profile}\"\nclaims = [\"ensure.coverage\"]\n\
                 [dbc.thresholds]\ncoverage_pct = {percent}\n"
            );
            std::fs::write(root.join(".pmat-work/config.toml"), text).expect("write");
        };
        let contract =
            |iteration| WorkContract::with_dbc("T-1".into(), "abc".into(), root, &[], iteration);
        let saved = || WorkContract::load(root, "T-1").expect("load");
        set("custom", 85);
        contract(1).expect("contract").save(root).expect("save");

        set("rust", 60);
        let refused = create_work_contract(root, "T-1", None, &[], 2, &[], None, None).await;
        let refused = format!("{:#}", refused.expect_err("60 is less than 85"));
        assert!(refused.contains("weakened: ensure.coverage"), "{refused}");
        assert_eq!(saved().thresholds.min_coverage_pct, 85.0);

        set("custom", 90);
        let second = contract(2).expect("90 is more than 85");
        assert_eq!(second.inherited_postconditions.len(), 1);
    }

    /// "✓ require.tests_exist: precondition accepted" stood there for a project without a test.
    #[test]
    fn a_precondition_that_nobody_checked_has_no_check_mark() {
        let project = tempfile::tempdir().expect("tempdir");
        let mut contract = WorkContract::new("T-1".into(), "abc".into());
        assert_eq!(
            require_lines(project.path(), &contract),
            Vec::<String>::new()
        );
        contract.require = claims_for_profile(&ContractProfile::Universal, &DbcConfig::default());

        let lines = require_lines(project.path(), &contract).join("\n");
        assert!(lines.contains("Cargo.toml not found"), "{lines}");
        assert!(
            lines.contains("At least one test exists, not checked here"),
            "{lines}"
        );
        assert!(lines.contains("Some require clauses failed"), "{lines}");
        assert!(!lines.contains('✓'), "{lines}");

        std::fs::write(project.path().join("Cargo.toml"), "").expect("write");
        let lines = require_lines(project.path(), &contract).join("\n");
        assert!(
            lines.contains("1 of 2 require clauses checked, none violated"),
            "{lines}"
        );
    }
}

#[cfg(test)]
mod profile_override_tests {
    use super::*;

    /// The file was replaced: the user's thresholds and comments were gone.
    #[test]
    fn other_settings_are_kept() {
        let project = tempfile::tempdir().expect("tempdir");
        let config = project.path().join(".pmat-work/config.toml");
        let read = || std::fs::read_to_string(&config).expect("read");
        write_profile_override(project.path(), "rust").expect("new file");
        assert_eq!(read(), "[dbc]\nprofile = \"rust\"\n");

        let mine = "# mine\n[dbc.thresholds]\ncoverage_pct = 80.0\n";
        std::fs::write(&config, mine).expect("write");
        write_profile_override(project.path(), "universal").expect("existing file");
        assert!(read().starts_with(mine), "{}", read());
        let kept = crate::cli::handlers::work_contract::DbcConfig::load(project.path());
        assert!(kept.profile_override.is_some());
        assert_eq!(kept.thresholds.coverage_pct, Some(80.0));

        std::fs::write(&config, "[dbc\n").expect("write");
        write_profile_override(project.path(), "rust").expect_err("broken file");
        assert_eq!(read(), "[dbc\n");
    }
}

/// Build file manifest and attach to contract (helper for create_work_contract)
pub(super) fn build_and_attach_manifest(project_path: &Path, contract: &mut WorkContract) {
    println!("   📂 Building file manifest...");
    match FileManifest::build(project_path) {
        Ok(manifest) => {
            let file_count = manifest.files.len();
            let protected_count = manifest.coverage_required.len();
            contract.baseline_file_manifest = manifest;
            println!(
                "      ✅ {} files tracked, {} protected from exclusion",
                file_count, protected_count
            );
        }
        Err(e) => {
            println!("   ⚠️  Could not build file manifest: {}", e);
        }
    }
}

/// Save contract to disk (helper for create_work_contract)
pub(super) fn save_contract(project_path: &Path, contract: &WorkContract) {
    match contract.save(project_path) {
        Ok(contract_path) => {
            println!("   ✅ Contract saved: {}", contract_path.display());
        }
        Err(e) => {
            println!("   ⚠️  Could not save contract: {}", e);
        }
    }
}

/// Run quality gates and report results (helper for handle_work_complete). `since` is the
/// commit at which the work started.
pub(super) async fn run_quality_check(
    project_path: &PathBuf,
    skip_quality: bool,
    since: &str,
) -> Result<()> {
    if skip_quality {
        println!("⚠️  Quality gates SKIPPED (--skip-quality)");
        println!();
        return Ok(());
    }

    println!("🔍 Running quality gates...");
    println!();

    match run_quality_gates_since(project_path, since).await {
        Ok(passed) => {
            if passed {
                println!("✅ All quality gates passed");
                println!();
            } else {
                anyhow::bail!("Quality gates failed. Fix issues or use --skip-quality to bypass.");
            }
        }
        Err(e) => {
            anyhow::bail!(
                "Quality gates could not run: {e:#}. Fix that or use --skip-quality to bypass."
            );
        }
    }
    Ok(())
}

/// Run contract-based falsification (helper for handle_work_complete)
///
/// Legacy mode (no contract) is now a hard error — users must run `pmat work start` first.
pub(super) async fn run_contract_falsification(
    project_path: &Path,
    item_id: &str,
    override_claims: &Option<Vec<String>>,
    ticket: &Option<String>,
    id: &str,
    agent: Option<crate::cli::handlers::work_ledger::AgentProvenance>,
) -> Result<()> {
    if !WorkContract::exists(project_path, item_id) {
        anyhow::bail!(
            "No work contract found for '{}'. Run 'pmat work start {}' to create one.\n\
             Contracts are required for falsification-gated completion.",
            item_id,
            id
        );
    }

    println!("📜 Loading Work Contract...");
    match WorkContract::load(project_path, item_id) {
        Ok(contract) => {
            println!(
                "   Baseline: {} ({})",
                contract
                    .baseline_commit
                    .get(..8.min(contract.baseline_commit.len()))
                    .unwrap_or(&contract.baseline_commit),
                baseline_numbers(contract.baseline_tdg, contract.baseline_coverage)
            );
            run_contract_tests(project_path, &contract, override_claims, ticket, id, agent).await
        }
        Err(e) => {
            anyhow::bail!(
                "Could not load contract for '{}': {}. Re-run 'pmat work start {}' to recreate.",
                item_id,
                e,
                id
            );
        }
    }
}

/// Run falsification tests against a loaded contract, produce receipt, gate on result
pub(super) async fn run_contract_tests(
    project_path: &Path,
    contract: &WorkContract,
    override_claims: &Option<Vec<String>>,
    ticket: &Option<String>,
    id: &str,
    agent: Option<crate::cli::handlers::work_ledger::AgentProvenance>,
) -> Result<()> {
    let report = run_falsification_tests(project_path, contract).await?;

    // Build immutable receipt, stamped with agent provenance and the
    // ticket's interruption events (MACS F1/E5) — every crossing of the
    // stochastic/deterministic boundary is attributable, and refusals or
    // model switches can never masquerade as a silent green path.
    let git_sha = crate::cli::handlers::work_ledger::get_current_git_sha(project_path);
    let ticket_events: Vec<crate::cli::handlers::work_ledger::AgentEvent> =
        FalsificationLedger::new(project_path)
            .load_events(&contract.work_item_id)
            .unwrap_or_default()
            .into_iter()
            .map(|record| record.event)
            .collect();
    let achieved = crate::quality::ladder_evidence::achieved_level(project_path, contract);
    let receipt = FalsificationReceipt::from_report(
        &report,
        git_sha,
        contract.work_item_id.clone(),
        FalsificationTrigger::WorkComplete,
        override_claims.as_ref(),
        ticket.as_ref(),
    )
    .with_agent(agent, ticket_events)
    .with_ladder(
        contract.verification_level.to_string(),
        achieved.to_string(),
    );

    // Persist receipt and append to global ledger
    let ledger = FalsificationLedger::new(project_path);
    let receipt_path = ledger.persist_receipt(&receipt)?;
    ledger.append_to_ledger(&receipt)?;

    // Gate on receipt summary
    if receipt.summary.allows_completion {
        println!(
            "✅ FALSIFICATION RESULT: PASSED ({}/{} claims validated)",
            receipt.summary.passed, receipt.summary.total
        );
        // A claim whose data source is absent tested nothing. Folding those
        // into "validated" is how the ladder came to report full corroboration
        // while most of its claims had not run.
        let unmeasured = receipt
            .summary
            .total
            .saturating_sub(receipt.summary.passed + receipt.summary.overridden);
        if unmeasured > 0 {
            println!(
                "   ℹ️  {} claim(s) NOT MEASURED (no data source; see per-claim output)",
                unmeasured
            );
        }
        if receipt.summary.overridden > 0 {
            println!(
                "   ⚠️  {} claim(s) overridden (ticket: {})",
                receipt.summary.overridden,
                ticket.as_deref().unwrap_or("unknown")
            );
        }
        print_warning_failures(&report);
        println!("   📋 Receipt: {}", receipt_path.display());
        println!();
        Ok(())
    } else {
        let failures = report.blocking_failures();
        let unoverrideable = filter_unoverriden_failures(&failures, override_claims.as_ref());
        print_blocked_result(&report, &unoverrideable, id);
        println!("   📋 Receipt: {}", receipt_path.display());

        // §6.2: Rescue protocol — attempt diagnosis for each failed postcondition
        attempt_rescue_for_failures(
            project_path,
            &contract.work_item_id,
            &contract.profile,
            &unoverrideable,
        );

        anyhow::bail!(
            "Work blocked: {} claim(s) failed or could not be measured. Fix them or use --override-claims with --ticket.",
            unoverrideable.len()
        )
    }
}

/// Attempt rescue protocol for failed postconditions (DbC §6.2).
///
/// A claim that could not be measured gets no diagnosis: its own message names what is missing.
///
/// For each blocking failure, determines the rescue strategy and executes
/// a diagnosis. Rescue never modifies code — it produces actionable guidance.
fn attempt_rescue_for_failures(
    project_path: &Path,
    work_item_id: &str,
    profile: &Option<crate::cli::handlers::work_contract::ContractProfile>,
    failures: &[&crate::cli::handlers::work_falsification::types::ClaimResult],
) {
    use crate::cli::handlers::work_contract::{
        execute_rescue, is_rescue_enabled, rescue_strategy_for, DbcConfig, RescueRecord,
    };

    let config = DbcConfig::load(project_path);
    if !is_rescue_enabled(profile, &config) {
        return;
    }

    // §6.2: Check rescue attempt limit (max 3 per work item)
    let existing_rescues = RescueRecord::load_all(project_path, work_item_id);
    if existing_rescues.len() >= 3 {
        println!();
        println!("⚠️  Rescue attempt limit reached (3/3). Manual resolution required.");
        return;
    }

    let mut any_rescue = false;
    for failure in failures.iter().filter(|f| f.result.falsified) {
        if let Some(strategy) = rescue_strategy_for(&failure.method) {
            if !any_rescue {
                println!();
                println!("🚑 Rescue Protocol (DbC §6.2):");
                any_rescue = true;
            }

            let record = execute_rescue(project_path, work_item_id, &failure.hypothesis, &strategy);
            println!("   [{}] Strategy: {}", failure.hypothesis, strategy);
            println!("      {}", record.diagnosis.summary);
            for action in &record.diagnosis.suggested_actions {
                println!("      → {}", action);
            }

            // Persist rescue record for audit trail
            if let Ok(path) = record.save(project_path) {
                println!("      📋 Rescue record: {}", path.display());
            }
        }
    }
    if any_rescue {
        println!(
            "   Attempt {}/{} for this work item.",
            existing_rescues.len() + 1,
            3
        );
        println!();
    }
}

#[cfg(test)]
mod rescue_tests {
    use super::*;
    use crate::cli::handlers::work_contract::{
        ContractProfile, EvidenceType, FalsificationMethod, FalsificationResult, RescueRecord,
    };
    use crate::cli::handlers::work_falsification::types::ClaimResult;

    /// "Dead code detected — remove unused functions" was the advice when nothing had looked.
    #[test]
    fn a_claim_that_was_not_measured_gets_no_diagnosis() {
        let dir = tempfile::tempdir().expect("tempdir");
        let claim = |result| ClaimResult {
            index: 1,
            hypothesis: "No dead code".to_string(),
            method: FalsificationMethod::DeadCodeDetection,
            result,
            is_blocking: true,
        };
        let records = |claim: &ClaimResult| {
            attempt_rescue_for_failures(dir.path(), "T-1", &Some(ContractProfile::Pmat), &[claim]);
            RescueRecord::load_all(dir.path(), "T-1").len()
        };
        let unmeasured = FalsificationResult::unmeasured("no source file was found");
        assert_eq!(records(&claim(unmeasured)), 0);
        let evidence = EvidenceType::NumericComparison {
            actual: 1.0,
            threshold: 0.0,
        };
        let failed = FalsificationResult::failed("1 unused function", evidence);
        assert_eq!(records(&claim(failed)), 1);
    }
}

#[cfg(test)]
mod receipt_level_tests {
    use super::*;
    use crate::cli::handlers::work_verification_level::VerificationLevel;

    /// MACS-006 (spec test `ledger::receipt_records_both_levels`): driving the
    /// real completion path writes a receipt that records BOTH the level the
    /// ticket claimed and the level its evidence earned, and the two differ
    /// when the evidence falls short of the claim.
    #[tokio::test]
    async fn receipt_records_both_levels() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut contract = WorkContract::new("MACS-LEVELS".to_string(), "deadbeef".to_string());
        contract.claims.clear();
        contract.verification_level = VerificationLevel::L3;

        // No bound equation: the evidence earns L1, below the claimed L3.
        run_contract_tests(dir.path(), &contract, &None, &None, "MACS-LEVELS", None).await?;

        let receipt = FalsificationLedger::new(dir.path())
            .latest_receipt("MACS-LEVELS")?
            .ok_or_else(|| anyhow::anyhow!("completion wrote no receipt"))?;
        assert_eq!(receipt.claimed_level.as_deref(), Some("L3"));
        assert_eq!(receipt.achieved_level.as_deref(), Some("L1"));
        assert!(
            receipt.verify_integrity(),
            "the levels are sealed into the content hash"
        );
        Ok(())
    }
}
