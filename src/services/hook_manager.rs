#![cfg_attr(coverage_nightly, coverage(off))]
// Hook manager for workflow integration (Issue #75 Phase 6)
//
// Manages git hooks for commit message validation and quality gates.

use crate::services::hook_files::{
    notes, remove_generated, repository_hooks_dir, unused_by_git, write_hook, HookWrite,
};
use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;

/// Git hook template for commit-msg validation
const COMMIT_MSG_HOOK: &str = r#"#!/bin/bash
# PMAT Workflow Commit Message Hook (Issue #75)
# Validates commit messages reference work items

COMMIT_MSG_FILE=$1
COMMIT_MSG=$(cat "$COMMIT_MSG_FILE")
# PMAT-900001: a closing keyword before #N closes that issue when this commit
# reaches the default branch. Refused whatever the ticket checks below say.
__PMAT_CLOSING_KEYWORD_LINT__
pmat_closing_keyword_commit_msg_lint "$COMMIT_MSG_FILE" || exit 1

# Skip merge commits and revert commits
if echo "$COMMIT_MSG" | grep -qE "^(Merge|Revert)"; then
    exit 0
fi

# Check for work item reference: "Refs #123" or "Refs TICKET-ID"
if ! echo "$COMMIT_MSG" | grep -qE "(Refs #[0-9]+|Refs [A-Za-z0-9_-]+)"; then
    echo "❌ Commit message must reference a work item"
    echo ""
    echo "   Expected format:"
    echo "   - GitHub issue: 'feat: Add feature (Refs #123)'"
    echo "   - YAML ticket: 'feat: Add feature (Refs my-ticket)'"
    echo ""
    echo "   See: pmat work status"
    exit 1
fi

# Extract work item ID
WORK_ITEM=$(echo "$COMMIT_MSG" | grep -oE "(Refs #[0-9]+|Refs [A-Za-z0-9_-]+)" | sed 's/Refs //' | sed 's/#/GH-/')

# Verify work item exists in roadmap
ROADMAP="docs/roadmaps/roadmap.yaml"
if [ -f "$ROADMAP" ]; then
    if ! grep -q "id: $WORK_ITEM" "$ROADMAP"; then
        echo "⚠️  Warning: Work item '$WORK_ITEM' not found in roadmap"
        echo "   Run: pmat work start $WORK_ITEM"
        # Don't block, just warn
    fi
fi

exit 0
"#;

/// [`COMMIT_MSG_HOOK`] with the shared closing-keyword lint spliced in (PMAT-900001).
fn commit_msg_hook() -> String {
    COMMIT_MSG_HOOK.replace(
        crate::services::closing_keywords::LINT_PLACEHOLDER,
        crate::services::closing_keywords::LINT_SH,
    )
}

/// Install commit-msg hook in git repository. Fails when the user has their own: it is kept.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn install_commit_msg_hook(project_path: &PathBuf) -> Result<()> {
    let hooks_dir =
        repository_hooks_dir(project_path).context("Not the root of a git repository")?;
    fs::create_dir_all(&hooks_dir).context("Failed to create the hooks directory")?;

    let hook_path = hooks_dir.join("commit-msg");

    // The strict CB-2113 hook (`comply enforce`, `hooks install --strict`) asks
    // for more than this one does: `work init` must not replace it.
    let existing = fs::read_to_string(&hook_path).unwrap_or_default();
    if existing.contains("auto-managed by PMAT") && existing.contains("\nSTRICT=1\n") {
        return Ok(());
    }
    // Ours from an older pmat is rewritten in place, so it gains the current lint.
    let outcome = write_hook(&hook_path, &commit_msg_hook(), false)?;
    if outcome == HookWrite::Kept {
        anyhow::bail!("your own commit-msg hook is in place and was kept");
    }
    for note in notes(&[("commit-msg", outcome)])
        .into_iter()
        .chain(unused_by_git(project_path))
    {
        println!("   {note}");
    }
    Ok(())
}

/// Uninstall commit-msg hook
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn uninstall_commit_msg_hook(project_path: &PathBuf) -> Result<()> {
    let hook_path = project_path.join(".git/hooks/commit-msg");

    if !hook_path.exists() {
        return Ok(());
    }

    let content = fs::read_to_string(&hook_path)?;
    if !content.contains("PMAT Workflow Commit Message Hook") {
        anyhow::bail!("commit-msg hook is not a PMAT hook, refusing to uninstall");
    }

    if let Some(copy) = remove_generated(&hook_path, vec![commit_msg_hook()])? {
        println!("   The previous hook was saved as {}", copy.display());
    }

    // Restore the backup that pmat 3.75.0 and older made
    let backup_path = project_path.join(".git/hooks/commit-msg.backup");
    if backup_path.exists() {
        fs::rename(&backup_path, &hook_path).context("Failed to restore backup hook")?;
        println!("   ✅ Restored backup hook");
    }

    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn create_test_repo() -> TempDir {
        let temp = TempDir::new().unwrap();
        let git_dir = temp.path().join(".git/hooks");
        fs::create_dir_all(&git_dir).unwrap();
        temp
    }

    #[test]
    fn test_install_commit_msg_hook() {
        let temp = create_test_repo();
        let result = install_commit_msg_hook(&temp.path().to_path_buf());
        assert!(result.is_ok());

        let hook_path = temp.path().join(".git/hooks/commit-msg");
        assert!(hook_path.exists());

        let content = fs::read_to_string(&hook_path).unwrap();
        assert!(content.contains("PMAT Workflow Commit Message Hook"));
    }

    #[test]
    fn test_install_twice_idempotent() {
        let temp = create_test_repo();
        let path = temp.path().to_path_buf();

        install_commit_msg_hook(&path).unwrap();
        install_commit_msg_hook(&path).unwrap(); // Should not error

        let hook_path = temp.path().join(".git/hooks/commit-msg");
        assert!(hook_path.exists());
    }

    #[test]
    fn test_uninstall_commit_msg_hook() {
        let temp = create_test_repo();
        let path = temp.path().to_path_buf();

        install_commit_msg_hook(&path).unwrap();
        uninstall_commit_msg_hook(&path).unwrap();

        let hook_path = temp.path().join(".git/hooks/commit-msg");
        assert!(!hook_path.exists());
    }

    #[test]
    fn the_users_own_hook_is_kept() {
        let temp = create_test_repo();
        let hook_path = temp.path().join(".git/hooks/commit-msg");
        let own = "#!/bin/bash\necho 'existing hook'\n";
        fs::write(&hook_path, own).expect("own hook");

        let refusal = install_commit_msg_hook(&temp.path().to_path_buf())
            .expect_err("pmat's hook was not installed, and work init must say so");

        assert!(refusal.to_string().contains("was kept"), "{refusal}");
        assert_eq!(fs::read_to_string(&hook_path).expect("read"), own);
    }
}
