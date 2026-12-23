// Main refactoring orchestration and single-file handling.
// Included via include!() — shares parent module scope.

/// Handle single file refactoring
///
/// # Errors
///
/// Returns an error if:
/// - Failed to analyze lint violations
/// - Failed to analyze file complexity
/// - Failed to count SATD comments
/// - Failed to generate refactoring request
/// - Failed to serialize JSON output
async fn handle_single_file_refactor(
    file_path: PathBuf,
    format: RefactorAutoOutputFormat,
    dry_run: bool,
    _max_iterations: u32,
) -> Result<()> {
    crate::status_eprintln!("🎯 Analyzing single file: {}", file_path.display());

    if is_markdown_file(&file_path) {
        return handle_markdown_analysis(&file_path, format).await;
    }

    handle_regular_file_analysis(&file_path, format, dry_run).await
}

// Markdown utilities moved to refactor_auto_types.rs for file health compliance (CB-040)

/// Handle regular file analysis
async fn handle_regular_file_analysis(
    file_path: &Path,
    format: RefactorAutoOutputFormat,
    dry_run: bool,
) -> Result<()> {
    let lint_violations = get_single_file_lint_violations(file_path).await?;
    crate::status_eprintln!("📊 Found {} lint violations", lint_violations.len());

    let complexity_metrics = analyze_file_complexity(file_path).await?;
    crate::status_eprintln!("🔢 Max complexity: {}", complexity_metrics.max_complexity);

    let satd_count = count_file_satd(file_path).await?;
    crate::status_eprintln!("💭 SATD comments: {satd_count}");

    let refactor_request = generate_single_file_refactor_request(
        file_path,
        lint_violations,
        complexity_metrics,
        satd_count,
    )?;

    output_regular_file_results(&refactor_request, format);

    if !dry_run {
        crate::status_eprintln!("💡 To apply fixes, use the generated refactoring request with an AI assistant.");
    }

    Ok(())
}

/// Output regular file analysis results
fn output_regular_file_results(
    refactor_request: &serde_json::Value,
    format: RefactorAutoOutputFormat,
) {
    match format {
        RefactorAutoOutputFormat::Json => {
            if let Ok(json_str) = serde_json::to_string_pretty(refactor_request) {
                println!("{json_str}");
            }
        }
        RefactorAutoOutputFormat::Summary => {
            print_single_file_summary(refactor_request);
        }
        RefactorAutoOutputFormat::Detailed => {
            print_single_file_detailed(refactor_request);
        }
    }
}

// Types moved to refactor_auto_types.rs for file health compliance (CB-040)

/// `pmat refactor auto` checks one Markdown file. The rest is not implemented and refused:
/// it reported a pass, a complexity of 0 and "refactoring_needed": false for every source file.
///
/// # Errors
///
/// - Anything but one Markdown file was asked for (exit code 2)
/// - The file cannot be read
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_refactor_auto(config: RefactorAutoConfig) -> Result<()> {
    match markdown_target(&config) {
        Some(file) => handle_markdown_analysis(file, config.format).await,
        None => {
            let error = super::refactor_handlers::refactor_not_implemented("auto");
            Err(crate::cli_exit::with_code(
                crate::cli_exit::ExitCode::MisuseError,
                anyhow::anyhow!(
                    "{error}\nOnly the check of one Markdown file works: \
                     `pmat refactor auto --file README.md`."
                ),
            ))
        }
    }
}

/// The check of a Markdown file accepted every option of the rest, and used none.
pub(super) fn refuse_ignored_options(config: &RefactorAutoConfig, ignored: &[&str]) -> Result<()> {
    if ignored.is_empty() || markdown_target(config).is_none() {
        return Ok(());
    }
    Err(crate::cli_exit::with_code(
        crate::cli_exit::ExitCode::MisuseError,
        anyhow::anyhow!(
            "the check of a Markdown file does not use {}. Run \
             `pmat refactor auto --file README.md`; `--format` works too.",
            ignored.join(", ")
        ),
    ))
}

fn markdown_target(config: &RefactorAutoConfig) -> Option<&Path> {
    if config.github_issue_url.is_some() || config.test_file.is_some() || config.test_name.is_some()
    {
        return None;
    }
    match (&config.file, &config.bug_report_path) {
        (Some(file), None) | (None, Some(file)) if is_markdown_file(file) => Some(file),
        _ => None,
    }
}

/// The old implementation. No command calls it.
async fn run_refactoring(config: RefactorAutoConfig) -> Result<()> {
    print_refactoring_header(&config);
    let mut context = initialize_refactoring_context(&config).await?;
    if should_exit_early(&context).await? {
        return Ok(());
    }
    prepare_source_files(&mut context).await?;
    let requests = create_refactoring_plan(&context).await?;
    let results = execute_refactoring_cycles(requests, &context, config.max_iterations).await?;
    finalize_refactoring(&results, &context).await
}

/// Print refactoring header information
fn print_refactoring_header(config: &RefactorAutoConfig) {
    crate::status_eprintln!("🚀 Starting automated refactoring...");
    crate::status_eprintln!("📁 Project: {}", config.project_path.display());
}

/// Initialize the refactoring context from configuration
async fn initialize_refactoring_context(config: &RefactorAutoConfig) -> Result<RefactorContext> {
    setup_refactoring_context(
        config.project_path.clone(),
        config.single_file_mode,
        config.file.clone(),
        config.format,
        config.max_iterations,
        config.dry_run,
        config.exclude_patterns.clone(),
        config.include_patterns.clone(),
        config.ignore_file.clone(),
        config.github_issue_url.clone(),
        config.bug_report_path.clone(),
    )
    .await
}

