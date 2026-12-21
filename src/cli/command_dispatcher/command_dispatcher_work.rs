//! Work and Spec Command Handlers for CommandDispatcher
//!
//! Extracted from command_dispatcher.rs for file health compliance (CB-040).
//! Contains execute_work_command and handle_spec_command implementations.
#![cfg_attr(coverage_nightly, coverage(off))]

use super::CommandDispatcher;

impl CommandDispatcher {
    /// Execute work command (Issue #75: Unified GitHub/YAML workflow)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) async fn execute_work_command(
        command: &crate::cli::commands::WorkCommands,
    ) -> anyhow::Result<()> {
        use crate::cli::commands::WorkCommands;
        use crate::cli::handlers::work_handlers;

        match command {
            WorkCommands::Init {
                github_repo,
                no_github,
                path,
            } => {
                work_handlers::handle_work_init(github_repo.clone(), *no_github, path.clone()).await
            }
            WorkCommands::Start {
                id,
                agent,
                with_spec,
                epic,
                path,
                create_github,
                profile,
                without,
                iteration,
                implements,
                level,
            } => {
                work_handlers::handle_work_start(
                    id.clone(),
                    *with_spec,
                    *epic,
                    path.clone(),
                    *create_github,
                    profile.clone(),
                    without.clone().unwrap_or_default(),
                    *iteration,
                    implements.clone(),
                    agent.to_declared(),
                    level.clone(),
                )
                .await
            }
            WorkCommands::Continue { id, path } => {
                work_handlers::handle_work_continue(id.clone(), path.clone()).await
            }
            WorkCommands::Delegate { id, agy, path } => {
                work_handlers::handle_work_delegate(id.clone(), *agy, path.clone()).await
            }
            WorkCommands::Checkpoint { id, agent, path } => {
                work_handlers::handle_work_checkpoint(id.clone(), path.clone(), agent.to_declared())
                    .await
            }
            WorkCommands::Complete {
                id,
                skip_quality,
                override_claims,
                ticket,
                agent,
                path,
            } => {
                work_handlers::handle_work_complete(
                    id.clone(),
                    *skip_quality,
                    override_claims.clone(),
                    ticket.clone(),
                    path.clone(),
                    agent.to_declared(),
                )
                .await
            }
            WorkCommands::Falsify {
                id,
                override_claims,
                ticket,
                agent,
                path,
            } => {
                work_handlers::handle_work_falsify(
                    id.clone(),
                    override_claims.clone(),
                    ticket.clone(),
                    path.clone(),
                    agent.to_declared(),
                )
                .await
            }
            WorkCommands::Cot { command } => match command {
                crate::cli::commands::WorkCotCommands::Check { id, path } => {
                    work_handlers::handle_work_cot_check(id.clone(), path.clone()).await
                }
                crate::cli::commands::WorkCotCommands::Derive {
                    id,
                    emit_clauses,
                    path,
                } => {
                    work_handlers::handle_work_cot_derive(id.clone(), *emit_clauses, path.clone())
                        .await
                }
            },
            WorkCommands::Ledger { command } => match command {
                crate::cli::commands::WorkLedgerCommands::Verify {
                    report,
                    format,
                    path,
                } => work_handlers::handle_work_ledger_verify(*report, *format, path.clone()).await,
            },
            WorkCommands::Claim { command } => {
                crate::cli::handlers::work_ledger::dispatch_work_claim(command).await
            }
            WorkCommands::Triage { command } => {
                crate::cli::handlers::work_ledger::dispatch_work_triage(command).await
            }
            WorkCommands::Estimate { command } => {
                crate::cli::handlers::work_ledger::dispatch_work_estimate(command).await
            }
            WorkCommands::Event {
                id,
                event_type,
                note,
                from,
                to,
                workflow_id,
                subagents,
                ack_event,
                reason,
                path,
            } => {
                work_handlers::handle_work_event(
                    id.clone(),
                    event_type.clone(),
                    note.clone(),
                    from.clone(),
                    to.clone(),
                    workflow_id.clone(),
                    *subagents,
                    ack_event.clone(),
                    reason.clone(),
                    path.clone(),
                )
                .await
            }
            WorkCommands::Status { id, path, active } => {
                work_handlers::handle_work_status(id.clone(), path.clone(), *active).await
            }
            WorkCommands::Sync {
                direction,
                path,
                dry_run,
                check_only,
                snapshot,
                write_snapshot,
                grace_minutes,
                format,
            } => {
                work_handlers::handle_work_sync(work_handlers::SyncOptions {
                    direction: *direction,
                    path: path.clone(),
                    dry_run: *dry_run,
                    check_only: *check_only,
                    snapshot: snapshot.clone(),
                    write_snapshot: write_snapshot.clone(),
                    grace_minutes: *grace_minutes,
                    json: matches!(format, crate::cli::commands::SyncOutputFormat::Json),
                })
                .await
            }
            WorkCommands::Validate {
                path,
                verbose,
                fix,
                check_base,
            } => {
                work_handlers::handle_work_validate(
                    path.clone(),
                    *verbose,
                    *fix,
                    check_base.clone(),
                )
                .await
            }
            WorkCommands::Migrate {
                path,
                dry_run,
                backup,
                levels,
            } => work_handlers::handle_work_migrate(path.clone(), *dry_run, *backup, *levels).await,
            WorkCommands::ListStatuses => work_handlers::handle_work_list_statuses().await,
            WorkCommands::Add {
                title,
                description,
                priority,
                epic,
                kind,
                tags,
                path,
                github,
                level,
                id,
                github_issue,
                sequential_id,
            } => {
                work_handlers::handle_work_add(
                    title.clone(),
                    description.clone(),
                    work_handlers::WorkAddTriage {
                        epic: *epic,
                        priority: *priority,
                        kind: *kind,
                    },
                    tags.clone(),
                    path.clone(),
                    *github,
                    level.clone(),
                    id.clone(),
                    *github_issue,
                    *sequential_id,
                )
                .await
            }
            WorkCommands::List {
                status,
                priority,
                count,
                path,
            } => {
                work_handlers::handle_work_list(status.clone(), *priority, *count, path.clone())
                    .await
            }
            WorkCommands::Edit {
                id,
                title,
                description,
                priority,
                status,
                tags,
                path,
                level,
                implements,
                notes,
            } => {
                work_handlers::handle_work_edit(
                    id.clone(),
                    title.clone(),
                    description.clone(),
                    *priority,
                    status.clone(),
                    tags.clone(),
                    path.clone(),
                    level.clone(),
                    implements.clone(),
                    notes.clone(),
                )
                .await
            }
            WorkCommands::Delete { id, force, path } => {
                work_handlers::handle_work_delete(id.clone(), *force, path.clone()).await
            }
            WorkCommands::Annotate {
                id,
                path,
                format,
                with_churn,
                churn_days,
            } => {
                work_handlers::handle_work_annotate(
                    id.clone(),
                    path.clone(),
                    *format,
                    *with_churn,
                    *churn_days,
                )
                .await
            }
            WorkCommands::Score {
                issue: Some(issue),
                repo,
                json,
                path,
                ..
            } => {
                let (text, code) = work_handlers::eval_ticket_score(
                    &crate::services::github_comply::source::GhGraphql,
                    *issue,
                    repo.clone(),
                    *json,
                    path.clone(),
                );
                print!("{text}");
                if code != 0 {
                    std::process::exit(code);
                }
                Ok(())
            }
            WorkCommands::Findings {
                repo,
                json,
                pass_mark,
                stale_ticket_days,
                duplicate_threshold,
                ticket_cap,
                path,
            } => {
                let settings = crate::services::ticket_quality::findings::Settings {
                    pass_mark: *pass_mark,
                    stale_ticket_days: *stale_ticket_days,
                    duplicate_threshold: *duplicate_threshold,
                    ticket_cap: *ticket_cap,
                    ..Default::default()
                };
                let (text, code) = work_handlers::eval_ticket_findings(
                    &crate::services::github_comply::source::GhGraphql,
                    repo.clone(),
                    *json,
                    &settings,
                    path.clone(),
                );
                print!("{text}");
                if code != 0 {
                    std::process::exit(code);
                }
                Ok(())
            }
            WorkCommands::Score {
                id,
                min_score,
                path,
                format,
                ..
            } => {
                work_handlers::handle_work_score(
                    id.clone().unwrap_or_default(),
                    *min_score,
                    path.clone(),
                    format.clone(),
                )
                .await
            }
            WorkCommands::CodebaseScore { path, format } => {
                work_handlers::handle_work_codebase_score(path.clone(), format.clone()).await
            }
        }
    }

    /// Execute spec command (master-plan-pmat-work-system.md S-001 to S-010)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) async fn handle_spec_command(
        command: crate::cli::commands::SpecCommands,
    ) -> anyhow::Result<()> {
        use crate::cli::commands::SpecCommands;
        use crate::cli::handlers::spec_handlers;

        match command {
            SpecCommands::Score {
                spec,
                format,
                output,
                verbose,
            } => spec_handlers::handle_spec_score(&spec, format, output.as_deref(), verbose).await,
            SpecCommands::Comply {
                spec,
                dry_run,
                format,
            } => spec_handlers::handle_spec_comply(&spec, dry_run, format).await,
            SpecCommands::Create {
                name,
                issue,
                epic,
                output,
            } => {
                spec_handlers::handle_spec_create(
                    &name,
                    issue.as_deref(),
                    epic.as_deref(),
                    output.as_deref(),
                )
                .await
            }
            SpecCommands::List {
                path,
                min_score,
                failing_only,
                format,
            } => spec_handlers::handle_spec_list(&path, min_score, failing_only, format).await,
            SpecCommands::Sync {
                spec_path,
                roadmap_path,
                dry_run,
                direction,
            } => {
                spec_handlers::handle_spec_sync(&spec_path, &roadmap_path, dry_run, direction).await
            }
            SpecCommands::Drift {
                spec_path,
                roadmap_path,
                format,
            } => spec_handlers::handle_spec_drift(&spec_path, &roadmap_path, format).await,
            SpecCommands::Review { record, path } => {
                spec_handlers::handle_spec_review(&record, &path).await
            }
        }
    }

    /// Execute top-level falsify command — routes to spec or work item falsification
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub(crate) async fn execute_falsify_command(
        target: String,
        override_claims: Option<Vec<String>>,
        ticket: Option<String>,
        path: Option<std::path::PathBuf>,
        format: Option<String>,
        failures_only: bool,
        dry_run: bool,
    ) -> anyhow::Result<()> {
        crate::cli::handlers::spec_falsify_handler::handle_falsify(
            target,
            override_claims,
            ticket,
            path,
            format,
            failures_only,
            dry_run,
        )
        .await
    }
}
