#![cfg_attr(coverage_nightly, coverage(off))]
// Public handler functions for work commands

use crate::cli::colors as c;
use crate::models::roadmap::ItemStatus;
use crate::services::hook_manager;
use crate::services::roadmap_service::RoadmapService;
use anyhow::{Context, Result};
use std::path::PathBuf;

use super::commit::{auto_commit_work_files, capture_commit_metadata, update_changelog};
use super::contract::{create_work_contract, run_contract_falsification, run_quality_check};
use super::github::detect_github_repo;
use super::helpers::{create_specification_template, validate_override_accountability};
use super::resolution::{resolve_github_issue, resolve_yaml_ticket};
use crate::cli::handlers::work_ledger::FalsificationLedger;

/// Handle work init command
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_init(
    github_repo: Option<String>,
    no_github: bool,
    path: Option<PathBuf>,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");

    println!(
        "{}",
        c::label("🚀 Initializing unified GitHub/YAML workflow...")
    );
    println!();

    // Create roadmap service
    let service = RoadmapService::new(&roadmap_path);

    // Check if already initialized
    if service.exists() {
        println!(
            "{}",
            c::warn(&format!(
                "Roadmap already exists at: {}",
                c::path(&roadmap_path.display().to_string())
            ))
        );
        println!(
            "   {}",
            c::dim("Use `pmat work status` to view current items")
        );
        return Ok(());
    }

    // Determine GitHub configuration
    let github_enabled = !no_github;
    let repo = if github_enabled {
        match github_repo {
            Some(r) => Some(r),
            None => {
                // Try to detect from git remote
                detect_github_repo(&project_path)?
            }
        }
    } else {
        None
    };

    // Initialize roadmap
    service.initialize(repo.clone())?;

    println!(
        "{}",
        c::pass(&format!(
            "Created roadmap: {}",
            c::path(&roadmap_path.display().to_string())
        ))
    );

    // Install commit-msg hook
    match hook_manager::install_commit_msg_hook(&project_path) {
        Ok(()) => {
            println!("{}", c::pass("Installed commit-msg hook"));
        }
        Err(e) => {
            println!(
                "{}",
                c::warn(&format!("Failed to install commit-msg hook: {}", e))
            );
            println!(
                "   {}",
                c::dim("Workflow will work, but commit messages won't be validated")
            );
        }
    }

    println!();

    // Display configuration
    println!("{}", c::subheader("📋 Configuration:"));
    println!(
        "   GitHub integration: {}",
        if github_enabled {
            format!("{}✅ enabled{}", c::GREEN, c::RESET)
        } else {
            format!("{}❌ disabled{}", c::RED, c::RESET)
        }
    );
    if let Some(r) = &repo {
        println!("   GitHub repository: {}", c::path(r));
    }
    println!();

    // Next steps
    println!("{}", c::subheader("🎯 Next steps:"));
    println!("   1. Create GitHub issue or edit roadmap.yaml");
    println!("   2. Start work: pmat work start <issue-number-or-ticket-id>");
    println!("   3. Continue: pmat work continue <id>");
    println!("   4. Complete: pmat work complete <id>");
    println!();

    if github_enabled && repo.is_none() {
        println!(
            "{}",
            c::dim("💡 Tip: name your GitHub repository in roadmap.yaml:")
        );
        println!("   {}", c::dim("github_repo: owner/repo"));
        println!();
    }

    Ok(())
}

/// Handle work start command
#[allow(clippy::too_many_arguments)]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_start(
    id: String,
    with_spec: bool,
    epic: bool,
    path: Option<PathBuf>,
    create_github: bool,
    profile_override: Option<String>,
    without: Vec<String>,
    iteration: u32,
    implements: Vec<String>,
    agent: crate::cli::handlers::work_ledger::DeclaredAgent,
    level: Option<String>,
) -> Result<()> {
    if id.trim().is_empty() {
        anyhow::bail!(
            "`pmat work start` needs a ticket: an issue number, or a name such as `my-feature`"
        );
    }
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    crate::services::github_comply::pr_cap::guard_pr_cap_at(&project_path)?;
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);
    let explicit_level = level
        .as_deref()
        .map(crate::cli::handlers::work_contract::parse_level_arg)
        .transpose()?;

    println!(
        "{}",
        c::label(&format!("🚀 Starting work on: {}", c::path(&id)))
    );
    println!();

    let roadmap = service.load()?;

    // §11.4: Warn if another work item is already in-progress
    let active_items: Vec<_> = roadmap
        .roadmap
        .iter()
        .filter(|item| matches!(item.status, ItemStatus::InProgress) && item.id != id)
        .collect();
    if !active_items.is_empty() {
        println!(
            "{}",
            c::warn(&format!(
                "{} other item(s) already in-progress:",
                active_items.len()
            ))
        );
        for item in &active_items {
            println!("   - {} ({})", c::path(&item.id), item.title);
        }
        println!(
            "   {}",
            c::dim("Consider completing them first with `pmat work complete`.")
        );
        println!();
    }

    let is_github_issue = id.parse::<u64>().is_ok();

    let mut item = if is_github_issue {
        let issue_num: u64 = id.parse()?;
        resolve_github_issue(&roadmap, issue_num).await
    } else {
        resolve_yaml_ticket(&service, &id, &roadmap, create_github).await?
    };

    if epic {
        item.item_type = crate::models::roadmap::ItemType::Epic;
        println!("{} Created as epic: {}", c::label("📦"), item.title);
        println!(
            "   {}",
            c::dim("Add subtasks manually to roadmap.yaml or use future commands")
        );
    }

    // `pmat work add --level` records the claim as a `level:<L>` label until the
    // contract exists; an explicit --level on start wins over it.
    let claimed_level = match explicit_level {
        Some(l) => Some(l),
        None => item
            .labels
            .iter()
            .find_map(|l| l.strip_prefix("level:"))
            .map(crate::cli::handlers::work_contract::parse_level_arg)
            .transpose()?,
    };
    create_work_contract(
        &project_path,
        &item.id,
        profile_override.as_deref(),
        &without,
        iteration,
        &implements,
        crate::cli::handlers::work_ledger::resolve_agent_provenance(&agent),
        claimed_level,
    )
    .await?;

    // #1472: the status write is the LAST state change. A run that fails or is
    // killed while building the contract must not leave the ticket InProgress.
    // #1426: one row spliced in; a whole-model save re-quoted every other row.
    service.upsert_item_in_place(&item)?;
    println!(
        "{}",
        c::pass(&format!(
            "Updated roadmap: {}",
            c::path(&roadmap_path.display().to_string())
        ))
    );

    if with_spec {
        create_spec_if_needed(&project_path, &item, &id, is_github_issue)?;
    }

    print_work_start_next_steps(&id);
    Ok(())
}

