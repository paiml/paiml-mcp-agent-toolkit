//! Git HEAD recorded in a saved index (GH-2231).

use std::path::Path;

/// Full git HEAD of `project_root`, or empty when it is not a git checkout.
pub(crate) fn git_head_sha(project_root: &Path) -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(project_root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod head_sha_tests {
    use super::*;

    #[test]
    fn head_survives_a_save_and_load_round_trip() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn alpha() -> u32 {\n    1\n}\n",
        )
        .unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .current_dir(dir)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?} failed");
        };
        git(&["init", "-q"]);
        git(&["add", "-A"]);
        git(&["commit", "-qm", "one"]);
        let head = git_head_sha(dir);
        assert!(!head.is_empty(), "a committed repo must report a HEAD");

        let index = crate::services::agent_context::AgentContextIndex::build_with_max_files(dir, 0)
            .unwrap();
        let blob = dir.join(".pmat/context.idx");
        std::fs::create_dir_all(dir.join(".pmat")).unwrap();
        index.save_via_staging(&blob).unwrap();
        let loaded = crate::services::agent_context::AgentContextIndex::load(&blob).unwrap();
        assert_eq!(loaded.manifest().head_sha, head);
    }
}
