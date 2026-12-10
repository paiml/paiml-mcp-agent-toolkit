// MCP query response: index provenance envelope (GH-2231).
// Included from agent_context_tools.rs.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod index_envelope_mcp_tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .status()
            .expect("git must be installed for this test");
        assert!(status.success(), "git {args:?} failed");
    }

    fn commit_body(dir: &Path, body: &str) {
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            format!("pub fn alpha() -> u32 {{\n    {body}\n}}\n"),
        )
        .unwrap();
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-qm", body]);
    }

    fn head_of(dir: &Path) -> String {
        let out = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(dir)
            .output()
            .expect("git rev-parse must run");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    #[test]
    fn envelope_flags_stale_after_head_moves_past_the_build_commit() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "-q"]);
        commit_body(dir, "1");
        let built_at_head = head_of(dir);
        let index = AgentContextIndex::build_with_max_files(dir, 0).unwrap();
        commit_body(dir, "2");

        let v = build_query_response(&[], QueryOutputFormat::Compact, 0, index.manifest());
        let env = &v["index"];
        assert_eq!(env["head_sha"], built_at_head.as_str());
        assert_eq!(env["current_head"], head_of(dir).as_str());
        assert_eq!(env["stale"], true);
        assert!(env["built_at"].as_str().is_some_and(|s| !s.is_empty()));
    }

    #[test]
    fn envelope_is_not_stale_at_the_build_commit() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path();
        git(dir, &["init", "-q"]);
        commit_body(dir, "1");
        let index = AgentContextIndex::build_with_max_files(dir, 0).unwrap();

        let v = build_query_response(&[], QueryOutputFormat::FilesOnly, 0, index.manifest());
        let env = &v["index"];
        assert_eq!(env["head_sha"], head_of(dir).as_str());
        assert_eq!(env["stale"], false);
    }
}
