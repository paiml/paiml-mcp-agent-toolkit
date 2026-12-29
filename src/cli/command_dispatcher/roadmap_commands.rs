//! Roadmap Command Handlers for CommandDispatcher
//!
//! Extracted from command_dispatcher mod.rs for file health compliance (CB-040).
//! Contains roadmap command execution.

#![cfg_attr(coverage_nightly, coverage(off))]

use super::CommandDispatcher;
use crate::cli::commands::RoadmapCommands;

impl CommandDispatcher {
    /// Execute roadmap commands using handler pattern (reduces CC)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn execute_roadmap_command(roadmap_cmd: RoadmapCommands) -> anyhow::Result<()> {
        use crate::roadmap::{self, RoadmapConfig};

        // #1370: `pmat roadmap sync` is the one writer of roadmap.yaml in a repo
        // with entries/, else the MACS-013 ROADMAP.yaml render; returns early —
        // it does not use the sprint-config pipeline below.
        if let RoadmapCommands::Sync {
            gh_snapshot,
            dry_run,
            check,
            path,
        } = &roadmap_cmd
        {
            let generated_at = jiff::Timestamp::now().to_string();
            return crate::roadmap::sync_route::execute(
                path,
                gh_snapshot.clone(),
                *dry_run,
                *check,
                &generated_at,
            );
        }

        // PMAT-1363: `pmat roadmap aggregate` regenerates roadmap.yaml from its
        // base and entries/ and returns early, like `sync`.
        if let RoadmapCommands::Aggregate {
            write,
            check,
            roadmap,
            entries,
        } = &roadmap_cmd
        {
            return crate::roadmap::aggregate::execute(*write, *check, roadmap, entries.as_deref());
        }

        // Load configuration (with defaults)
        let config = RoadmapConfig {
            path: roadmap::default_roadmap_path(),
            quality_gates: roadmap::QualityGateConfig {
                complexity_max: 20,
                coverage_min: 80,
                satd_tolerance: 0,
                documentation_required: true,
                lint_compliance: true,
            },
            enforce_quality_gates: true,
            git: roadmap::GitConfig {
                create_branches: false, // DISABLED: per CLAUDE.md zero-branching policy
                branch_pattern: "feature/{task_id}".to_string(),
                commit_pattern: "{task_id}: {message}".to_string(),
                require_quality_check: true,
            },
            enabled: true,
            auto_generate_todos: true,
            require_task_ids: true,
            task_id_pattern: "PMAT-[0-9]{4}".to_string(),
            tracking: roadmap::TrackingConfig {
                velocity_tracking: true,
                burndown_charts: true,
                quality_metrics: true,
                export_format: "json".to_string(),
            },
        };

        let cmd = roadmap::commands::RoadmapCommand {
            command: subcommand(roadmap_cmd),
        };

        roadmap::commands::execute(cmd, config).await
    }
}

/// The command of `src/roadmap` for the one that was typed, with every option as typed.
fn subcommand(typed: RoadmapCommands) -> crate::roadmap::commands::RoadmapSubcommand {
    use crate::roadmap;
    match typed {
        RoadmapCommands::Init {
            version,
            title,
            duration_days,
            priority,
        } => roadmap::commands::RoadmapSubcommand::Init {
            version,
            title,
            duration_days,
            priority,
        },
        RoadmapCommands::Todos {
            sprint,
            output,
            include_quality_gates,
        } => roadmap::commands::RoadmapSubcommand::Todos {
            sprint,
            output,
            include_quality_gates,
        },
        RoadmapCommands::Start {
            task_id,
            create_branch,
        } => roadmap::commands::RoadmapSubcommand::Start {
            task_id,
            create_branch,
        },
        RoadmapCommands::Complete {
            task_id,
            skip_quality_check,
        } => roadmap::commands::RoadmapSubcommand::Complete {
            task_id,
            skip_quality_check,
        },
        RoadmapCommands::Status {
            sprint,
            task,
            format,
        } => roadmap::commands::RoadmapSubcommand::Status {
            sprint,
            task,
            format,
        },
        RoadmapCommands::Validate { sprint, strict } => {
            roadmap::commands::RoadmapSubcommand::Validate { sprint, strict }
        }
        RoadmapCommands::QualityCheck { task_id } => {
            roadmap::commands::RoadmapSubcommand::QualityCheck { task_id }
        }
        // MACS-013: handled by the early return above; unreachable here.
        RoadmapCommands::Sync { .. } => unreachable!("Sync handled before config pipeline"),
        RoadmapCommands::Aggregate { .. } => {
            unreachable!("Aggregate handled before config pipeline")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::OutputFormat;
    use crate::roadmap::commands::RoadmapSubcommand;

    /// GH-2726: every format except json was replaced by the table.
    #[test]
    fn status_keeps_the_format_that_was_typed() {
        for wanted in [
            OutputFormat::Table,
            OutputFormat::Json,
            OutputFormat::Yaml,
            OutputFormat::Markdown,
            OutputFormat::Csv,
            OutputFormat::Summary,
            OutputFormat::Junit,
        ] {
            let typed = RoadmapCommands::Status {
                sprint: None,
                task: None,
                format: wanted,
            };
            assert!(
                matches!(subcommand(typed), RoadmapSubcommand::Status { format, .. } if format == wanted),
                "{wanted}"
            );
        }
    }
}
