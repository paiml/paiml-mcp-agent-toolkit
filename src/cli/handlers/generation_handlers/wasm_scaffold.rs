#![cfg_attr(coverage_nightly, coverage(off))]
//! WASM project scaffolding handlers
//!
//! TICKET-PMAT-5031: WASM scaffolding

use anyhow::Result;
use std::path::PathBuf;

/// Parameters for WASM scaffolding
pub struct ScaffoldWasmParams {
    pub name: String,
    pub framework: String,
    pub features: Vec<String>,
    pub quality: String,
    pub output: Option<PathBuf>,
    pub force: bool,
    pub dry_run: bool,
}

/// Handle WASM scaffolding command
///
/// # Complexity
/// - Time: O(n) where n is project size
/// - Cyclomatic: 5
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_scaffold_wasm(params: ScaffoldWasmParams) -> Result<()> {
    use crate::cli::progress::ProgressIndicator;
    use crate::scaffold::config::{QualityGateConfig, ScaffoldConfig, TemplateType, WasmFramework};
    use crate::scaffold::ScaffoldEngine;

    refuse_options_without_effect(&params)?;
    let ScaffoldWasmParams {
        name,
        framework,
        output,
        force,
        dry_run,
        ..
    } = params;

    let config = ScaffoldConfig {
        project_name: name.clone(),
        template_type: TemplateType::Wasm {
            based_on: WasmFramework::WasmLabs,
        },
        features: Vec::new(),
        quality_gates: QualityGateConfig::default(),
    };
    let project_dir = output.unwrap_or_else(|| PathBuf::from(".")).join(&name);

    if dry_run {
        eprintln!("🔍 Dry run - would create WASM project: {name}");
        eprintln!("  Location: {}", project_dir.display());
        eprintln!("  Framework: {framework}");
        return Ok(());
    }

    let engine = ScaffoldEngine::new()?;
    engine.validate_config(&config)?;

    if project_dir.exists() && !force {
        let error = format!(
            "ERROR: Directory already exists\n  Location: {}\n\n  Suggestions:\n  - Use --force to write into it; a file that is replaced is kept as <file>.pmat-backup\n  - Choose a different project name\n  - Remove the existing directory manually",
            project_dir.display()
        );
        return Err(anyhow::anyhow!(error));
    }

    let progress = ProgressIndicator::new(&format!("Scaffolding WASM project '{}'...", name));
    let start = std::time::Instant::now();

    engine.scaffold_in(&config, &project_dir)?;

    let duration = start.elapsed();
    progress.finish_with_message(&format!(
        "WASM project '{}' created ({:.1}s)",
        name,
        duration.as_secs_f64()
    ));

    eprintln!("  Location: {}", project_dir.display());
    eprintln!("  Framework: {}", framework);
    eprintln!();
    eprintln!("Next steps:");
    eprintln!("  cd {}", project_dir.display());
    eprintln!("  wasm-pack build");
    eprintln!("  wasm-pack test --headless --firefox");

    Ok(())
}

/// There is one set of WASM templates. `--framework pure-wasm`, `--features` and `--quality`
/// were accepted and named in the result, and the project was the same without them.
fn refuse_options_without_effect(params: &ScaffoldWasmParams) -> Result<()> {
    let option = match params.framework.as_str() {
        "wasm-labs" if !params.features.is_empty() => "--features",
        "wasm-labs" if !params.quality.eq_ignore_ascii_case("strict") => "--quality",
        "wasm-labs" => return Ok(()),
        "pure-wasm" => "--framework pure-wasm",
        framework => anyhow::bail!(
            "ERROR: Unknown WASM framework: '{framework}'\n\n  Suggestions:\n  - Use 'wasm-labs'\n  - Run 'pmat scaffold wasm --help' for more information"
        ),
    };
    Err(crate::cli_exit::with_code(
        crate::cli_exit::ExitCode::MisuseError,
        anyhow::anyhow!(
            "{option} is not implemented: every WASM project gets the same files. \
             Run the command without it."
        ),
    ))
}
