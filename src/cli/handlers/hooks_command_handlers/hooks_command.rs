//! Core HooksCommand struct and lifecycle methods (install, uninstall, status, verify, refresh, run)

#![cfg_attr(coverage_nightly, coverage(off))]

use super::types::{
    HookInstallResult, HookRefreshResult, HookRunResult, HookStatus, HookUninstallResult,
    HookVerificationResult,
};
use crate::services::hook_files::{self, HookWrite};
use anyhow::Result;
use chrono::Local;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The directory git runs hooks from, for the repository containing `dir`.
///
/// Asks git (`git rev-parse --git-path hooks`) rather than joining `.git/hooks`: in a
/// linked worktree `.git` is a FILE, so the join fails with "Not a directory (os error
/// 20)" (#1285), and it would also ignore `core.hooksPath`. Falls back to
/// `<dir>/.git/hooks` only when git itself cannot answer (not a repo, no git binary).
pub(crate) fn resolve_hooks_dir(dir: &Path) -> PathBuf {
    git_hooks_dir(dir, &[]).unwrap_or_else(|| dir.join(".git").join("hooks"))
}

/// `git rev-parse --git-path hooks` run in `dir`, with extra `envs` for the git process
/// (tests use them to isolate from the user's global config). A relative answer is
/// relative to `dir`; older gits print one, so it is joined rather than trusted as-is.
pub(super) fn git_hooks_dir(dir: &Path, envs: &[(&str, &str)]) -> Option<PathBuf> {
    let out = Command::new("git")
        .args(["rev-parse", "--git-path", "hooks"])
        .current_dir(dir)
        .envs(envs.iter().copied())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let answer = text.trim_end_matches(['\n', '\r']);
    if answer.is_empty() {
        return None;
    }
    let path = PathBuf::from(answer);
    Some(if path.is_absolute() {
        path
    } else {
        dir.join(path)
    })
}

/// The root of the working tree that `dir` is in: git starts the hooks there.
pub(super) fn working_tree_root(dir: &Path) -> PathBuf {
    let root = crate::services::git_snapshot::git_command(dir)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok());
    match root
        .as_deref()
        .map(|text| text.trim_end_matches(['\n', '\r']))
    {
        Some(root) if !root.is_empty() => PathBuf::from(root),
        _ => dir.to_path_buf(),
    }
}

/// Why `hooks install` stops when the pre-commit hook is the user's own.
pub(super) const FOREIGN_PRE_COMMIT: &str = "Existing pre-commit hook not PMAT-managed. \
     Use --force to replace it; yours is kept as a backup.";

/// Hooks command implementation
pub struct HooksCommand {
    pub(super) hooks_dir: PathBuf,
}

impl HooksCommand {
    /// Create new hooks command with specified directories
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(hooks_dir: PathBuf, _config_path: PathBuf) -> Self {
        Self { hooks_dir }
    }

    /// Get default hooks command for current repository
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn for_current_repo() -> Result<Self> {
        let current_dir = std::env::current_dir()?;
        let hooks_dir = resolve_hooks_dir(&current_dir);
        let config_path = current_dir.join("pmat.toml");

        Ok(Self::new(hooks_dir, config_path))
    }

