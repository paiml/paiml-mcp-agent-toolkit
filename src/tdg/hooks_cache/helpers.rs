#![cfg_attr(coverage_nightly, coverage(off))]
//! Private helper methods for the Hooks Cache Manager.
//!
//! Contains file hashing, git tree hash retrieval, config hashing,
//! metrics persistence, and cache size calculation.

use anyhow::{Context, Result};
use std::fs;
use std::process::Command;
use std::time::SystemTime;

use super::types::HooksCacheMetrics;
use super::HooksCacheManager;

/// `git diff` marks a submodule with changes that are not committed, and does not show them.
fn has_dirty_submodule(diff: &[u8]) -> bool {
    diff.split(|byte| *byte == b'\n')
        .any(|line| line.starts_with(b"+Subproject commit ") && line.ends_with(b"-dirty"))
}

impl HooksCacheManager {
    /// Hash a list of files for Level 1/2 caching
    pub(super) fn hash_files(&self, files: &[std::path::PathBuf]) -> Result<String> {
        let mut hasher = blake3::Hasher::new();

        for file in files {
            let path = if file.is_absolute() {
                file.clone()
            } else {
                self.project_path.join(file)
            };

            if path.exists() {
                let content = fs::read(&path)?;
                hasher.update(&content);
                // Also hash the path for uniqueness
                hasher.update(file.to_string_lossy().as_bytes());
            }
        }

        Ok(hasher.finalize().to_hex().to_string())
    }

    /// Hash of what the checks read: the last commit, the tree of the index, and the files of the
    /// working tree that differ from it.
    pub(super) fn get_tree_hash(&self) -> Result<String> {
        let mut hasher = blake3::Hasher::new();
        // The hook compares the index with the last commit: after `git reset --soft` the same
        // index has other staged files.
        let head = self.git_stdout(&["rev-parse", "--verify", "--quiet", "HEAD"]);
        hasher.update(head.unwrap_or_default().as_bytes());
        hasher.update(self.index_tree()?.as_bytes());

        // The hook opens the files of the working tree, not the staged versions. The debt check
        // and `cargo fmt` also read files that are neither added nor ignored.
        let edits = self.outside_pmat(&[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--binary",
            "--submodule=short",
            "--ignore-submodules=none",
        ])?;
        let new = self.outside_pmat(&["ls-files", "-z", "--others", "--exclude-standard"])?;
        hasher.update(&edits).update(&new);
        let mut comparable = !has_dirty_submodule(&edits);
        for name in new.split(|byte| *byte == 0).filter(|name| !name.is_empty()) {
            let path = self.project_path.join(&*String::from_utf8_lossy(name));
            comparable &= fs::File::open(path).is_ok_and(|f| hasher.update_reader(f).is_ok());
        }
        // git names a repository inside this one, but not what changes in it. The time makes
        // this hash a new one in every run, so no stored result counts.
        if !comparable {
            hasher.update(format!("{:?}", SystemTime::now()).as_bytes());
        }
        Ok(hasher.finalize().to_hex().to_string())
    }

    /// The output of a git command for all files but those in `.pmat`: the checks write there
    /// while they run. The settings and the baseline in it count in `get_config_hash`.
    fn outside_pmat(&self, args: &[&str]) -> Result<Vec<u8>> {
        self.git_bytes(&[args, &["--", ".", ":(exclude).pmat"]].concat())
    }

    /// The state of everything that decides the result of a run
    pub(crate) fn content_key(&self) -> Option<String> {
        let config = self.get_config_hash().ok()?;
        Some(format!("{} {config}", self.get_tree_hash().ok()?))
    }

