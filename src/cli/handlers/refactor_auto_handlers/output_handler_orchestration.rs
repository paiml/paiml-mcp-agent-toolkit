// Main refactoring orchestration and single-file handling.
// Included via include!() — shares parent module scope.


// Markdown utilities moved to refactor_auto_types.rs for file health compliance (CB-040)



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

