    /// Install or update pre-commit hooks
    ///
    /// Only `force` replaces a hook pmat did not write, and it always keeps that hook as
    /// a backup (GH-2710). A pmat hook with another text is copied too, whatever `_backup` says:
    /// the command line cannot switch `--backup` off.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn install(
        &self,
        force: bool,
        _backup: bool,
        interactive: bool,
        strict: bool,
    ) -> Result<HookInstallResult> {
        let hook_path = self.hooks_dir.join("pre-commit");
        if !force && hook_files::is_foreign(&hook_path) {
            return Ok(HookInstallResult {
                success: false,
                hook_created: false,
                backup_created: false,
                message: FOREIGN_PRE_COMMIT.to_string(),
            });
        }
        // Interactive mode: prompt user for configuration preferences
        if interactive {
            self.run_interactive_setup()?;
        }

        // Create hooks directory if it doesn't exist
        fs::create_dir_all(&self.hooks_dir)?;

        // AD-03: --strict OR [hooks] strict, resolved once so the pre-commit and the
        // commit-msg hook can never disagree about it.
        let strict = strict || Self::configured_strict();
        // Generate hook content from template
        let hook_content = self.generate_hook_content(strict).await?;

        let hooks = [
            (
                "pre-commit",
                hook_files::write_hook(&hook_path, &hook_content, force)?,
            ),
            // Fast local gate
            ("pre-push", self.install_pre_push_hook(force)?),
            // AD-03: the ticket check needs the message, which only commit-msg sees.
            ("commit-msg", self.write_commit_msg_hook(strict, force)?),
        ];

        let mut lines = vec![format!(
            "Installed hooks: {}",
            hook_files::installed(&hooks).join(", ")
        )];
        lines.extend(hook_files::notes(&hooks));
        let has_backup = |outcome: &HookWrite| {
            matches!(
                outcome,
                HookWrite::Replaced { .. } | HookWrite::Updated { .. }
            )
        };
        Ok(HookInstallResult {
            success: true,
            hook_created: true,
            backup_created: hooks.iter().any(|(_, outcome)| has_backup(outcome)),
            message: lines.join("\n"),
        })
    }

    /// Uninstall PMAT-managed hooks
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn uninstall(&self, restore_backup: bool) -> Result<HookUninstallResult> {
        // Every hook `install` writes, with or without `--tdg-enforcement`: users who uninstalled
        // were told "Pre-commit hook uninstalled successfully" while the PMAT pre-push gate kept
        // firing on every push, with no command that reported or removed it.
        let hooks = ["pre-commit", "pre-push", "commit-msg", "post-commit"];
        let mut removed = Vec::new();
        for hook in hooks {
            if self.remove_hook(hook)? {
                removed.push(hook);
            }
        }
        // A pre-commit hook that is still there is the user's, or that of another command, such
        // as `comply enforce`.
        let pre_commit = self.hooks_dir.join("pre-commit");
        let success = !pre_commit.exists();

        // `install --force` keeps a backup of each of them.
        let mut backup_restored = false;
        if restore_backup {
            for hook in hooks {
                backup_restored |= hook_files::restore_backup(&self.hooks_dir.join(hook))?;
            }
        }

        let mut lines = Vec::new();
        if !success {
            let kept = if hook_files::is_foreign(&pre_commit) {
                "The pre-commit hook is not PMAT-managed and was kept"
            } else {
                "The pre-commit hook of another pmat command was kept. \
                 `pmat comply enforce --disable` removes it"
            };
            lines.push(kept.to_string());
        }
        if !removed.is_empty() {
            lines.push(format!("Uninstalled hooks: {}", removed.join(", ")));
        } else if success {
            lines.push("No hook to uninstall".to_string());
        }
        Ok(HookUninstallResult {
            success,
            hook_removed: !removed.is_empty(),
            backup_restored,
            message: lines.join("\n"),
        })
    }

    /// Remove the hook `name`, if `hooks install` wrote the one that is there.
    ///
    /// Returns whether a hook was removed. Any other hook is left alone.
    fn remove_hook(&self, name: &str) -> Result<bool> {
        let hook_path = self.hooks_dir.join(name);
        let ours = hook_files::is_from_install(&hook_path);
        if ours {
            fs::remove_file(&hook_path)?;
        }
        Ok(ours)
    }

    /// Show hook installation status
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn status(&self) -> Result<HookStatus> {
        let hook_path = self.hooks_dir.join("pre-commit");

        if !hook_path.exists() {
            return Ok(HookStatus {
                installed: false,
                is_pmat_managed: false,
                config_up_to_date: false,
                last_updated: None,
                hook_content_preview: None,
            });
        }

        let is_pmat_managed = self.is_pmat_managed(&hook_path)?;
        let content = fs::read_to_string(&hook_path)?;
        let preview = content.lines().take(10).collect::<Vec<_>>().join("\n");

        // Get modification time
        let metadata = fs::metadata(&hook_path)?;
        let modified = metadata.modified()?;
        let datetime = chrono::DateTime::<Local>::from(modified);

        // Check if config is up-to-date by comparing normalized content
        let config_up_to_date = if is_pmat_managed {
            match self.generate_hook_content(self.installed_strict()).await {
                Ok(expected) => {
                    Self::normalize_hook_content(&content)
                        == Self::normalize_hook_content(&expected)
                }
                Err(_) => false, // Can't generate expected content, assume outdated
            }
        } else {
            false
        };

        Ok(HookStatus {
            installed: true,
            is_pmat_managed,
            config_up_to_date,
            last_updated: Some(datetime.format("%Y-%m-%d %H:%M:%S").to_string()),
            hook_content_preview: Some(preview),
        })
    }

    /// Verify hooks work with current configuration
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn verify(&self, fix: bool) -> Result<HookVerificationResult> {
        let hook_path = self.hooks_dir.join("pre-commit");
        let mut issues = Vec::new();
        let mut fixes_applied = Vec::new();

        if !hook_path.exists() {
            issues.push("Hook not installed".to_string());
            if fix {
                let result = self
                    .install(false, true, false, self.installed_strict())
                    .await?;
                let report = if result.success {
                    &mut fixes_applied
                } else {
                    &mut issues
                };
                report.extend(result.message.lines().map(str::to_string));
            }
        } else if !self.is_pmat_managed(&hook_path)? {
            issues.push("Hook not PMAT-managed".to_string());
        } else {
            // Check if hook content is up-to-date (TICKET-PMAT-6011)
            // Strip timestamps before comparing to avoid false positives
            let current_content = fs::read_to_string(&hook_path)?;
            let expected_content = self.generate_hook_content(self.installed_strict()).await?;

            let current_normalized = Self::normalize_hook_content(&current_content);
            let expected_normalized = Self::normalize_hook_content(&expected_content);

            if current_normalized != expected_normalized {
                issues.push("Hook content outdated".to_string());
                if fix {
                    let hook = hook_files::write_hook(&hook_path, &expected_content, false)?;
                    fixes_applied.push("Updated hook content".to_string());
                    fixes_applied.extend(hook_files::notes(&[("pre-commit", hook)]));
                }
            }
        }

        Ok(HookVerificationResult {
            is_valid: issues.is_empty() || (!fixes_applied.is_empty() && fix),
            issues,
            fixes_applied,
        })
    }

    /// Regenerate hooks from current configuration
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn refresh(&self) -> Result<HookRefreshResult> {
        let hook_path = self.hooks_dir.join("pre-commit");

        if !hook_path.exists() {
            return Ok(HookRefreshResult {
                success: false,
                hook_updated: false,
                config_changes_detected: false,
                message: "No hook to refresh".to_string(),
            });
        }

        if !self.is_pmat_managed(&hook_path)? {
            return Ok(HookRefreshResult {
                success: false,
                hook_updated: false,
                config_changes_detected: false,
                message: "Hook is not PMAT-managed".to_string(),
            });
        }

        let current_content = fs::read_to_string(&hook_path)?;
        let new_content = self.generate_hook_content(self.installed_strict()).await?;

        let config_changes_detected = current_content != new_content;

        let mut lines = vec![if config_changes_detected {
            "Hook refreshed with configuration changes".to_string()
        } else {
            "Hook already up-to-date".to_string()
        }];
        if config_changes_detected {
            let hook = hook_files::write_hook(&hook_path, &new_content, false)?;
            lines.extend(hook_files::notes(&[("pre-commit", hook)]));
        }

        Ok(HookRefreshResult {
            success: true,
            hook_updated: config_changes_detected,
            config_changes_detected,
            message: lines.join("\n"),
        })
    }

    /// Run hooks on files (for CI/CD integration)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn run(&self, all_files: bool, verbose: bool) -> Result<HookRunResult> {
        self.run_in(&std::env::current_dir()?, all_files, verbose)
    }

    /// [`Self::run`] for the repository that `dir` is in. The hook lists the files relative to
    /// the folder it starts in, so `--all-files` in a subfolder checked only that folder.
    pub(super) fn run_in(
        &self,
        dir: &Path,
        all_files: bool,
        verbose: bool,
    ) -> Result<HookRunResult> {
        let hook_path = dir.join(&self.hooks_dir).join("pre-commit");
        if let Some(output) = self.refusal(&hook_path, all_files)? {
            return Ok(HookRunResult {
                success: false,
                checks_passed: 0,
                checks_failed: 0,
                output,
            });
        }

        if verbose {
            println!("🔍 Running pre-commit hooks...");
            if all_files {
                println!("  Mode: All files");
            } else {
                println!("  Mode: Staged files only");
            }
        }

        // Run the hook script
        let output = Command::new("bash")
            .arg(&hook_path)
            .current_dir(working_tree_root(dir))
            .env("PMAT_HOOKS_ALL_FILES", if all_files { "1" } else { "0" })
            .output()?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let combined_output = format!("{stdout}{stderr}");

        let success = output.status.success();

        // Count passed/failed checks from output, without the closing verdict
        let verdicts = combined_output
            .matches("✅ All quality gates passed!")
            .count();
        let checks_passed = combined_output.matches("✅").count() - verdicts;
        let checks_failed = combined_output.matches("❌").count();

        Ok(HookRunResult {
            success,
            checks_passed,
            checks_failed,
            output: combined_output,
        })
    }

    /// Why the hook is not run, if it is not
    fn refusal(&self, hook_path: &Path, all_files: bool) -> Result<Option<String>> {
        if !hook_path.exists() {
            return Ok(Some("Pre-commit hook not installed".to_string()));
        }
        // The hook has to know the switch: that of `--tdg-enforcement`, of an older pmat, or your
        // own, checks what it checks, and `--all-files` said "All files" above that result.
        if !all_files || fs::read_to_string(hook_path)?.contains("PMAT_HOOKS_ALL_FILES") {
            return Ok(None);
        }
        let advice = if self.is_pmat_managed(hook_path)? {
            "`pmat hooks refresh` brings it up to date."
        } else {
            "It has no mode for that: run it without `--all-files`."
        };
        let output = format!("The installed pre-commit hook cannot check all files. {advice}");
        Ok(Some(output))
    }

    /// Install pre-push hook (fast local quality gate).
    /// Write the `commit-msg` hook (AD-03). Under `strict` a message without
    /// a `Pmat-Ticket:` trailer — or, failing that, a ticket id / issue
    /// reference matching the configured pattern anywhere in the message —
    /// is refused; otherwise the hook warns and lets the commit through.
    ///
    /// `strict` is the `--strict` flag OR `[hooks] strict = true`; the
    /// pattern comes from `[hooks] ticket_pattern`.
    /// `[hooks] strict` from the configuration, or false when there is no configuration.
    pub(crate) fn configured_strict() -> bool {
        crate::services::configuration_service::configuration()
            .get_config()
            .map(|c| c.hooks.strict)
            .unwrap_or(false)
    }

    /// Whether the pre-commit hook on disk was installed strict. `hooks verify --fix`,
    /// `hooks update` and the comply auto-install re-generate the hook from this, so a
    /// `--strict` given once is not silently dropped by the next automatic rewrite.
    pub(crate) fn installed_strict(&self) -> bool {
        let installed = fs::read_to_string(self.hooks_dir.join("pre-commit")).unwrap_or_default();
        installed.contains("export PMAT_HOOKS_STRICT=1") || Self::configured_strict()
    }

    /// Never replaces a `commit-msg` hook pmat did not write.
    pub(crate) fn install_commit_msg_hook(&self, strict: bool) -> Result<HookWrite> {
        self.write_commit_msg_hook(strict, false)
    }

    fn write_commit_msg_hook(&self, strict: bool, replace: bool) -> Result<HookWrite> {
        let pattern = crate::services::configuration_service::configuration()
            .get_config()
            .map(|c| c.hooks.ticket_pattern)
            .unwrap_or_else(|_| "PMAT-[0-9]+|#[0-9]+".to_string());
        let hook_path = self.hooks_dir.join("commit-msg");
        let content = Self::generate_commit_msg_hook(strict, &pattern);
        fs::create_dir_all(&self.hooks_dir)?;
        hook_files::write_hook(&hook_path, &content, replace)
    }

    /// The `commit-msg` hook text. `$1` is the message file.
    ///
    /// With `docs/roadmaps/roadmap.yaml` present the hook applies CB-2113's
    /// predicate, the one CI runs (PMAT-727): the message's LAST paragraph must
    /// carry a `Pmat-Ticket:` trailer — `git interpret-trailers --parse` is the
    /// same parser as the rule's `%(trailers:key=Pmat-Ticket)`, and git reads
    /// trailers from the last paragraph only — and every id it names must exist
    /// in the staged roadmap and must not be completed or cancelled. Without a
    /// roadmap CB-2113 does not judge, so a ticket id or issue reference matching
    /// `pattern` is accepted: the one intended difference, pinned by
    /// `without_a_roadmap_the_hook_keeps_the_ticket_pattern_and_cb2113_skips`.
    pub(crate) fn generate_commit_msg_hook(strict: bool, pattern: &str) -> String {
        COMMIT_MSG_HOOK_TEMPLATE
            .replace("__STRICT__", if strict { "1" } else { "0" })
            .replace("__PATTERN__", pattern)
            .replace(
                crate::services::closing_keywords::LINT_PLACEHOLDER,
                crate::services::closing_keywords::LINT_SH,
            )
    }

    fn install_pre_push_hook(&self, replace: bool) -> Result<HookWrite> {
        let hook_path = self.hooks_dir.join("pre-push");

        let hook_content = r#"#!/usr/bin/env bash
# PMAT Pre-Push Quality Gate (O(1))
# auto-managed by PMAT — DO NOT EDIT
#
# Fast local gate (<2s). CI owns build/clippy/test.
# Bypass with: git push --no-verify

set -euo pipefail

# Skip for non-Rust repos
if [ ! -f Cargo.toml ]; then
    exit 0
fi

echo "🔍 PMAT Pre-Push Quality Gate"
echo "=============================="

FAILED=0

# 1. Format check (fast, ~1s — stylistic only, pre-commit handles per-file)
echo -n "  Format check... "
if cargo fmt --all -- --check > /dev/null 2>&1; then
    echo "✅"
else
    echo "❌"
    echo "   Run: cargo fmt --all"
    FAILED=1
fi

# Clippy is NOT re-run here: PMAT-630 moved it into the pre-commit hook, where
# it is content-addressed and costs ~0.3s on an already-proven tree. Every commit
# being pushed has therefore already been linted with `ci / lint`'s exact flags.
# Build and test still belong to CI, so `git push` stays O(1).

if [ "$FAILED" -ne 0 ]; then
    echo ""
    echo "❌ Pre-push gate FAILED — fix issues before pushing"
    echo "   Bypass (emergency): git push --no-verify"
    exit 1
fi

echo ""
echo "✅ Pre-push gate passed"
"#;

        hook_files::write_hook(&hook_path, hook_content, replace)
    }
}

