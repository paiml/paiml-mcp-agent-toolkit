// Init, upgrade, and scaffold handlers for comply subcommands.
//
// This file is include!()'d into migrate_handlers.rs scope,
// which itself is include!()'d into comply_handlers/mod.rs.
// No `use` imports or `#!` inner attributes allowed.

/// Initialize .pmat/project.toml with current version and scaffold config files
async fn handle_init(project_path: &Path, force: bool) -> Result<()> {
    use crate::cli::colors as c;

    let config_path = project_path.join(".pmat").join("project.toml");

    if config_path.exists() && !force {
        println!("Project already initialized at {}", c::path(&config_path.display().to_string()));
        println!("Use {} to overwrite existing configuration.", c::label("--force"));
        return Ok(());
    }

    // Create .pmat directory, with its own ignore rule (#1070); the config
    // write below reports if the directory could not be made.
    crate::utils::pmat_cache_dir::ensure_cache_dir(project_path);

    // With --force: the former configuration may have been edited.
    if let Some(backup) = back_up(project_path, &[".pmat/project.toml"])? {
        println!("Your former project.toml is saved in {}", c::path(&backup.display().to_string()));
    }

    // Create default config
    let config = ProjectConfig::default();
    let content = toml::to_string_pretty(&config)?;
    fs::write(&config_path, &content)?;

    crate::status_println!(
        "{}", c::pass(&format!("Initialized PMAT project at {}", c::path(&config_path.display().to_string())))
    );

    // The user's own files are kept, also with --force (GH-2710)
    let project_name = project_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("my-project");
    for (name, content) in [
        (".pmat.yaml", generate_default_pmat_yaml()),
        ("CLAUDE.md", generate_claude_md(project_name)),
    ] {
        let path = project_path.join(name);
        if path.symlink_metadata().is_ok() {
            crate::status_println!("{}", c::skip(&format!("Kept your {name}")));
        } else {
            fs::write(&path, content)?;
            crate::status_println!("{}", c::pass(&format!("Generated {name}")));
        }
    }

    crate::status_println!("\n{} v{}", c::label("Project version:"), PMAT_VERSION);
    crate::status_println!("\n{}", c::label("Next steps:"));
    crate::status_println!("  1. Run '{}' to verify compliance", c::label("pmat comply check"));
    crate::status_println!("  2. Run '{}' to install git hooks", c::label("pmat hooks init"));
    crate::status_println!("  3. Run '{}' to check code quality", c::label("pmat quality-gate"));
    crate::status_println!("  4. Edit {} to add project-specific instructions", c::path("CLAUDE.md"));

    Ok(())
}

fn generate_default_pmat_yaml() -> String {
    r#"# PMAT Compliance Configuration
# See: pmat comply check --help

comply:
  # Check configurations (disable individual checks)
  checks:
    cb-050: { enabled: true, severity: critical }
    cb-060: { enabled: true, severity: error }
  # Global thresholds
  thresholds:
    coverage: 85.0
    complexity: 20
    dead_code_pct: 5.0
  # Suppression rules for false positives
  # suppressions:
  #   - rules: ["CB-954"]
  #     reason: "max_tokens is an LLM parameter, not a secret"
  #   - rules: ["CB-501"]
  #     files: ["examples/**"]
  #     reason: "Examples use unwrap for brevity"
  #     expires: "2026-12-31"

quality:
  tdg_enabled: true
  min_tdg_score: 70.0
"#
    .to_string()
}

fn generate_claude_md(project_name: &str) -> String {
    format!(
        r#"# Claude Code Configuration for {project_name}

## Code Search Policy

**ALWAYS prefer `pmat query` over grep/glob for code search.**

`pmat query` returns quality-annotated, semantically ranked results with TDG grades,
complexity, fault patterns, and call graphs.

| Task | Command |
|------|---------|
| Find functions by intent | `pmat query "error handling" --limit 10` |
| Find high-quality examples | `pmat query "serialize" --min-grade A` |
| Regex search | `pmat query --regex "fn\s+handle_\w+" --limit 10` |
| Literal string search | `pmat query --literal "unwrap()" --limit 10` |
| Include source code | `pmat query "tokenize" --include-source` |

## Quality Standards

- Run `pmat comply check` before committing
- Run `pmat quality-gate` to validate code quality
- Run `pmat analyze complexity --file <path>` for per-file metrics

## Coverage

Use `cargo llvm-cov` exclusively (NEVER use cargo-tarpaulin).

```bash
pmat query --coverage-gaps --limit 30 --exclude-tests
```

## Git Workflow

- Work directly on master branch
- Run pre-commit hooks: `pmat hooks init`
"#
    )
}

/// Handle upgrade to a specific style (e.g., Popperian)
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_upgrade(project_path: &Path, target: &str, dry_run: bool) -> Result<()> {
    use crate::cli::colors as c;
    use crate::cli::handlers::work_contract::{WorkContract, FileManifest};
    use crate::cli::handlers::work_falsification;

    if target != "popperian" {
        anyhow::bail!("Unsupported upgrade target: {}. Only 'popperian' is supported currently.", target);
    }

    crate::status_println!("\n{}", c::header("Upgrading project to Popperian Falsification standard..."));

    if dry_run {
        crate::status_println!("{}\n", c::dim("(dry-run mode - no changes will be made)"));
    }

    let head = std::process::Command::new("git")
        .args(["rev-parse", "--verify", "HEAD"])
        .current_dir(project_path)
        .output()?;
    if !head.status.success() {
        anyhow::bail!(
            "the baseline needs a git repository with a commit: {}",
            String::from_utf8_lossy(&head.stderr).trim()
        );
    }

    // 1. Baseline Capture
    crate::status_println!("   {} Capturing Day 0 baseline...", c::label("\u{1f4f8}"));
    if !dry_run {
        let baseline_sha = String::from_utf8_lossy(&head.stdout).trim().to_string();

        let mut contract = WorkContract::new("baseline-v1".to_string(), baseline_sha);

        // Capture actual metrics
        let (tdg, cov, rs) = work_falsification::capture_baseline(project_path).await?;
        contract.baseline_tdg = tdg;
        contract.baseline_coverage = cov;
        contract.baseline_rust_score = rs;

        // Generate manifest
        crate::status_println!("   {} Generating file manifest...", c::label("\u{1f4c2}"));
        contract.baseline_file_manifest = FileManifest::build(project_path)?;

        // 2. Debt Recognition
        crate::status_println!("   {} Scanning for legacy debt...", c::label("\u{1f50d}"));
        contract.acknowledge_legacy_debt(project_path)?;

        contract.save(project_path)?;
        crate::status_println!("   {}", c::pass(&format!("Contract saved to {}", c::path(".pmat-work/baseline-v1/contract.json"))));
    }

    // 3. Hook Installation
    crate::status_println!("   {} Installing enforcement hooks...", c::label("\u{1fa9d}"));
    if !dry_run {
        handle_enforce(project_path, true, false, ComplyOutputFormat::Text)
            .await
            .map_err(|e| e.context("the baseline is saved, but the hooks are not installed"))?;
    }

    if dry_run {
        crate::status_println!("\n{}", c::pass("Dry-run complete. Run without --dry-run to apply changes."));
    } else {
        crate::status_println!("\n{}", c::pass("Project successfully upgraded to Popperian standard!"));
        crate::status_println!("   New work items will now require 95% coverage and no TDG regression.");
    }

    Ok(())
}