/// Create specification file if it does not exist (helper for handle_work_start)
fn create_spec_if_needed(
    project_path: &std::path::Path,
    item: &crate::models::roadmap::RoadmapItem,
    id: &str,
    is_github_issue: bool,
) -> Result<()> {
    let spec_path = if is_github_issue {
        project_path.join(format!(
            "docs/specifications/{:03}-spec.md",
            item.github_issue.expect("internal error")
        ))
    } else {
        project_path.join(format!("docs/specifications/{}-spec.md", id.to_lowercase()))
    };

    if !spec_path.exists() {
        create_specification_template(&spec_path.to_path_buf(), item)?;
        println!(
            "{}",
            c::pass(&format!(
                "Created specification: {}",
                c::path(&spec_path.display().to_string())
            ))
        );
    } else {
        println!(
            "   Specification exists: {}",
            c::path(&spec_path.display().to_string())
        );
    }
    Ok(())
}

/// Print next steps after work start (helper for handle_work_start)
fn print_work_start_next_steps(id: &str) {
    println!();
    println!("{}", c::subheader("🎯 Next steps:"));
    println!("   1. Review specification (if created)");
    println!(
        "   2. Write failing tests ({}RED{} phase)",
        c::RED,
        c::RESET
    );
    println!(
        "   3. Implement feature ({}GREEN{} phase)",
        c::GREEN,
        c::RESET
    );
    println!("   4. Refactor ({}REFACTOR{} phase)", c::YELLOW, c::RESET);
    println!("   5. Continue: pmat work continue {}", id);
    println!("   6. Complete: pmat work complete {}", id);
    println!();
}

/// Handle `pmat work delegate` (MACS-019): hand a ticket to another agent by
/// writing the handoff bundle and the provenance boundary. (The doc comment
/// here used to read "Handle work continue command".)
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_delegate(id: String, agy: bool, path: Option<PathBuf>) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    crate::services::github_comply::pr_cap::guard_pr_cap_at(&project_path)?;
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);

    // #985: this used to print "✅ MACS-019: Task delegated and provenance
    // boundaries preserved." after discarding the item, writing nothing. The
    // delegation now lives in the ledger (work_ledger_delegate.rs): it writes
    // the handoff bundle that carries the forwarded task context, appends the
    // provenance boundary to the ticket's events.jsonl, and refuses outright
    // when the delegating agent is unidentified.
    let item = service
        .find_item(&id)?
        .with_context(|| format!("Item not found: {}", id))?;

    crate::cli::handlers::work_ledger::run_work_delegate(&item, agy, &project_path)
}

pub async fn handle_work_continue(id: String, path: Option<PathBuf>) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);

    println!(
        "{}",
        c::label(&format!("🔄 Continuing work on: {}", c::path(&id)))
    );
    println!();

    // Find item
    let item = service
        .find_item(&id)?
        .with_context(|| format!("Item not found: {}", id))?;

    // Display progress
    let completion = item.completion_percentage();
    println!(
        "{} Progress: {}% complete",
        c::subheader("📊"),
        c::number(&completion.to_string())
    );
    println!("   {} {:?}", c::label("Status:"), item.status);
    println!("   {} {}", c::label("Title:"), item.title);
    if let Some(spec) = &item.spec {
        println!(
            "   {} {}",
            c::label("Spec:"),
            c::path(&spec.display().to_string())
        );
    }
    println!();

    // Show acceptance criteria
    if !item.acceptance_criteria.is_empty() {
        println!("{}", c::subheader("📋 Acceptance Criteria:"));
        for (i, criterion) in item.acceptance_criteria.iter().enumerate() {
            println!("   {}. {}", c::number(&(i + 1).to_string()), criterion);
        }
        println!();
    }

    // Show phases
    if !item.phases.is_empty() {
        println!("{}", c::subheader("📌 Phases:"));
        for phase in &item.phases {
            let emoji = match phase.status {
                ItemStatus::Completed => format!("{}✅{}", c::GREEN, c::RESET),
                ItemStatus::InProgress => "⏳".to_string(),
                _ => format!("{}⬜{}", c::DIM, c::RESET),
            };
            println!(
                "   {} {} ({}%)",
                emoji,
                phase.name,
                c::number(&phase.completion.to_string())
            );
        }
        println!();
    }

    // Show subtasks (for epics)
    if !item.subtasks.is_empty() {
        println!("{}", c::subheader("📦 Subtasks:"));
        for subtask in &item.subtasks {
            let emoji = match subtask.status {
                ItemStatus::Completed => format!("{}✅{}", c::GREEN, c::RESET),
                ItemStatus::InProgress => "⏳".to_string(),
                _ => format!("{}⬜{}", c::DIM, c::RESET),
            };
            println!(
                "   {} {} ({}%)",
                emoji,
                subtask.title,
                c::number(&subtask.completion.to_string())
            );
        }
        println!();
    }

    // Next steps
    println!("{}", c::subheader("🎯 Next steps:"));
    println!("   Continue working on: {}", item.title);
    println!("   When done: pmat work complete {}", id);
    println!();

    Ok(())
}

