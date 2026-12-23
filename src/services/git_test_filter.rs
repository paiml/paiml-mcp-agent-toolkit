#![cfg_attr(coverage_nightly, coverage(off))]
// Git-aware test filtering for targeted quality gates
//
// Implements smart test selection based on git diff to avoid running
// all 5000+ tests when only a few files changed.

use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// Extract test module paths from the Rust files with uncommitted changes
///
/// Converts file paths like "src/services/progress.rs"
/// into test filter patterns like "services::progress"
pub fn extract_test_modules_from_changed_files(project_root: &Path) -> Result<Vec<String>> {
    Ok(changed_modules(project_root, "HEAD")?.modules)
}

/// The changed Rust code, as `cargo test` needs to know it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ChangedModules {
    /// The module paths. An empty one stands for a whole crate.
    pub(crate) modules: Vec<String>,
    /// Some are in a member of the workspace, which a plain `cargo test` leaves out.
    pub(crate) in_member: bool,
}

/// The modules that differ from the commit `base`, committed or not, with the new files.
pub(crate) fn changed_modules(project_root: &Path, base: &str) -> Result<ChangedModules> {
    let changed = ["diff", "--name-only", "--relative", "--diff-filter=d", base];
    let mut files = git_lines(project_root, &changed)?;
    let new = ["ls-files", "--others", "--exclude-standard"];
    files.extend(git_lines(project_root, &new)?);
    files.retain(|file| module_of(file).is_some());
    let modules: BTreeSet<String> = files.iter().filter_map(|file| module_of(file)).collect();
    Ok(ChangedModules {
        modules: modules.into_iter().collect(),
        in_member: files.iter().any(|file| !file.starts_with("src/")),
    })
}

/// Whether the project has the commit; a rebase or a shallow clone can have lost it.
pub(crate) fn has_commit(project_root: &Path, commit: &str) -> bool {
    !commit.is_empty()
        && git_lines(
            project_root,
            &["cat-file", "-e", &format!("{commit}^{{commit}}")],
        )
        .is_ok()
}

/// The module path of a source file of any package: "src/a/b.rs" and "crates/x/src/a/b.rs"
/// are both "a::b". Only paths under "server/src/" counted here, so no project ran a test.
fn module_of(file: &str) -> Option<String> {
    if ["tests/", "examples/", "benches/"]
        .iter()
        .any(|dir| file.starts_with(dir))
    {
        return None;
    }
    let path = file.strip_suffix(".rs")?;
    let in_member = || path.split_once("/src/").map(|(_, module)| module);
    let module = path.strip_prefix("src/").or_else(in_member)?;
    let module = module.strip_suffix("/mod").unwrap_or(module);
    if matches!(module, "lib" | "main") || module.starts_with("bin/") {
        return Some(String::new());
    }
    Some(module.replace('/', "::"))
}

/// What a git command prints. That git failed was "No Rust files changed".
fn git_lines(project_root: &Path, args: &[&str]) -> Result<Vec<String>> {
    let output = Command::new("git")
        .args(args)
        .current_dir(project_root)
        .output()
        .context("cannot run git")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr.lines().next().unwrap_or_default();
        anyhow::bail!("cannot find the changed files: {reason}");
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.lines().map(String::from).collect())
}

/// Build cargo test command with module filters
///
/// Returns None if no modules to test (no Rust files changed)
pub fn build_test_command(modules: &[String]) -> Option<Vec<String>> {
    if modules.is_empty() {
        return None;
    }

    let mut args = vec!["test".to_string(), "--lib".to_string()];

    // cargo takes one filter itself; the test program takes any number after "--".
    // An empty name is a whole crate, so there is nothing to filter.
    if modules.iter().all(|module| !module.is_empty()) {
        args.push("--".to_string());
        args.extend(modules.iter().cloned());
    }

    Some(args)
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_of_a_file() {
        for (file, module) in [
            ("src/services/progress.rs", Some("services::progress")),
            ("src/services/mod.rs", Some("services")),
            ("server/src/models/roadmap.rs", Some("models::roadmap")),
            ("crates/a/src/b/c.rs", Some("b::c")),
            ("src/lib.rs", Some("")),
            ("crates/a/src/main.rs", Some("")),
            ("src/bin/tool.rs", Some("")),
            ("README.md", None),
            ("build.rs", None),
            ("tests/fixtures/a/src/lib.rs", None),
        ] {
            assert_eq!(module_of(file).as_deref(), module, "{file}");
        }
    }

    fn git(root: &Path, args: &[&str]) {
        let mut git = crate::services::git_snapshot::git_command(root);
        // The developer may sign every commit, or have hooks for every repository.
        for setting in [
            "user.name=t",
            "user.email=t@example.com",
            "commit.gpgsign=false",
            "core.hooksPath=.git/hooks",
        ] {
            git.args(["-c", setting]);
        }
        let done = git.args(args).output();
        assert!(done.expect("git runs").status.success(), "git {args:?}");
    }

    /// Every project had "No Rust files changed", so `work complete` never ran a test.
    #[test]
    fn test_changed_modules_since_a_commit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let write = |file: &str, text: &str| {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, text).expect(file);
        };
        let changed = |base: &str| changed_modules(root, base).expect("changed");
        let modules = |modules: &[&str], in_member| ChangedModules {
            modules: modules.iter().map(|module| module.to_string()).collect(),
            in_member,
        };
        git(root, &["init", "-q", "--template="]);
        write("src/a.rs", "");
        write("src/old.rs", "");
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "one"]);
        assert_eq!(changed("HEAD"), modules(&[], false));

        write("src/a.rs", "// changed\n");
        std::fs::remove_file(root.join("src/old.rs")).expect("old.rs");
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "two"]);
        write("src/b/new.rs", "");
        assert_eq!(changed("HEAD"), modules(&["b::new"], false));
        assert_eq!(changed("HEAD~1"), modules(&["a", "b::new"], false));
        write("crates/x/src/lib.rs", "");
        assert_eq!(changed("HEAD"), modules(&["", "b::new"], true));

        assert!(has_commit(root, "HEAD~1"));
        assert!(!has_commit(root, "HEAD~2"));
        assert!(!has_commit(root, ""));
        assert!(changed_modules(root, "HEAD~2").is_err());
    }

    #[test]
    fn test_build_test_command() {
        let command = |modules: &[&str]| {
            let modules: Vec<_> = modules.iter().map(|module| module.to_string()).collect();
            build_test_command(&modules).map(|args| args.join(" "))
        };
        assert_eq!(command(&[]), None);
        assert_eq!(command(&["a"]).as_deref(), Some("test --lib -- a"));
        assert_eq!(
            command(&["a", "b::c"]).as_deref(),
            Some("test --lib -- a b::c")
        );
        assert_eq!(command(&["", "b::c"]).as_deref(), Some("test --lib"));
    }
}