/// The `commit-msg` hook, with `__STRICT__` and `__PATTERN__` filled in by
/// [`HooksCommand::generate_commit_msg_hook`]. Not a `format!` string: the awk
/// program's braces would each need doubling there.
const COMMIT_MSG_HOOK_TEMPLATE: &str = r##"#!/usr/bin/env bash
# PMAT commit-msg hook — ticket linking (AD-03, PMAT-727)
# auto-managed by PMAT — DO NOT EDIT
# A commit must name the work it belongs to: a `Pmat-Ticket: PMAT-NNN` trailer.
# git reads trailers from the LAST paragraph of a message only, so the trailer
# shares that paragraph with Co-Authored-By and any other trailer.
# With docs/roadmaps/roadmap.yaml present this hook applies CB-2113's predicate,
# the one CI runs: every id the trailer names must exist in the staged roadmap
# and must not be completed or cancelled, unless the row was open at the merge-base. Without a roadmap CB-2113 does not
# judge, and a ticket id or issue reference matching the pattern is accepted.
# strict=__STRICT__: 1 = refuse (exit 1), 0 = warn and continue.
# Bypass (emergency, audited by the comply check over the branch): git commit --no-verify
set -u
MSG_FILE="$1"
# PMAT-900001: a closing keyword before #N closes that issue when this commit
# reaches the default branch. Refused whatever the ticket checks below say.
__PMAT_CLOSING_KEYWORD_LINT__
pmat_closing_keyword_commit_msg_lint "$MSG_FILE" || exit 1
# CB-2113 judges non-merge commits only. Pass when the commit being made will
# have two or more parents: git takes the extra ones from MERGE_HEAD, and drops
# any that another parent already contains unless the merge was --no-ff.
merge_head=$(git rev-parse --git-path MERGE_HEAD)
if [ -s "$merge_head" ]; then
    heads=$(cat "$merge_head")
    mode=$(cat "$(git rev-parse --git-path MERGE_MODE)" 2>/dev/null)
    if [ "$mode" = "no-ff" ]; then
        parents=$(git rev-list --no-walk HEAD $heads 2>/dev/null | grep -c .)
    else
        parents=$(git merge-base --independent HEAD $heads 2>/dev/null | grep -c .)
    fi
    [ "$parents" -ge 2 ] && exit 0