    /// The output of a git command in the project
    fn git_bytes(&self, args: &[&str]) -> Result<Vec<u8>> {
        let output = Command::new("git")
            .args(args)
            .current_dir(&self.project_path)
            .output()
            .context("Failed to start git")?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("git {} failed: {}", args[0], error.trim());
        }
        Ok(output.stdout)
    }

    /// The tree of the index.
    ///
    /// This used to be `git rev-parse HEAD^{tree}` — the tree of the *last
    /// commit*. A pre-commit run keyed that way is invariant to exactly the
    /// change it is gating: staging a new FIXME and re-running produced the same
    /// key, so the hook reported "All quality gates passed (cached)" without
    /// looking at the staged code. `git write-tree` hashes the index — the
    /// content a commit would actually contain — which is what must key the
    /// cache. (It writes the tree objects into the object store, the same
    /// harmless side effect `git commit` has.)
    fn index_tree(&self) -> Result<String> {
        if let Some(index_tree) = self.git_stdout(&["write-tree"]) {
            return Ok(index_tree);
        }

        // No usable index (unmerged state, bare repo): fall back to the last
        // commit's tree so whole-tree/CI style runs still get a key.
        let output = Command::new("git")
            .args(["rev-parse", "HEAD^{tree}"])
            .current_dir(&self.project_path)
            .output()
            .context("Failed to get git tree hash")?;

        if !output.status.success() {
            anyhow::bail!(
                "git rev-parse failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// Run a git command in the project, returning trimmed stdout on success
    fn git_stdout(&self, args: &[&str]) -> Option<String> {
        let output = Command::new("git")
            .args(args)
            .current_dir(&self.project_path)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if stdout.is_empty() {
            None
        } else {
            Some(stdout)
        }
    }

    /// Get hash of config files
    pub(super) fn get_config_hash(&self) -> Result<String> {
        let mut hasher = blake3::Hasher::new();

        // git may ignore these, so the hash of the files does not contain them
        let baseline = self.baseline.as_deref().unwrap_or_default();
        for name in [".pmat/tdg-rules.toml", "pmat.toml", baseline] {
            let path = self.project_path.join(name);
            if path.is_file() {
                hasher.update(&fs::read(&path)?);
            }
        }
        hasher.update(self.run_key.as_bytes());

        Ok(hasher.finalize().to_hex().to_string())
    }

    /// Save metrics to file
    pub(super) fn save_metrics(&self, metrics: &HooksCacheMetrics) -> Result<()> {
        let metrics_path = self.cache_dir.join("metrics.json");
        let content = serde_json::to_string_pretty(metrics)?;
        fs::write(metrics_path, content)?;
        Ok(())
    }

    /// Calculate total cache size
    pub(super) fn calculate_cache_size(&self) -> Result<u64> {
        let mut size = 0u64;
        if self.cache_dir.exists() {
            for entry in walkdir::WalkDir::new(&self.cache_dir)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if entry.file_type().is_file() {
                    size += entry.metadata().map(|m| m.len()).unwrap_or(0);
                }
            }
        }
        Ok(size)
    }
}

#[cfg(test)]
mod tree_hash_tests {
    use super::HooksCacheManager;
    use std::process::Command;

    fn git(dir: &std::path::Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap_or_else(|e| panic!("git {args:?} failed to spawn: {e}"));
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn repo_with_one_commit() -> tempfile::TempDir {
        let temp = tempfile::TempDir::new().unwrap();
        git(temp.path(), &["init", "-q", "--template="]);
        git(temp.path(), &["config", "commit.gpgsign", "false"]);
        git(temp.path(), &["config", "core.hooksPath", ".git/hooks"]);
        git(temp.path(), &["config", "user.email", "test@test.com"]);
        git(temp.path(), &["config", "user.name", "Test User"]);
        std::fs::write(temp.path().join("lib.rs"), "pub fn ok() {}\n").unwrap();
        git(temp.path(), &["add", "-A"]);
        git(temp.path(), &["commit", "-m", "initial"]);
        temp
    }

    #[test]
    fn test_tree_hash_follows_the_staged_index_not_the_last_commit() {
        // Regression: keyed on HEAD^{tree}, a pre-commit run was invariant to
        // the very change it was gating — stage a FIXME, get a cached pass.
        let temp = repo_with_one_commit();
        let manager = HooksCacheManager::new(temp.path());

        let before = manager.get_tree_hash().unwrap();

        std::fs::write(
            temp.path().join("lib.rs"),
            "pub fn ok() {}\n// FIXME: broken\n",
        )
        .unwrap();
        git(temp.path(), &["add", "-A"]);

        let after = manager.get_tree_hash().unwrap();
        assert_ne!(
            before, after,
            "staged content must change the hooks cache key"
        );
        assert_eq!(after, manager.get_tree_hash().expect("same state"));
        git(temp.path(), &["reset", "-q", "--hard"]);
        assert_eq!(before, manager.get_tree_hash().expect("old state"));
    }
}
