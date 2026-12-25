//! TDG enforcement hooks installation (Sprint 66 Phase 3)

#![cfg_attr(coverage_nightly, coverage(off))]

use crate::services::hook_files::{self, HookWrite};
use crate::tdg::TdgHooksConfig;
use anyhow::{Context, Result};
use std::fs;
use std::path::Path;

/// Escape shell metacharacters in template substitution values (CB-1336 fix).
/// Prevents injection when config values like baseline_path contain shell metacharacters.
fn shell_escape(s: &str) -> String {
    let mut escaped = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '$' | '`' | '\\' | '"' | '!' | '(' | ')' | '{' | '}' | '|' | '&' | ';' | '<' | '>'
            | '\'' | '\n' => {
                escaped.push('\\');
                escaped.push(c);
            }
            _ => escaped.push(c),
        }
    }
    escaped
}

/// Wrapper function for TDG hooks installation
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) async fn install_tdg_hooks_wrapper(replace: bool) -> Result<()> {
    let project_root = std::env::current_dir()?;
    let hooks = install_tdg_hooks(&project_root, replace).await?;
    let hooks_dir = super::hooks_command::resolve_hooks_dir(&project_root);

    println!("✅ TDG enforcement hooks installed:");
    for name in hook_files::installed(&hooks) {
        let purpose = if name == "pre-commit" {
            "TDG quality checks"
        } else {
            "baseline auto-update"
        };
        println!("  - {} ({purpose})", hooks_dir.join(name).display());
    }
    for note in hook_files::notes(&hooks) {
        println!("  {}", crate::cli::colors::warn(&note));
    }
    println!();
    println!("Configuration: {}", settings_source(&project_root));

    Ok(())
}

/// Where the settings came from that are now part of the hooks.
pub(super) fn settings_source(project_root: &Path) -> &'static str {
    if project_root.join(".pmat/tdg-rules.toml").exists() {
        ".pmat/tdg-rules.toml"
    } else {
        "the defaults (there is no .pmat/tdg-rules.toml)"
    }
}

/// Install TDG enforcement hooks
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) async fn install_tdg_hooks(project_root: &Path, replace: bool) -> Result<TdgHooks> {
    // Ask git: in a linked worktree `.git` is a file, so joining `.git/hooks` fails (#1285).
    let hooks_dir = super::hooks_command::resolve_hooks_dir(project_root);
    install_tdg_hooks_in(project_root, &hooks_dir, replace).await
}