/// Handle work checkpoint command (DbC §4.2 — invariant evaluation)
///
/// Evaluates all invariant clauses from the contract at the current point in time.
/// Results are persisted to `.pmat-work/{id}/checkpoints/` for audit trail.
/// Invariant failures are reported but do not halt work — they accumulate
/// and block completion at `work complete`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_checkpoint(
    id: String,
    path: Option<PathBuf>,
    agent: crate::cli::handlers::work_ledger::DeclaredAgent,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));

    println!(
        "{}",
        c::label(&format!(
            "🔍 Running invariant checkpoint for: {}",
            c::path(&id)
        ))
    );
    println!();

    let mut record = super::checkpoint::run_checkpoint(&project_path, &id)?;
    let contract = crate::cli::handlers::work_contract::WorkContract::load(&project_path, &id)?;
    let lines = super::checkpoint::invariant_lines(&contract, &record.invariant_results);
    record.agent = crate::cli::handlers::work_ledger::resolve_agent_provenance(&agent);

    // Display results
    if lines.is_empty() {
        println!(
            "   ℹ️  {}",
            c::dim("No invariant clauses in contract (v4.0 or no invariants defined)")
        );
        println!(
            "   {}",
            c::dim("Use --profile rust or --profile pmat for invariant checking")
        );
        println!();
        return Ok(());
    }

    println!("{}\n", lines.join("\n"));

    let checkpoint_path = record.save(&project_path)?;

    if record.all_invariants_hold {
        println!(
            "{}",
            c::pass(&format!(
                "Checkpoint recorded. {} of {} invariants evaluated, none violated.",
                record.invariant_results.len(),
                lines.len()
            ))
        );
    } else {
        let failed_count = record
            .invariant_results
            .iter()
            .filter(|r| !r.passed)
            .count();
        println!(
            "{}",
            c::warn(&format!(
                "{} invariant(s) violated. Fix before completion.",
                failed_count
            ))
        );
    }

    // Display drift bound if available (DBC spec §13.5)
    if let Some(drift_bound) = record.drift_bound {
        println!(
            "   {} {}  |  {} {}  |  {} {}",
            c::label("Iteration:"),
            c::number(&record.iteration.to_string()),
            c::label("Git SHA:"),
            c::dim(&record.git_sha[..8.min(record.git_sha.len())]),
            c::label("Drift:"),
            c::number(&format!("{:.2}", drift_bound))
        );
    } else {
        println!(
            "   {} {}  |  {} {}",
            c::label("Iteration:"),
            c::number(&record.iteration.to_string()),
            c::label("Git SHA:"),
            c::dim(&record.git_sha[..8.min(record.git_sha.len())])
        );
    }
    println!(
        "   {} {}",
        c::label("Checkpoint:"),
        c::path(&checkpoint_path.display().to_string())
    );
    println!();

    Ok(())
}

/// Handle standalone falsification (does NOT complete the work item)
///
/// Runs the full Popperian falsification protocol and produces a receipt,
/// but does not mark the item as completed or update the roadmap.
/// Use `pmat work complete` to both falsify AND close the item.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_falsify(
    id: String,
    override_claims: Option<Vec<String>>,
    ticket: Option<String>,
    path: Option<PathBuf>,
    agent: crate::cli::handlers::work_ledger::DeclaredAgent,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));

    validate_override_accountability(&override_claims, &ticket, &id)?;

    println!(
        "{}",
        c::label(&format!("🔬 Running falsification for: {}", c::path(&id)))
    );
    println!();

    let provenance = crate::cli::handlers::work_ledger::resolve_agent_provenance(&agent);
    run_contract_falsification(
        &project_path,
        &id,
        &override_claims,
        &ticket,
        &id,
        provenance,
    )
    .await
}

/// Handle work complete command
///
/// Popperian Falsification Protocol:
/// - Quality gates can be skipped (--skip-quality)
/// - Falsification ALWAYS runs (cannot be skipped)
/// - Overrides require accountability (--override-claims + --ticket)
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_complete(
    id: String,
    skip_quality: bool,
    override_claims: Option<Vec<String>>,
    ticket: Option<String>,
    path: Option<PathBuf>,
    agent: crate::cli::handlers::work_ledger::DeclaredAgent,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));

    // GH #630: record the working tree before anything below writes to it, so
    // the github-sync claim is judged on the user's work rather than on the
    // caches, ledger, receipts, roadmap and CHANGELOG this run is about to
    // produce. Must stay the first statement that touches the project, and the
    // guard must outlive the falsification run below.
    let _tree_snapshot =
        crate::cli::handlers::work_falsification::snapshot_working_tree(&project_path);

    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);

    validate_override_accountability(&override_claims, &ticket, &id)?;

    println!(
        "{}",
        c::pass(&format!("Completing work on: {}", c::path(&id)))
    );
    println!();

    let mut item = service
        .find_item(&id)?
        .with_context(|| format!("Item not found: {}", id))?;

    // DBC §work_lifecycle: Validate state transition (Planned→Completed is INVALID)
    if !item.status.can_transition_to(ItemStatus::Completed) {
        anyhow::bail!(
            "Invalid transition: {} → Completed. \
             Item must be InProgress or Review to complete. \
             Current status: {}. Run 'pmat work start {}' first.",
            item.status.display_name(),
            item.status.display_name(),
            id
        );
    }

    // #1186: the ladder comparison needs no build; it runs before the quality
    // gates so an over-claim is refused in milliseconds, not after ~100 s.
    // MACS F2: a ticket cannot close above its evidenced ladder level.
    // Also before the fresh-receipt fast path — the claim is checked on
    // every completion attempt. Fail CLOSED: a contract that exists but
    // fails to deserialize must not silently skip the gate (adversarial-
    // review fix). A genuinely contract-less (legacy v4.0) ticket has no
    // ladder claim to gate, so absence is the only allowed skip.
    let mut started_at = String::new();
    if crate::cli::handlers::work_contract::WorkContract::exists(&project_path, &item.id) {
        let contract =
            crate::cli::handlers::work_contract::WorkContract::load(&project_path, &item.id)
                .with_context(|| {
                    format!(
                        "ladder gate: contract for '{}' exists but could not be read; \
                         refusing to complete (fix or re-run `pmat work start`)",
                        item.id
                    )
                })?;
        crate::quality::ladder_evidence::check_ladder_shortfall(&project_path, &contract)?;
        started_at = contract.baseline_commit;
    }

    run_quality_check(&project_path, skip_quality, &started_at).await?;

    // DbC §4.3: Final invariant check before postcondition evaluation
    run_final_invariant_check(&project_path, &item.id)?;

    // MACS E5: unacknowledged refusal events block completion. Runs before
    // the fresh-receipt fast path below so it can never be bypassed.
    check_unacked_refusals(&project_path, &item.id)?;

    // O(1) freshness check: skip re-running falsification if a fresh receipt exists
    let ledger = FalsificationLedger::new(&project_path);
    let current_sha = crate::cli::handlers::work_ledger::get_current_git_sha(&project_path);
    if ledger.has_fresh_receipt(&item.id, &current_sha)? {
        println!(
            "{}",
            c::pass(&format!(
                "Fresh falsification receipt found (matches HEAD {})",
                c::dim(&current_sha[..8.min(current_sha.len())])
            ))
        );
        println!("   {}", c::dim("Skipping re-run (receipt still valid)"));
        println!();
    } else {
        let provenance = crate::cli::handlers::work_ledger::resolve_agent_provenance(&agent);
        run_contract_falsification(
            &project_path,
            &item.id,
            &override_claims,
            &ticket,
            &id,
            provenance,
        )
        .await?;
    }

    // Mark as completed
    item.status = ItemStatus::Completed;
    item.updated = jiff::Timestamp::now().to_string();

    // #1426: one row spliced in; a whole-model save re-quoted every other row.
    service.upsert_item_in_place(&item)?;

    println!(
        "{}",
        c::pass(&format!("Marked as complete: {}", item.title))
    );
    println!(
        "{}",
        c::pass(&format!(
            "Updated roadmap: {}",
            c::path(&roadmap_path.display().to_string())
        ))
    );

    // Capture commit metadata
    println!();
    println!("   {} Capturing commit metadata...", c::subheader("📊"));
    let metadata = capture_commit_metadata(&project_path, &item).await?;
    for (name, score) in [("TDG", metadata.tdg_score), ("Repo", metadata.repo_score)] {
        if let Some(score) = score {
            let score = c::number(&format!("{score:.1}/100"));
            println!("      {} {name} Score: {score}", c::pass(""));
        }
    }
    if let Some(rust_score) = metadata.rust_project_score {
        println!(
            "      {} Rust Project Score: {}",
            c::pass(""),
            c::number(&format!(
                "{rust_score:.1}/{:.0}",
                crate::services::rust_project_score::rubric_max_points()
            ))
        );
    }
    let meta_file = project_path
        .join(".pmat-metrics")
        .join("commit-*-meta.json");
    println!(
        "{}",
        c::pass(&format!(
            "Commit metadata: {}",
            c::path(&meta_file.display().to_string())
        ))
    );

    // DBC spec §13.4: Final contract scoring
    if let Ok(contract) =
        crate::cli::handlers::work_contract::WorkContract::load(&project_path, &item.id)
    {
        let score = crate::cli::handlers::work_contract::score_contract(&contract, &project_path);
        println!(
            "   {} {:.2} ({})",
            c::label("Contract Score:"),
            c::number(&format!("{:.2}", score.total)),
            c::grade(&score.grade.to_string())
        );
    }

    update_changelog(&project_path, &item);

    // Auto-commit modified tracked files to prevent circular dependency (#223)
    // pmat work complete modifies roadmap.yaml and optionally CHANGELOG.md,
    // which leaves the working tree dirty. Auto-committing prevents the user
    // from having to manually commit these pmat-generated changes.
    auto_commit_work_files(&project_path, &item, &id, &metadata);

    Ok(())
}