/// Check if we should exit early due to special modes
async fn should_exit_early(context: &RefactorContext) -> Result<bool> {
    #[allow(clippy::redundant_pattern_matching)]
    if let Some(()) = handle_special_modes(context).await? {
        return Ok(true);
    }
    Ok(false)
}

/// Prepare source files for analysis
async fn prepare_source_files(context: &mut RefactorContext) -> Result<()> {
    context.ignore_patterns = load_ignore_patterns(&context.config.patterns).await?;
    context.source_files = discover_source_files(
        &context.config.project_path,
        &context.config.patterns,
        &context.ignore_patterns,
    )
    .await?;

    crate::status_eprintln!(
        "📁 Discovered {} source files for analysis",
        context.source_files.len()
    );
    Ok(())
}

/// Create a refactoring plan based on quality analysis
async fn create_refactoring_plan(context: &RefactorContext) -> Result<Vec<RefactoringRequest>> {
    let quality_analysis = analyze_project_quality(context).await?;
    generate_refactoring_requests(&quality_analysis, context).await
}

/// Execute refactoring iterations
async fn execute_refactoring_cycles(
    refactoring_requests: Vec<RefactoringRequest>,
    context: &RefactorContext,
    max_iterations: u32,
) -> Result<Vec<IterationResult>> {
    let mut iteration_results = Vec::new();
    let mut remaining_requests = refactoring_requests;

    for iteration in 1..=max_iterations {
        if remaining_requests.is_empty() {
            break;
        }

        let result = execute_single_iteration(
            &remaining_requests,
            context,
            iteration,
            &mut iteration_results,
        )
        .await?;

        if !result.should_continue {
            break;
        }

        remaining_requests = result.remaining_requests;
    }

    Ok(iteration_results)
}

/// Execute a single refactoring iteration
async fn execute_single_iteration(
    requests: &[RefactoringRequest],
    context: &RefactorContext,
    iteration: u32,
    results: &mut Vec<IterationResult>,
) -> Result<IterationContinuation> {
    let iteration_result = execute_refactoring_iteration(requests, context, iteration).await?;
    let validation_result = validate_refactoring_results(&iteration_result, context).await?;

    if !validation_result.overall_success {
        eprintln!("❌ Iteration {iteration} failed validation - stopping");
        return Ok(IterationContinuation {
            should_continue: false,
            remaining_requests: vec![],
        });
    }

    let remaining = filter_successful_requests(requests, &iteration_result);
    results.push(iteration_result);

    if validation_result.quality_improved {
        crate::status_eprintln!("✅ Iteration {iteration} completed successfully");
    }

    Ok(IterationContinuation {
        should_continue: true,
        remaining_requests: remaining,
    })
}

/// Filter out successfully refactored files
fn filter_successful_requests(
    requests: &[RefactoringRequest],
    iteration_result: &IterationResult,
) -> Vec<RefactoringRequest> {
    requests
        .iter()
        .filter(|req| {
            !iteration_result
                .successful_requests
                .iter()
                .any(|success| success.request.target_file == req.target_file)
        })
        .cloned()
        .collect()
}

/// Finalize refactoring and generate output
async fn finalize_refactoring(
    iteration_results: &[IterationResult],
    context: &RefactorContext,
) -> Result<()> {
    let final_validation = get_final_validation(iteration_results, context).await?;
    format_and_output_results(iteration_results, &final_validation, context).await
}

/// Get final validation results
async fn get_final_validation(
    iteration_results: &[IterationResult],
    context: &RefactorContext,
) -> Result<ValidationResult> {
    if let Some(last_result) = iteration_results.last() {
        validate_refactoring_results(last_result, context).await
    } else {
        Ok(ValidationResult {
            overall_success: true,
            compilation_passed: true,
            tests_passed: true,
            quality_improved: false,
            issues_found: vec![],
        })
    }
}

/// Get lint violations for a single file (helper function)
async fn get_single_file_lint_violations(_file_path: &Path) -> Result<Vec<ViolationDetailJson>> {
    // Use clippy and other linting tools for actual implementation
    Ok(vec![])
}

/// Count SATD comments in a single file (helper function)
async fn count_file_satd(_file_path: &Path) -> Result<usize> {
    // Parse file content for SATD comment patterns
    Ok(0)
}

/// Analyze complexity of a single file (helper function)
async fn analyze_file_complexity(_file_path: &Path) -> Result<QualityMetrics> {
    // Use AST-based complexity analysis tools
    Ok(QualityMetrics::default())
}

/// Generate refactoring request for a single file (helper function)
fn generate_single_file_refactor_request(
    _file_path: &Path,
    _violations: Vec<ViolationDetailJson>,
    _complexity: QualityMetrics,
    _satd_count: usize,
) -> Result<serde_json::Value> {
    // Generate comprehensive refactoring analysis
    Ok(serde_json::json!({
        "file": "test.rs",
        "refactoring_needed": false
    }))
}

/// Print summary for single file (helper function)
fn print_single_file_summary(_request: &serde_json::Value) {
    eprintln!("📋 Single file refactoring summary");
}

/// Print detailed results for single file (helper function)
fn print_single_file_detailed(_request: &serde_json::Value) {
    eprintln!("📋 Single file refactoring details");
}