/// What happened to the pre-commit and to the post-commit hook.
type TdgHooks = [(&'static str, HookWrite); 2];

/// [`install_tdg_hooks`] into an explicit hooks directory (tests pass one resolved
/// with the user's git config switched off). Only `replace` replaces hooks pmat did not write.
pub(crate) async fn install_tdg_hooks_in(
    project_root: &Path,
    hooks_dir: &Path,
    replace: bool,
) -> Result<TdgHooks> {
    let git_dir = project_root.join(".git");

    // Verify .git directory exists
    if !git_dir.exists() {
        return Err(anyhow::anyhow!(
            "Not a git repository (no .git directory found)"
        ));
    }
    // Without the pre-commit hook nothing is enforced, so stop before writing anything.
    if !replace && hook_files::is_foreign(&hooks_dir.join("pre-commit")) {
        anyhow::bail!(super::hooks_command::FOREIGN_PRE_COMMIT);
    }

    // Create hooks directory if it doesn't exist
    if !hooks_dir.exists() {
        fs::create_dir_all(hooks_dir).context("Failed to create .git/hooks directory")?;
    }

    // No file means the defaults. A file that cannot be read stops the installation.
    let config = TdgHooksConfig::load(project_root)?;
    crate::cli::handlers::tdg_handlers::parse_min_grades(&config.quality_gates.min_grade_option())
        .context("a minimum grade in .pmat/tdg-rules.toml")?;

    Ok([
        (
            "pre-commit",
            install_tdg_pre_commit_hook(hooks_dir, &config, replace)?,
        ),
        (
            "post-commit",
            install_tdg_post_commit_hook(hooks_dir, &config, replace)?,
        ),
    ])
}

/// Install pre-commit hook with TDG enforcement
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn install_tdg_pre_commit_hook(
    hooks_dir: &Path,
    config: &TdgHooksConfig,
    replace: bool,
) -> Result<HookWrite> {
    hook_files::write_hook(
        &hooks_dir.join("pre-commit"),
        &pre_commit_text(config),
        replace,
    )
}

/// The two hooks of `--tdg-enforcement` with the settings `config`.
pub(super) fn hook_texts(config: &TdgHooksConfig) -> [String; 2] {
    [pre_commit_text(config), post_commit_text(config)]
}

/// Sets `PMAT_TREE`: the folder where the hooks read the files as they are staged.
pub(super) const STAGED_TREE: &str = include_str!("../../../../templates/hooks/staged-tree.sh");

fn pre_commit_text(config: &TdgHooksConfig) -> String {
    // Read template
    let template = include_str!("../../../../templates/hooks/pre-commit-tdg.sh")
        .replace("# {{STAGED_TREE}}\n", STAGED_TREE);

    // Substitute configuration values (shell-escaped to prevent injection per CB-1336)
    template
        .replace(
            "{{BASELINE_PATH}}",
            &shell_escape(&config.baseline.baseline_path),
        )
        .replace(
            "{{MIN_GRADE}}",
            &shell_escape(&config.quality_gates.min_grade_option()),
        )
        .replace(
            "{{MAX_SCORE_DROP}}",
            &config.quality_gates.max_score_drop.to_string(),
        )
        .replace(
            "{{ALLOW_GRADE_DROP}}",
            &config.quality_gates.allow_grade_drop.to_string(),
        )
        .replace(
            "{{MODE}}",
            &shell_escape(&config.quality_gates.mode.to_string()),
        )
        .replace(
            "{{BLOCK_ON_REGRESSION}}",
            &config.quality_gates.block_on_regression.to_string(),
        )
        .replace(
            "{{BLOCK_ON_NEW_FILES}}",
            &config
                .quality_gates
                .block_on_new_files_below_threshold
                .to_string(),
        )
}

/// Install post-commit hook for baseline auto-update
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn install_tdg_post_commit_hook(
    hooks_dir: &Path,
    config: &TdgHooksConfig,
    replace: bool,
) -> Result<HookWrite> {
    hook_files::write_hook(
        &hooks_dir.join("post-commit"),
        &post_commit_text(config),
        replace,
    )
}

fn post_commit_text(config: &TdgHooksConfig) -> String {
    // Read template
    let template = include_str!("../../../../templates/hooks/post-commit-tdg.sh");

    // Substitute configuration values (shell-escaped to prevent injection per CB-1336)
    template
        .replace(
            "{{BASELINE_PATH}}",
            &shell_escape(&config.baseline.baseline_path),
        )
        .replace(
            "{{AUTO_UPDATE}}",
            &config.baseline.auto_update_on_commit.to_string(),
        )
        .replace(
            "{{STORE_IN_GIT}}",
            &config.baseline.store_in_git.to_string(),
        )
}

#[cfg(test)]
mod shell_escape_tests {
    use super::shell_escape;

    /// The cases cover `$`, `"`, `\` and newline, plus one input without any of
    /// them that must come back unchanged.
    #[test]
    fn shell_escape_prefixes_listed_characters_with_a_backslash() -> anyhow::Result<()> {
        let cases: [(&str, &str); 5] = [
            ("cp $HOME/x", "cp \\$HOME/x"),
            ("say \"hi\"", "say \\\"hi\\\""),
            ("a\\b", "a\\\\b"),
            ("x\ny", "x\\\ny"),
            ("plain-path/file.txt", "plain-path/file.txt"),
        ];
        for (input, want) in cases {
            let got = shell_escape(input);
            anyhow::ensure!(
                got == want,
                "shell_escape({input:?}) = {got:?}, want {want:?}"
            );
        }
        Ok(())
    }
}
