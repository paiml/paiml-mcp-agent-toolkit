//! Kaizen fixing: automated fix application and AI agent delegation.

use super::scanning::{scan_clippy, scan_rustfmt};
use super::{FindingSource, Fixed, KaizenConfig, KaizenFinding, Tools};
use crate::services::git_snapshot::{Snapshot, ALL_FILES};
use anyhow::{anyhow, bail, Context, Result};
use std::io::stderr;
use std::path::Path;

/// Whether kaizen has a safe fix for this finding of the crate (`None` for a single project).
pub(crate) fn is_fixable(finding: &KaizenFinding, crate_name: Option<&str>) -> bool {
    finding.auto_fixable
        && !finding.fix_applied
        && matches!(
            finding.source,
            FindingSource::Clippy | FindingSource::Rustfmt
        )
        && finding.crate_name.as_deref() == crate_name
}

/// The files as they are now. Without that kaizen changes nothing, because it could not
/// undo a fix that fails.
pub(crate) fn undo_point(path: &Path, files: &'static [&'static str]) -> Option<Snapshot> {
    Snapshot::take(path, files)
        .inspect_err(|e| {
            eprintln!("Kaizen: no fix is applied, because it could not be undone: {e:#}");
        })
        .ok()
}

/// Apply safe deterministic fixes (clippy --fix + cargo fmt) and verify with cargo check.
/// When a step fails, or nothing is fixed, every change since `before` is undone.
///
/// Marks the findings that are gone afterwards and returns how many there are.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn apply_safe_fixes(
    path: &Path,
    crate_name: Option<&str>,
    findings: &mut [KaizenFinding],
    before: &Snapshot,
    tools: Tools,
) -> Result<usize> {
    let has = |source| {
        findings
            .iter()
            .any(|f| f.source == source && is_fixable(f, crate_name))
    };
    let (clippy, fmt) = (has(FindingSource::Clippy), has(FindingSource::Rustfmt));
    let fixed = match fix_and_rescan(path, clippy, fmt, tools) {
        Ok(left) => mark_gone(findings, crate_name, left),
        Err(failure) => {
            eprintln!("Kaizen: {failure:#}");
            0
        }
    };
    if fixed == 0 {
        before.undo()?;
    }
    Ok(fixed)
}

/// Run the fixers and `cargo check`, and return the findings that are left.
fn fix_and_rescan(
    path: &Path,
    clippy: bool,
    fmt: bool,
    tools: Tools,
) -> Result<Vec<KaizenFinding>> {
    if clippy {
        let fix = [
            "clippy",
            "--fix",
            "--allow-dirty",
            "--allow-staged",
            "--quiet",
        ];
        cargo(path, &fix, tools)?;
    }
    if fmt {
        cargo(path, &["fmt"], tools)?;
    }
    cargo(path, &["check", "--quiet"], tools)?;

    // clippy --fix skips what it cannot rewrite safely, so only a new scan tells what is fixed.
    let mut left = Vec::new();
    if clippy {
        left.extend(scan_clippy(path, tools)?);
    }
    if fmt {
        left.extend(scan_rustfmt(path, tools)?);
    }
    Ok(left)
}

fn cargo(path: &Path, args: &[&str], tools: Tools) -> Result<()> {
    let status = tools("cargo")
        .args(args)
        .current_dir(path)
        .stdout(stderr()) // stdout is for kaizen's report
        .status()
        .with_context(|| format!("cannot run cargo {}", args[0]))?;
    if !status.success() {
        bail!("cargo {} failed ({status})", args[0]);
    }
    Ok(())
}

/// Mark every fixable finding that is not in `left` any more.
fn mark_gone(
    findings: &mut [KaizenFinding],
    crate_name: Option<&str>,
    mut left: Vec<KaizenFinding>,
) -> usize {
    let mut fixed = 0;
    for finding in findings.iter_mut().filter(|f| is_fixable(f, crate_name)) {
        let same = left.iter().position(|l| {
            l.source == finding.source
                && l.category == finding.category
                && l.message == finding.message
                && l.file == finding.file
        });
        match same {
            // Two equal warnings in one file: each one left covers one of them.
            Some(index) => drop(left.swap_remove(index)),
            None => {
                finding.fix_applied = true;
                fixed += 1;
            }
        }
    }
    fixed
}

/// Spawn AI sub-agents for complex findings. Runs sequentially in v1.
///
/// Adds what was fixed and committed to `fixed`. The changes of an agent that
/// fails, or that breaks the build, are undone.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn spawn_agents(
    path: &Path,
    crate_name: Option<&str>,
    findings: &mut [KaizenFinding],
    config: &KaizenConfig,
    tools: Tools,
    fixed: &mut Fixed,
) -> Result<()> {
    let max_agents = config.max_agents;
    let open = findings
        .iter_mut()
        .filter(|f| f.agent_fixable && !f.fix_applied && f.crate_name.as_deref() == crate_name)
        .filter(|f| f.agent_prompt.is_some())
        .take(max_agents);

    for (attempt, finding) in open.enumerate() {
        eprintln!(
            "Kaizen: agent [{}/{max_agents}] {}",
            attempt + 1,
            finding.category
        );
        let Some(before) = undo_point(path, ALL_FILES) else {
            break;
        };
        let prompt = finding.agent_prompt.as_deref().unwrap_or_default();
        let status = tools("claude")
            .args([
                "-p",
                prompt,
                "--allowedTools",
                "Bash,Read,Edit,Write,Grep,Glob",
            ])
            .current_dir(path)
            .stdout(stderr())
            .status();
        let status = match status {
            Ok(status) => status,
            Err(e) => {
                eprintln!("Kaizen: failed to spawn claude: {e}");
                break; // claude CLI not available, stop trying
            }
        };

        let outcome = if status.success() {
            cargo(path, &["check", "--quiet"], tools)
        } else {
            Err(anyhow!("the agent failed ({status})"))
        };
        if let Err(failure) = outcome {
            eprintln!("Kaizen: {}: {failure:#}", finding.category);
            before.undo()?;
        } else if before.is_unchanged()? {
            eprintln!("Kaizen: the agent changed nothing for {}", finding.category);
        } else {
            finding.fix_applied = true;
            fixed.agent += 1;
            if config.commit {
                let message = format!("kaizen(agent): fix {}", finding.category);
                commit_since(&before, &message, fixed);
            }
        }
    }

    Ok(())
}

/// Commit what changed since `before`. A refused commit is reported, and the fixes stay.
pub(crate) fn commit_since(before: &Snapshot, message: &str, fixed: &mut Fixed) {
    match before.commit(message) {
        Ok(commit) => fixed.commit = commit.or(fixed.commit.take()),
        Err(failure) => {
            eprintln!("Kaizen: the fixes are not committed: {failure:#}");
            fixed.commit_failed = true;
        }
    }
}