/// Plain-text chain-of-thought lines for `pmat work status <id>` (MACS-007).
/// Reads the ticket's contract and renders every step through the v2-aware
/// parser, so legacy prose steps appear (annotated L0) beside v2 steps.
/// Empty when the ticket has no contract or no steps.
fn cot_status_lines(project_path: &std::path::Path, id: &str) -> Vec<String> {
    let contract_path = project_path
        .join(".pmat-work")
        .join(id)
        .join("contract.json");
    let Some(value) = std::fs::read_to_string(contract_path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        return Vec::new();
    };
    crate::models::work_cot::parse_steps(&value)
        .iter()
        .map(|s| {
            format!(
                "{}: {} => {} [{}]",
                s.id, s.assumption, s.implication, s.evidence_method
            )
        })
        .collect()
}

/// Print the chain-of-thought block of `pmat work status <id>`, if any.
fn print_cot_status(project_path: &std::path::Path, id: &str) {
    let cot = cot_status_lines(project_path, id);
    if cot.is_empty() {
        return;
    }
    println!("   {}", c::label("Chain of thought:"));
    for line in cot {
        println!("     {line}");
    }
}

/// Handle work status command
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_status(
    id: Option<String>,
    path: Option<PathBuf>,
    active: bool,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let branch_ticket = id
        .is_none()
        .then(|| super::branch_ticket::active_ticket(&project_path))
        .flatten();
    let service = RoadmapService::new(&roadmap_path);

    let roadmap = service.load()?;

    // FLOW-012 P1 (#1591): the branch is the ticket. With no id and no --active, a branch
    // named work/<ID> names the item whose status is shown, with no declaration file.
    let id = match id {
        None if !active => ticket_from_branch(&project_path)
            .filter(|b| roadmap.roadmap.iter().any(|i| i.id.eq_ignore_ascii_case(b))),
        other => other,
    };

    if let Some(item_id) = id {
        // Show specific item
        let item = roadmap
            .find_item(&item_id)
            .with_context(|| format!("Item not found: {}", item_id))?;

        println!("{} Status for: {}", c::subheader("📊"), c::path(&item.id));
        println!();
        println!("   {} {}", c::label("Title:"), item.title);
        println!("   {} {:?}", c::label("Status:"), item.status);
        println!("   {} {:?}", c::label("Priority:"), item.priority);
        println!(
            "   {} {}%",
            c::label("Progress:"),
            c::number(&item.completion_percentage().to_string())
        );
        if let Some(gh) = item.github_issue {
            println!("   {} #{}", c::label("GitHub:"), c::number(&gh.to_string()));
        }
        print_cot_status(&project_path, &item.id);
        println!();
    } else {
        // Show all items
        if let Some(t) = &branch_ticket {
            println!(
                "{} Active ticket (from branch): {}",
                c::subheader("🎫"),
                c::path(t)
            );
            println!();
        }
        let items: Vec<_> = if active {
            roadmap
                .roadmap
                .iter()
                .filter(|item| {
                    matches!(
                        item.status,
                        ItemStatus::InProgress | ItemStatus::Planned | ItemStatus::Blocked
                    )
                })
                .collect()
        } else {
            roadmap.roadmap.iter().collect()
        };

        if items.is_empty() {
            println!("{} No items found", c::subheader("📋"));
            println!();
            println!("   {}", c::dim("Start work with: pmat work start <id>"));
            return Ok(());
        }

        println!(
            "{} Roadmap items: {} total",
            c::subheader("📋"),
            c::number(&items.len().to_string())
        );
        println!();

        for item in items {
            let emoji = match item.status {
                ItemStatus::Completed => format!("{}✅{}", c::GREEN, c::RESET),
                ItemStatus::InProgress => "⏳".to_string(),
                ItemStatus::Planned => "📋".to_string(),
                ItemStatus::Blocked => format!("{}🚫{}", c::RED, c::RESET),
                ItemStatus::Review => "👀".to_string(),
                ItemStatus::Cancelled => format!("{}❌{}", c::RED, c::RESET),
            };

            let progress = item.completion_percentage();

            // Truncate long IDs for display (show first 30 chars + "...")
            // Use chars() to avoid Unicode boundary panics (issue #128)
            let display_id = if item.id.chars().count() > 30 {
                format!("{}...", item.id.chars().take(30).collect::<String>())
            } else {
                item.id.clone()
            };

            println!(
                "   {} [{}] {} ({}%)",
                emoji,
                c::path(&display_id),
                item.title,
                c::number(&progress.to_string())
            );
            if item.is_github_synced() {
                println!(
                    "      {} #{}",
                    c::label("GitHub:"),
                    c::number(&item.github_issue.expect("internal error").to_string())
                );
            }
        }
        println!();
    }

    Ok(())
}