fi
PATTERN='__PATTERN__'
STRICT=__STRICT__
ROADMAP=docs/roadmaps/roadmap.yaml
refuse() {
    echo "PMAT commit-msg: $1" >&2
    shift
    for line in "$@"; do echo "  $line" >&2; done
    if [ "$STRICT" = "1" ]; then
        echo "  [hooks] strict is on: commit refused." >&2
        exit 1
    fi
    echo "  (warning only: set [hooks] strict = true, or pmat hooks install --strict, to refuse)" >&2
    exit 0
}
tickets=$(git interpret-trailers --parse < "$MSG_FILE" 2>/dev/null | grep -iE '^Pmat-Ticket:' | sed 's/^[^:]*:[[:space:]]*//' | tr ',' '\n' | sed 's/^[[:space:]]*//;s/[[:space:]]*$//' | grep -v '^$')
base=$(git show ":$ROADMAP" 2>/dev/null)
if [ -z "$base" ] && [ -f "$ROADMAP" ]; then base=$(cat "$ROADMAP"); fi
roadmap="$base"
# PMAT-1594: a ticket that exists only as a roadmap fragment (docs/roadmaps/entries/*.yaml)
# is a roadmap row too. Read the INDEX copy of each, so a staged fragment counts. A fragment
# supersedes its base row, so fragments go FIRST (the status awk keeps the first match). With
# no base roadmap CB-2113 does not judge, so fragments alone do not make one.
if [ -n "$(printf '%s' "$base" | tr -d '[:space:]')" ]; then
    frag_text=$(git ls-files -s -- docs/roadmaps/entries 2>/dev/null | cut -f2- | grep -E '\.ya?ml$' | while IFS= read -r frag; do git show ":$frag" 2>/dev/null; echo; done)
    roadmap="$frag_text"$'\n'"$base"
