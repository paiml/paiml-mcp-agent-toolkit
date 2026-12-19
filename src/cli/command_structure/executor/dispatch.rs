#![cfg_attr(coverage_nightly, coverage(off))]
//! Main command dispatch - routes Commands variants to their handlers

use super::super::CommandExecutor;
use crate::cli::Commands;
use anyhow::Result;

impl CommandExecutor {
    /// Execute a command using the modular dispatch architecture
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn execute(&self, command: Commands) -> Result<()> {
        match command {
            // Generation commands
            Commands::Generate {
                category,
                template,
                params,
                output,
                create_dirs,
            } => {
                self.registry
                    .generate_handlers
                    .handle_generate(
                        self.server.clone(),
                        category,
                        template,
                        params,
                        output,
                        create_dirs,
                    )
                    .await
            }
            Commands::Scaffold { command } => self.execute_scaffold(command).await,
            Commands::Validate { uri, params } => {
                self.registry
                    .generate_handlers
                    .handle_validate(self.server.clone(), uri, params)
                    .await
            }

            // Analysis commands
            Commands::Analyze(analyze_cmd) => {
                self.registry.analyze_handlers.execute(analyze_cmd).await
            }

            Commands::Qdd(qdd_cmd) => {
                use crate::cli::handlers::qdd_handlers;
                qdd_handlers::handle_qdd_command(qdd_cmd).await
            }

            // Utility commands
            Commands::List {
                toolchain,
                category,
                format,
            } => {
                self.registry
                    .utility_handlers
                    .handle_list(self.server.clone(), toolchain, category, format)
                    .await
            }
            Commands::Search {
                query,
                toolchain,
                limit,
            } => {
                self.registry
                    .utility_handlers
                    .handle_search(self.server.clone(), query, toolchain, limit)
                    .await
            }
            Commands::Context {
                toolchain,
                project_path,
                output,
                format,
                include_large_files,
                skip_expensive_metrics,
                language,
                languages,
            } => {
                self.registry
                    .utility_handlers
                    .handle_context(
                        toolchain,
                        project_path,
                        output,
                        format,
                        include_large_files,
                        skip_expensive_metrics,
                        language,
                        languages,
                    )
                    .await
            }
            Commands::Query {
                query,
                limit,
                min_grade,
                max_complexity,
                language,
                path,
                mut files,
                changed_since,
                project_path,
                format,
                include_source,
                rebuild_index,
                exclude_tests,
                rank_by,
                min_pagerank,
                include_project,
                churn,
                duplicates,
                entropy,
                faults,
                coverage,
                uncovered_only,
                coverage_diff,
                coverage_file,
                coverage_gaps,
                include_excluded,
                definition_type,
                summary,
                git_history,
                regex,
                literal,
                search_mode,
                rank_fusion,
                raw,
                case_sensitive,
                ignore_case,
                exclude,
                exclude_file,
                files_with_matches,
                count,
                fail_on_empty,
                after_context,
                before_context,
                context_lines,
                ptx_flow,
                ptx_diagnostics,
                suggest_rename,
                apply,
                no_docs,
                docs_only,
                extract_candidates,
                max_module_lines,
                contracts,
                contract_gaps,
                min_level,
                max_level,
                contract_score,
                asset_contracts,
                timeout,
                max_files,
                max_rss_mb,
                max_lines_per_result,
            } => {
                let search_mode =
                    crate::cli::handlers::query_handler::rag_fusion::apply_rank_fusion_flag(
                        rank_fusion.as_deref(),
                        search_mode,
                    );
                let _deadline_guard =
                    crate::cli::command_dispatcher::query_routing::QueryDeadlineGuard::arm_with_limits(
                        timeout,
                        max_rss_mb,
                        project_path.clone(),
                    );
                crate::cli::command_dispatcher::query_routing::extend_changed_since(
                    &mut files,
                    &project_path,
                    changed_since.as_deref(),
                )?;
                crate::cli::command_dispatcher::query_routing::refuse_files_with_contract_modes(
                    &files,
                    contracts,
                    contract_gaps,
                    asset_contracts,
                )?;
                if contracts {
                    return crate::cli::command_dispatcher::contract_query_handlers::handle_pv_query_delegation(
                        &query, limit, &format,
                    );
                }
                if contract_gaps {
                    return crate::cli::command_dispatcher::contract_query_handlers::handle_contract_gaps(
                        &project_path,
                        limit,
                        &format,
                    );
                }
                if asset_contracts {
                    return crate::cli::command_dispatcher::contract_query_handlers::handle_asset_contracts(
                        &project_path,
                        &format,
                    );
                }
                if min_level.is_some() || max_level.is_some() || contract_score {
                    eprintln!(
                        "error: --min-level, --max-level, --contract-score not yet implemented."
                    );
                    eprintln!("  Use --contract-gaps to find functions without bindings.");
                    std::process::exit(2);
                }
                // Default is to show code; --summary disables it
                let show_code = !summary;
                let effective_docs = !no_docs;
                crate::cli::handlers::handle_query(
                    query,
                    limit,
                    min_grade,
                    max_complexity,
                    language,
                    path,
                    files,
                    project_path,
                    format,
                    include_source,
                    rebuild_index,
                    exclude_tests,
                    rank_by,
                    min_pagerank,
                    include_project,
                    churn,
                    duplicates,
                    entropy,
                    faults,
                    coverage,
                    uncovered_only,
                    coverage_diff,
                    coverage_file,
                    coverage_gaps,
                    include_excluded,
                    definition_type,
                    show_code,
                    git_history,
                    regex,
                    literal,
                    search_mode,
                    raw,
                    case_sensitive,
                    ignore_case,
                    exclude,
                    exclude_file,
                    files_with_matches,
                    count,
                    fail_on_empty,
                    after_context,
                    before_context,
                    context_lines,
                    ptx_flow,
                    ptx_diagnostics,
                    suggest_rename,
                    apply,
                    effective_docs,
                    docs_only,
                    extract_candidates,
                    max_module_lines,
                    max_files,
                    max_lines_per_result,
                    // GH-2229: the global `-q/--quiet`, published by `apply_ux_settings`.
                    crate::cli::progress::quiet_mode_enabled(),
                )
                .await
            }
            Commands::Serve {
                port,
                host,
                cors,
                transport,
            } => {
                self.registry
                    .utility_handlers
                    .handle_serve(host, port, cors, transport)
                    .await
            }

            // Remaining commands delegated to extended dispatch
            other => self.execute_extended(other).await,
        }
    }
}