/// Run final invariant check before completion (DbC §4.3).
///
/// Evaluates all invariant clauses and persists a checkpoint record.
/// If any invariant fails, completion is blocked.
fn run_final_invariant_check(project_path: &std::path::Path, item_id: &str) -> Result<()> {
    use crate::cli::handlers::work_contract::WorkContract;

    // Only run invariant check for v5.0 contracts with invariant clauses
    if let Ok(contract) = WorkContract::load(project_path, item_id) {
        // §12.1: Contract quality check — warn if too many claims excluded
        if let Some(quality) = &contract.contract_quality {
            let pct = quality.score * 100.0;
            if pct < 50.0 {
                println!(
                    "{}",
                    c::warn(&format!(
                        "Contract quality LOW: {} ({}) — {}/{} claims active",
                        c::number(&format!("{:.0}%", pct)),
                        quality.rating,
                        quality.active_claims,
                        quality.applicable_claims
                    ))
                );
                println!(
                    "   {}",
                    c::dim("Consider removing --without exclusions for stronger guarantees.")
                );
                println!();
            }
        }

        if contract.is_dbc() && !contract.invariant.is_empty() {
            println!("{}", c::label("🔍 Evaluating invariants (final check)..."));

            let (results, all_pass) =
                super::checkpoint::evaluate_final_invariants(project_path, &contract);

            let lines = super::checkpoint::invariant_lines(&contract, &results);
            println!("{}", lines.join("\n"));

            if all_pass {
                println!(
                    "   {}",
                    c::pass(&format!(
                        "{} of {} invariants evaluated here, none violated",
                        results.len(),
                        lines.len()
                    ))
                );
                println!();
            } else {
                let failed: Vec<_> = results.iter().filter(|r| !r.passed).collect();
                println!();
                anyhow::bail!(
                    "Invariant violation: {} invariant(s) failed. Fix before completing.\n  {}",
                    failed.len(),
                    failed
                        .iter()
                        .map(|r| format!("{}: {}", r.clause_id, r.explanation))
                        .collect::<Vec<_>>()
                        .join("\n  ")
                );
            }
        }
    }
    Ok(())
}

/// MACS-003 completion gate: a Refusal event with no matching Ack blocks
/// completion (spec E5 — a refusal-terminated turn must map to a paused
/// ticket, never a completed one). Runs on every `work complete`, including
/// the fresh-receipt fast path.
fn check_unacked_refusals(project_path: &std::path::Path, item_id: &str) -> Result<()> {
    let ledger = FalsificationLedger::new(project_path);
    let unacked = ledger.unacked_refusals(item_id)?;
    if unacked.is_empty() {
        return Ok(());
    }
    let listing: Vec<String> = unacked
        .iter()
        .map(|r| format!("  - {} (recorded {})", r.id, r.recorded_at))
        .collect();
    anyhow::bail!(
        "Completion blocked: {} unacknowledged refusal event(s) on '{}' (MACS E5):\n{}\n\
         Acknowledge with: pmat work event {} --ack-event <id> --reason \"<root cause + disposition>\"",
        unacked.len(),
        item_id,
        listing.join("\n"),
        item_id
    );
}

/// Handle `pmat work event` (MACS-003): record an agent interruption event
/// (refusal, model switch, session restart, workflow spawn) or acknowledge
/// a prior one. Events are append-only journal lines under
/// `.pmat-work/<TICKET>/events.jsonl`.
#[allow(clippy::too_many_arguments)]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_event(
    id: Option<String>,
    event_type: Option<String>,
    note: Option<String>,
    from: Option<String>,
    to: Option<String>,
    workflow_id: Option<String>,
    subagents: u32,
    ack_event: Option<String>,
    reason: Option<String>,
    path: Option<PathBuf>,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let item_id = resolve_event_ticket(&project_path, id)?;
    let ledger = FalsificationLedger::new(&project_path);
    let now = jiff::Timestamp::now().to_string();

    match (event_type, ack_event) {
        (Some(_), Some(_)) => {
            anyhow::bail!("--type and --ack-event are mutually exclusive")
        }
        (None, None) => {
            anyhow::bail!(
                "one of --type <refusal|model-switch|session-restart|workflow-spawn> \
                 or --ack-event <id> is required"
            )
        }
        (Some(kind), None) => {
            let event = build_agent_event(&kind, now, note, from, to, workflow_id, subagents)?;
            let is_refusal = matches!(
                event,
                crate::cli::handlers::work_ledger::AgentEvent::Refusal { .. }
            );
            let record_id = ledger.append_event(&item_id, event)?;
            println!(
                "{}",
                c::pass(&format!("Recorded {kind} event {record_id} on {item_id}"))
            );
            if is_refusal {
                println!(
                    "{}",
                    c::warn(&format!(
                        "Completion of {item_id} is blocked until this refusal is acknowledged \
                         (pmat work event {item_id} --ack-event {record_id} --reason \"...\")"
                    ))
                );
            }
        }
        (None, Some(ack_of)) => {
            let reason = reason
                .map(|r| r.trim().to_string())
                .filter(|r| !r.is_empty())
                .context("--ack-event requires a non-empty --reason (root cause + disposition)")?;
            let events = ledger.load_events(&item_id)?;
            if !events.iter().any(|r| r.id == ack_of) {
                anyhow::bail!("no event '{}' recorded on '{}'", ack_of, item_id);
            }
            let record_id = ledger.append_event(
                &item_id,
                crate::cli::handlers::work_ledger::AgentEvent::Ack {
                    at: now,
                    ack_of: ack_of.clone(),
                    reason,
                },
            )?;
            println!(
                "{}",
                c::pass(&format!(
                    "Acknowledged event {ack_of} on {item_id} (ack record {record_id})"
                ))
            );
        }
    }
    Ok(())
}