fi
if [ -z "$(printf '%s' "$roadmap" | tr -d '[:space:]')" ]; then roadmap=""; fi
if [ -z "$tickets" ] && [ -n "$roadmap" ] && ! grep -vE '^[[:space:]]*#' "$MSG_FILE" | grep -qE "$PATTERN"; then
    # Exactly one newly staged fragment: it names the ticket this commit is for.
    new_frags=$(git diff --cached --name-only --diff-filter=A -- docs/roadmaps/entries 2>/dev/null | grep -E '\.ya?ml$')
    if [ -n "$new_frags" ] && [ "$(printf '%s\n' "$new_frags" | wc -l)" -eq 1 ]; then
        frag_id=$(basename "$new_frags"); frag_id=${frag_id%.*}
        if git interpret-trailers --in-place --trailer "Pmat-Ticket: $frag_id" "$MSG_FILE" 2>/dev/null; then tickets=$frag_id; fi
    fi
fi
if [ -z "$roadmap" ]; then
    # No roadmap: CB-2113 does not judge here, and the pattern is this repository's convention.
    [ -n "$tickets" ] && exit 0
    grep -vE '^[[:space:]]*#' "$MSG_FILE" | grep -qE "$PATTERN" && exit 0
    refuse "no Pmat-Ticket trailer and no ticket reference matching '$PATTERN' in the message." \
        "add a trailer:  git commit -m '<subject>' -m 'Pmat-Ticket: PMAT-NNN'"
