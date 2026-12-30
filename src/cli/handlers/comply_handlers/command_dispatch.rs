// Command dispatch for comply subcommands
//
// This file is include!()'d into comply_handlers/mod.rs scope,
// where it has access to both check_handlers (re-exported) and migrate_handlers items.

/// Handle all comply subcommands
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_comply_command(command: ComplyCommands) -> Result<()> {
    match command {
        ComplyCommands::Check {
            path,
            strict,
            failures_only,
            format,
            include_project,
            checks,
            github_snapshot,
            list,
            actionability_report,
            verify_lean,
        } => {
            if list {
                return print_rule_list(format);
            }
            if actionability_report {
                let cfg = crate::models::comply_config::PmatYamlConfig::load(&path)
                    .unwrap_or_default()
                    .comply;
                let report = rule_actionability::build_repo_actionability_report(&path, &cfg);
                println!("{}", serde_json::to_string_pretty(&report)?);
                return Ok(());
            }
            crate::utils::verdict_hygiene::enforce_strict_exit(
                crate::utils::verdict_hygiene::strict_exits_enabled(),
                &crate::utils::verdict_hygiene::collect_could_not_tell(&path),
            )?;
            let result = handle_check_with_options(
                &path,
                strict,
                failures_only,
                format,
                &checks,
                github_snapshot.as_deref(),
                verify_lean,
            )
            .await;
            if !include_project.is_empty() {
                if let Err(e) = check_file_health_multi(&path, &include_project) {
                    eprintln!("Cross-stack health check warning: {}", e);
                }
            }
            result
        }

        ComplyCommands::Github {
            repo,
            pr,
            rules,
            path,
            format,
            snapshot,
            backfill,
            org,
        } => handle_github_command(
            &path,
            repo.as_deref(),
            pr,
            &rules,
            format,
            snapshot.as_deref(),
            backfill,
            org.as_deref(),
        ),

        ComplyCommands::Migrate {
            path,
            version,
            dry_run,
            no_backup,
            force,
        } => handle_migrate(&path, version.as_deref(), dry_run, no_backup, force).await,

        ComplyCommands::Upgrade { path, target, dry_run } => {
            handle_upgrade(&path, &target, dry_run).await
        }

        ComplyCommands::Diff {
            path,
            from,
            to,
            breaking_only,
        } => handle_diff(&path, from.as_deref(), to.as_deref(), breaking_only).await,

        ComplyCommands::Update {
            path,
            hooks,
            config,
            dry_run,
        } => handle_update(&path, hooks, config, dry_run).await,

        ComplyCommands::Init { path, force } => handle_init(&path, force).await,

        ComplyCommands::Enforce {
            path,
            yes,
            disable,
            format,
        } => handle_enforce(&path, yes, disable, format).await,

        ComplyCommands::Report {
            path,
            include_history,
            format,
            output,
        } => handle_report(&path, include_history, format, output.as_deref()).await,

        ComplyCommands::Ledger {
            path,
            write,
            output,
        } => handle_ledger(&path, write, output.as_deref()),

        ComplyCommands::Ratchet { path, lower } => handle_ratchet(&path, lower),

        ComplyCommands::Coherence { path, format } => handle_coherence(&path, format),

        ComplyCommands::NumericClaims {
            path,
            format,
            min_sites,
            include_generated,
        } => handle_numeric_claims(&path, format, min_sites, include_generated),

        ComplyCommands::Review {
            path,
            format,
            output,
        } => handle_review(&path, format, output.as_deref()).await,

        ComplyCommands::Audit {
            path,
            format,
            output,
        } => handle_audit(&path, format, output.as_deref()).await,

        ComplyCommands::Baseline { path, dry_run } => {
            generate_file_health_baseline(&path, dry_run)
        }

        ComplyCommands::RefreshBindings { path } => handle_refresh_bindings(&path),

        ComplyCommands::RatchetOverride {
            path,
            binding,
            from,
            to,
            reason,
            work_item,
        } => handle_ratchet_override(&path, &binding, &from, &to, &reason, work_item.as_deref()),

        ComplyCommands::AssetValidate { path, asset } => {
            handle_asset_validate(&path, asset.as_deref())
        }

        ComplyCommands::CrossCrate {
            path,
            crates,
            similarity_threshold,
            churn_window_days,
            rules,
            format,
            output,
            strict,
            save_baseline,
        } => {
            cross_crate_handlers::handle_cross_crate(
                &path,
                crates.as_deref(),
                similarity_threshold,
                churn_window_days,
                rules.as_deref(),
                format,
                output.as_deref(),
                strict,
                save_baseline,
            )
            .await
        }

        ComplyCommands::Loop {
            dir,
            format,
            rules,
            list,
        } => handle_loop_comply(&dir, format, &rules, list),

        ComplyCommands::Harness {
            dir,
            format,
            rules,
            list,
        } => handle_harness_comply(&dir, format, &rules, list),

        ComplyCommands::Mine {
            extract,
            aggregate,
            repos,
            shards,
            overlap_pct,
            max_commits,
            oip_out,
            gaps_out,
            min_kappa,
        } => handle_comply_mine(ComplyMineArgs {
            extract,
            aggregate,
            repos,
            shards,
            overlap_pct,
            max_commits,
            oip_out,
            gaps_out,
            min_kappa,
        }),
    }
}

struct ComplyMineArgs {
    extract: Option<std::path::PathBuf>,
    aggregate: Option<std::path::PathBuf>,
    repos: Vec<std::path::PathBuf>,
    shards: usize,
    overlap_pct: usize,
    max_commits: usize,
    oip_out: std::path::PathBuf,
    gaps_out: std::path::PathBuf,
    min_kappa: Option<f64>,
}

fn handle_comply_mine(args: ComplyMineArgs) -> anyhow::Result<()> {
    use crate::services::comply_mine::{
        run_comply_mine_aggregate, run_comply_mine_extract, ExtractOptions,
    };
    if let Some(out_dir) = args.extract {
        let opts = ExtractOptions {
            repos: args.repos,
            out_dir,
            shards: args.shards,
            overlap_pct: args.overlap_pct,
            max_commits_per_repo: args.max_commits,
        };
        run_comply_mine_extract(&opts)?;
        return Ok(());
    }
    if let Some(in_dir) = args.aggregate {
        return run_comply_mine_aggregate(&in_dir, &args.oip_out, &args.gaps_out, args.min_kappa);
    }
    anyhow::bail!("Specify either --extract <DIR> or --aggregate <DIR>")
}