/// Build an AgentEvent from CLI arguments (helper for handle_work_event).
fn build_agent_event(
    kind: &str,
    at: String,
    note: Option<String>,
    from: Option<String>,
    to: Option<String>,
    workflow_id: Option<String>,
    subagents: u32,
) -> Result<crate::cli::handlers::work_ledger::AgentEvent> {
    use crate::cli::handlers::work_ledger::AgentEvent;
    match kind {
        "refusal" => Ok(AgentEvent::Refusal { at, note }),
        "model-switch" => Ok(AgentEvent::ModelSwitch {
            at,
            from: from.context("--from <model-id> is required for model-switch")?,
            to: to.context("--to <model-id> is required for model-switch")?,
        }),
        "session-restart" => Ok(AgentEvent::SessionRestart { at }),
        "workflow-spawn" => Ok(AgentEvent::WorkflowSpawn {
            at,
            workflow_id: workflow_id.context("--workflow-id is required for workflow-spawn")?,
            subagents,
        }),
        other => anyhow::bail!(
            "unknown event type '{}': expected refusal|model-switch|session-restart|workflow-spawn",
            other
        ),
    }
}

/// Resolve the ticket an event applies to: explicit id, or the single
/// in-progress item (ambiguity is an error, not a guess). An explicit id is
/// canonicalized to the roadmap's stored id (case-insensitive) so the event
/// journal lands under the SAME `.pmat-work/<canonical>/` path that
/// `pmat work complete` reads — otherwise `pmat work event macs-016` would
/// write to a path the refusal gate never checks (adversarial-review fix).
fn resolve_event_ticket(project_path: &std::path::Path, id: Option<String>) -> Result<String> {
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);

    if let Some(id) = id {
        // Canonicalize against the roadmap if it resolves; else use verbatim
        // (a ticket with no roadmap entry still gets a stable path).
        if let Ok(roadmap) = service.load() {
            if let Some(item) = roadmap
                .roadmap
                .iter()
                .find(|item| item.id.eq_ignore_ascii_case(&id))
            {
                return Ok(item.id.clone());
            }
        }
        return Ok(id);
    }
    let roadmap = service
        .load()
        .context("no ticket id given and no roadmap found — pass an explicit ticket id")?;
    let in_progress: Vec<String> = roadmap
        .roadmap
        .iter()
        .filter(|item| matches!(item.status, ItemStatus::InProgress))
        .map(|item| item.id.clone())
        .collect();
    match in_progress.len() {
        1 => Ok(in_progress[0].clone()),
        0 => anyhow::bail!("no in-progress ticket; pass an explicit ticket id"),
        n => anyhow::bail!(
            "{} tickets in progress ({}); pass an explicit ticket id",
            n,
            in_progress.join(", ")
        ),
    }
}

/// `pmat work cot check` (MACS-008): run the CB-1640 chain-integrity
/// checker on a ticket's chain_of_thought. Exits non-zero on violations.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_cot_check(id: String, path: Option<PathBuf>) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let contract_path = project_path
        .join(".pmat-work")
        .join(&id)
        .join("contract.json");
    let text = std::fs::read_to_string(&contract_path)
        .with_context(|| format!("no contract for '{}' — run pmat work start first", id))?;
    let value: serde_json::Value = serde_json::from_str(&text).context("contract.json parses")?;
    let steps = crate::models::work_cot::parse_steps(&value);
    if steps.is_empty() {
        println!("{}", c::warn(&format!("{id}: no chain_of_thought steps")));
        return Ok(());
    }
    let structured = steps.iter().filter(|s| s.structured).count();
    println!(
        "{}",
        c::label(&format!(
            "🔗 {id}: {} step(s) ({structured} structured, {} migrated-L0)",
            steps.len(),
            steps.len() - structured
        ))
    );
    // #1200 (PMAT-685): chain integrity says nothing about whether a step has
    // anything to assert; `derive` will refuse these, so say so here first.
    let hollow = crate::models::work_cot::hollow_steps(&steps);
    if !hollow.is_empty() {
        println!(
            "{}",
            c::warn(&format!(
                "{} hollow step(s) ({}): no implication and no falsifiable_claim — `pmat work cot derive` will refuse them",
                hollow.len(),
                hollow.join(", ")
            ))
        );
    }
    let violations = crate::models::work_cot::check_chain(&steps);
    if violations.is_empty() {
        println!(
            "{}",
            c::pass("Chain integrity holds: every assumption discharged, graph is a DAG")
        );
        return Ok(());
    }
    for v in &violations {
        println!("  {} {}", c::fail(""), v);
    }
    anyhow::bail!("CB-1640: {} chain-integrity violation(s)", violations.len());
}