fi
if [ -z "$tickets" ]; then
    refuse "no Pmat-Ticket trailer in the message's LAST paragraph — git reads trailers from the last paragraph only, and CB-2113 refuses this commit in CI." \
        "put it beside Co-Authored-By, in one paragraph:  git commit -m '<subject>' -m \$'Pmat-Ticket: PMAT-NNN\nCo-Authored-By: Name <email>'"
fi
status_of() {
    printf '%s\n' "$1" | awk -v id="$2" -v q="'" '
        { line = $0; sub(/^[ \t]+/, "", line) }
        line == "- id: " id || line == "- id: " q id q || line == "- id: \"" id "\"" { f = 1; next }
        f && line ~ /^- id: / { exit }
        f && line ~ /^status:/ { sub(/^status:[ \t]*/, "", line); print line; exit }'
}
# CB-2113 (GH-1824): a row completed or cancelled at HEAD may still be named when it was open
# at the merge-base. Read the same view at the merge-base: roadmap.yaml under the entries/
# fragments. No readable base means nothing is open there, so the row is refused.
base_roadmap=""
base_rev=""
for ref in origin/HEAD origin/master origin/main master main; do
    if git rev-parse -q --verify "$ref^{commit}" >/dev/null 2>&1; then
        base_rev=$(git merge-base HEAD "$ref" 2>/dev/null) && [ -n "$base_rev" ] && break
        base_rev=""
    fi