/// `pmat work cot derive` (MACS-009): derive one proof obligation + one
/// falsifiable claim per step (verbatim fields) into
/// `contracts/work/<ID>.cot.yaml`, and record the canonical CoT digest at
/// `.pmat-work/<ID>/cot-digest.json` (CB-1646's witness trail).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_cot_derive(
    id: String,
    emit_clauses: bool,
    path: Option<PathBuf>,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let contract_path = project_path
        .join(".pmat-work")
        .join(&id)
        .join("contract.json");
    let text = std::fs::read_to_string(&contract_path)
        .with_context(|| format!("no contract for '{}' — run pmat work start first", id))?;
    let value: serde_json::Value = serde_json::from_str(&text).context("contract.json parses")?;
    let steps = crate::models::work_cot::parse_steps(&value);
    if steps.is_empty() {
        anyhow::bail!("{id}: no chain_of_thought steps to derive from");
    }

    ensure_chain_is_derivable(&steps)?;

    let safe_id: String = id
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let artifact_dir = project_path.join("contracts").join("work");
    std::fs::create_dir_all(&artifact_dir).context("create contracts/work")?;
    let artifact_path = artifact_dir.join(format!("{safe_id}.cot.yaml"));
    let yaml = crate::models::work_cot::render_derivation(&id, &steps, emit_clauses);
    std::fs::write(&artifact_path, &yaml).context("write derivation artifact")?;

    let digest = crate::models::work_cot::canonical_cot_sha(&value);
    let digest_path = project_path
        .join(".pmat-work")
        .join(&id)
        .join("cot-digest.json");
    std::fs::write(
        &digest_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "sha": digest,
            "steps": steps.len(),
            "derived_at": jiff::Timestamp::now().to_string(),
        }))
        .context("serialize digest")?,
    )
    .context("write cot-digest.json")?;

    println!(
        "{}",
        c::pass(&format!(
            "Derived {} obligation(s) + {} claim(s) -> {}",
            steps.len(),
            steps.len(),
            artifact_path.display()
        ))
    );
    println!(
        "{}",
        c::pass(&format!("CoT digest recorded -> {}", digest_path.display()))
    );
    Ok(())
}

/// Refuse derivation, naming every offender, while the chain has an integrity
/// violation (CB-1640) or a hollow step (CB-1658). Nothing is written on refusal.
fn ensure_chain_is_derivable(steps: &[crate::models::work_cot::CotStepView]) -> Result<()> {
    // Chain must be green before derivation (agents propose, receipts dispose).
    let violations = crate::models::work_cot::check_chain(steps);
    if !violations.is_empty() {
        for v in &violations {
            println!("  {} {}", c::fail(""), v);
        }
        anyhow::bail!(
            "CB-1640: fix {} chain-integrity violation(s) before deriving",
            violations.len()
        );
    }

    // #1200 (PMAT-685): a step with nothing to assert would render as
    // `statement: ""` — an obligation nobody can falsify, which `pv` refuses
    // (SCHEMA-005). Refuse it here, by name, and write nothing.
    let hollow = crate::models::work_cot::hollow_steps(steps);
    if !hollow.is_empty() {
        for step_id in &hollow {
            println!(
                "  {} {step_id}: no implication, no falsifiable_claim, and discharged_by names no top-level falsifiable_claims[] entry",
                c::fail("")
            );
        }
        anyhow::bail!(
            "CB-1658: {} hollow step(s) ({}) — give each an implication or a falsifiable_claim (or discharge a top-level falsifiable_claims[] id) before deriving; nothing was written",
            hollow.len(),
            hollow.join(", ")
        );
    }
    Ok(())
}

/// `pmat work ledger verify` (MACS-016): recompute every receipt hash under
/// its schema_version, detect tampering, report provenance, and check Rule
/// R1 ascending order. Read-only; exits non-zero on any tamper/R1 violation.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_ledger_verify(
    report: bool,
    format: crate::cli::commands::QaOutputFormat,
    path: Option<PathBuf>,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    // This is the tamper-detection command, so "nothing was verified" must never render
    // as the strongest green attestation. A mistyped -p used to walk a nonexistent
    // directory, find zero receipts and print "Ledger intact: all hashes verify" with
    // exit 0 — a CI step with a typo received a clean integrity report.
    if !project_path.exists() {
        anyhow::bail!(
            "ledger verify: path does not exist: {}",
            project_path.display()
        );
    }
    let ledger_dir = project_path.join(".pmat-work");
    let ledger = FalsificationLedger::new(&project_path);
    let verification = ledger.verify_all()?;
    let nothing_to_verify = verification.total_receipts == 0;

    if matches!(format, crate::cli::commands::QaOutputFormat::Json) {
        println!(
            "{}",
            serde_json::to_string_pretty(&verification).unwrap_or_else(|_| "{}".to_string())
        );
    } else {
        println!(
            "{}",
            c::label(&format!(
                "🧾 Ledger verify: {}/{} receipt(s) hash-verified",
                verification.verified, verification.total_receipts
            ))
        );
        for t in &verification.tampered {
            println!("  {} tampered: {}", c::fail(""), t);
        }
        for u in &verification.unreadable {
            println!("  {} unreadable: {}", c::warn(""), u);
        }
        for v in &verification.r1_violations {
            println!("  {} R1: {}", c::fail(""), v);
        }
        if report {
            println!(
                "\n{}",
                c::subheader("Provenance (model / effort / harness):")
            );
            for (k, n) in &verification.by_provenance {
                println!("  {n:>4}  {k}");
            }
        }
        if nothing_to_verify {
            println!(
                "{}",
                c::warn(&format!(
                    "No ledger to verify: no receipts under {}",
                    ledger_dir.display()
                ))
            );
        } else if verification.ok() {
            println!(
                "{}",
                c::pass("Ledger intact: all hashes verify, R1 order holds")
            );
        }
    }

    if nothing_to_verify {
        anyhow::bail!(
            "ledger verify: no receipts found under {} — nothing verified",
            ledger_dir.display()
        )
    }

    if verification.ok() {
        Ok(())
    } else {
        anyhow::bail!(
            "ledger verify: {} tampered, {} unreadable, {} R1 violation(s)",
            verification.tampered.len(),
            verification.unreadable.len(),
            verification.r1_violations.len()
        )
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod ledger_verify_tests {
    use super::*;
    use crate::cli::commands::QaOutputFormat;

    /// `work ledger verify` is the tamper-detection command: a path that does not
    /// exist must be an error, never the "Ledger intact" attestation over 0/0.
    #[tokio::test]
    async fn test_ledger_verify_errors_on_missing_path() {
        let result = handle_work_ledger_verify(
            false,
            QaOutputFormat::Text,
            Some(PathBuf::from("/does/not/exist/pmat-ledger-test")),
        )
        .await;
        assert!(result.is_err(), "missing path must not verify clean");
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("does not exist"), "got: {msg}");
    }

    /// An existing directory with no `.pmat-work` receipts is "nothing verified",
    /// which must not render as a passing integrity check either.
    #[tokio::test]
    async fn test_ledger_verify_errors_on_empty_ledger() {
        let tmp = tempfile::TempDir::new().unwrap();
        let result =
            handle_work_ledger_verify(false, QaOutputFormat::Text, Some(tmp.path().to_path_buf()))
                .await;
        assert!(result.is_err(), "0 receipts must not verify clean");
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("no receipts"), "got: {msg}");
    }
}

/// The ticket id a branch named `work/<ID>` declares (FLOW-012 P1, #1591).
fn parse_work_branch(branch: &str) -> Option<String> {
    let id = branch.trim().strip_prefix("work/")?;
    (!id.is_empty() && !id.contains('/')).then(|| id.to_string())
}

/// The ticket the current branch of `project_path` names, if any.
fn ticket_from_branch(project_path: &std::path::Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .current_dir(project_path)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| parse_work_branch(&String::from_utf8_lossy(&out.stdout)))
        .flatten()
}

#[cfg(test)]
mod branch_ticket_tests {
    use super::*;

    #[test]
    fn work_branch_names_the_ticket() {
        assert_eq!(
            parse_work_branch("work/PMAT-123\n"),
            Some("PMAT-123".into())
        );
        assert_eq!(parse_work_branch("main"), None);
        assert_eq!(parse_work_branch("work/"), None);
        assert_eq!(parse_work_branch("work/a/b"), None);
    }

    #[test]
    fn a_fresh_worktree_on_a_work_branch_reports_its_ticket() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let d = tmp.path();
        for args in [
            vec!["init", "-q", "-b", "master"],
            vec!["config", "user.email", "t@t"],
            vec!["config", "user.name", "t"],
            vec!["commit", "-q", "--allow-empty", "-m", "init"],
            vec!["switch", "-q", "-c", "work/PMAT-123"],
        ] {
            assert!(std::process::Command::new("git")
                .current_dir(d)
                .args(&args)
                .status()
                .expect("git")
                .success());
        }
        assert_eq!(ticket_from_branch(d), Some("PMAT-123".into()));
    }
}

#[cfg(test)]
mod start_ordering_tests {
    //! #1472: a `work start` that fails mid-way must not leave the ticket InProgress.
    use super::*;
    use crate::models::roadmap::{Roadmap, RoadmapItem};

    #[tokio::test]
    async fn failed_contract_leaves_ticket_unmoved() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("docs/roadmaps/roadmap.yaml");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let item = RoadmapItem::new("T-1".to_string(), "t one".to_string());
        let before = item.status;
        let roadmap = Roadmap {
            roadmap: vec![item],
            ..Roadmap::default()
        };
        let service = RoadmapService::new(&path);
        service.save(&roadmap).expect("save roadmap");

        // An unresolvable --implements token makes contract creation fail fast.
        let res = handle_work_start(
            "T-1".to_string(),
            false,
            false,
            Some(dir.path().to_path_buf()),
            false,
            None,
            vec![],
            1,
            vec!["no-such-contract#no_such_equation".to_string()],
            Default::default(),
            None,
        )
        .await;
        assert!(res.is_err(), "bogus --implements must fail the start");
        let after = service.load().expect("reload").roadmap[0].status;
        assert_eq!(after, before, "a failed start must not move the ticket");
    }

    /// GH-2726: it made a ticket with an empty id.
    #[tokio::test]
    async fn a_start_without_a_name_is_refused_and_writes_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        for id in ["", "  "] {
            let refused = handle_work_start(
                id.to_string(),
                false,
                false,
                Some(dir.path().to_path_buf()),
                false,
                None,
                vec![],
                1,
                vec![],
                Default::default(),
                None,
            )
            .await
            .expect_err("an empty name is no ticket");
            assert!(refused.to_string().contains("needs a ticket"), "{refused}");
        }
        let written = std::fs::read_dir(dir.path()).expect("the folder").count();
        assert_eq!(written, 0);
    }

    #[tokio::test]
    async fn successful_start_stores_in_progress() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("docs/roadmaps/roadmap.yaml");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let mut item = RoadmapItem::new("T-2".to_string(), "t two".to_string());
        item.status = crate::models::roadmap::ItemStatus::Planned;
        let roadmap = Roadmap {
            roadmap: vec![item],
            ..Roadmap::default()
        };
        let service = RoadmapService::new(&path);
        service.save(&roadmap).expect("save roadmap");

        let res = handle_work_start(
            "T-2".to_string(),
            false,
            false,
            Some(dir.path().to_path_buf()),
            false,
            None,
            vec![],
            1,
            vec![],
            Default::default(),
            None,
        )
        .await;
        assert!(
            res.is_ok(),
            "start of a Planned ticket must succeed: {res:?}"
        );
        let after = service.load().expect("reload").roadmap[0].status;
        assert_eq!(after, crate::models::roadmap::ItemStatus::InProgress);
    }
}

#[cfg(test)]
mod cot_status_tests {
    use super::*;

    fn write_contract(dir: &std::path::Path, id: &str, body: &str) -> Result<()> {
        let d = dir.join(".pmat-work").join(id);
        std::fs::create_dir_all(&d)?;
        std::fs::write(d.join("contract.json"), body)?;
        Ok(())
    }

    /// MACS-007 (spec invariant `cot::status_renders_v2`): `pmat work status <id>`
    /// still renders chain-of-thought steps after the v2 schema, for both the v2
    /// object form and legacy prose steps (migrated, never dropped).
    #[test]
    fn status_renders_v2() -> Result<()> {
        let dir = tempfile::tempdir()?;
        write_contract(
            dir.path(),
            "T-1",
            r#"{"chain_of_thought":[
                {"id":"CoT-1","assumption":"inputs are sorted","implication":"binary search is valid","evidence_method":"unit test"},
                {"step":2,"question":"why legacy?","answer":"prose predates v2"}]}"#,
        )?;
        let out = cot_status_lines(dir.path(), "T-1").join("\n");
        assert!(out.contains("CoT-1"), "v2 step id rendered: {out}");
        assert!(out.contains("inputs are sorted"), "assumption: {out}");
        assert!(out.contains("binary search is valid"), "implication: {out}");
        assert!(out.contains("CoT-2"), "legacy step kept: {out}");
        assert!(out.contains("prose predates v2"), "legacy answer: {out}");
        assert!(out.contains("L0"), "legacy step annotated L0: {out}");
        Ok(())
    }

    #[test]
    fn status_renders_nothing_without_a_contract() {
        let dir = std::path::Path::new("/does/not/exist/pmat-cot-status");
        assert!(cot_status_lines(dir, "T-1").is_empty());
    }
}