done
if [ -n "$base_rev" ]; then
    base_main=$(git show "$base_rev:$ROADMAP" 2>/dev/null)
    if [ -n "$(printf '%s' "$base_main" | tr -d '[:space:]')" ]; then
        base_frags=$(git ls-tree -r --name-only "$base_rev" -- docs/roadmaps/entries 2>/dev/null | grep -E '\.ya?ml$' | while IFS= read -r frag; do git show "$base_rev:$frag" 2>/dev/null; echo; done)
        base_roadmap="$base_frags"$'\n'"$base_main"
    fi
fi
while IFS= read -r id; do
    [ -n "$id" ] || continue
    status=$(status_of "$roadmap" "$id")
    if [ -z "$status" ]; then
        refuse "Pmat-Ticket $id is not in $ROADMAP — CB-2113 refuses this commit in CI." \
            "name an item the roadmap has (pmat work add files one)"
    fi
    case "$status" in
        completed|cancelled)
            base_status=$(status_of "$base_roadmap" "$id")
            case "$base_status" in
                ""|completed|cancelled)
                    refuse "Pmat-Ticket $id is $status — CB-2113 refuses this in CI unless the row was open at the PR's merge-base." \
                        "name a row that is open, or complete a row that was open at the merge-base in the same PR" ;;
            esac ;;
    esac
done <<< "$tickets"
exit 0
"##;

#[cfg(test)]
mod uninstall_tests {
    //! `hooks install` writes two hooks; uninstall used to remove one.
    use super::HooksCommand;

    fn managed_hook(label: &str) -> String {
        format!(
            "#!/usr/bin/env bash\n# PMAT {label}\n# auto-managed by PMAT — DO NOT EDIT\nexit 0\n"
        )
    }

    #[tokio::test]
    async fn test_uninstall_removes_the_pre_push_hook_install_wrote() {
        let dir = tempfile::tempdir().expect("tempdir");
        let hooks_dir = dir.path().join("hooks");
        std::fs::create_dir_all(&hooks_dir).expect("create hooks dir");
        std::fs::write(hooks_dir.join("pre-commit"), managed_hook("pre-commit"))
            .expect("write pre-commit");
        std::fs::write(hooks_dir.join("pre-push"), managed_hook("pre-push"))
            .expect("write pre-push");

        let cmd = HooksCommand::new(hooks_dir.clone(), dir.path().join("pmat.toml"));
        let result = cmd.uninstall(false).await.expect("uninstall");

        assert!(result.success, "{}", result.message);
        assert!(!hooks_dir.join("pre-commit").exists());
        assert!(
            !hooks_dir.join("pre-push").exists(),
            "uninstall reported \"{}\" but the PMAT pre-push gate is still installed",
            result.message
        );
    }

    #[tokio::test]
    async fn test_uninstall_leaves_a_foreign_pre_push_hook_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let hooks_dir = dir.path().join("hooks");
        std::fs::create_dir_all(&hooks_dir).expect("create hooks dir");
        std::fs::write(hooks_dir.join("pre-commit"), managed_hook("pre-commit"))
            .expect("write pre-commit");
        std::fs::write(hooks_dir.join("pre-push"), "#!/bin/sh\n# mine\nexit 0\n")
            .expect("write pre-push");

        let cmd = HooksCommand::new(hooks_dir.clone(), dir.path().join("pmat.toml"));
        cmd.uninstall(false).await.expect("uninstall");

        assert!(
            hooks_dir.join("pre-push").exists(),
            "a pre-push hook PMAT did not write must survive uninstall"
        );
    }
}
