//! Provenance of a saved index: the commit it was built at, and whether the
//! project has moved on since (GH-2231).

use super::types::IndexManifest;
use chrono::{DateTime, Utc};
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

fn short_sha(sha: &str) -> String {
    sha.chars().take(7).collect()
}

fn human_age(secs: i64) -> String {
    let secs = secs.max(0);
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86_399 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86_400),
    }
}

impl IndexManifest {
    /// HEAD of the project this manifest describes ("" when unknown).
    pub fn current_head(&self) -> String {
        git_head_sha(Path::new(&self.project_root))
    }

    /// True only when both commits are known and they differ.
    pub fn is_stale_at(&self, current_head: &str) -> bool {
        !self.head_sha.is_empty() && !current_head.is_empty() && self.head_sha != current_head
    }

    /// The `index` object carried by JSON responses.
    pub fn provenance_json(&self, current_head: &str) -> serde_json::Value {
        serde_json::json!({
            "built_at": self.built_at,
            "head_sha": self.head_sha,
            "current_head": current_head,
            "stale": self.is_stale_at(current_head),
        })
    }

    /// `built <age> ago at <sha7>`, plus `(HEAD is now <sha7>)` when stale.
    pub fn provenance_text(&self, current_head: &str, now: DateTime<Utc>) -> String {
        let when = match DateTime::parse_from_rfc3339(&self.built_at) {
            Ok(built) => {
                let age = now.signed_duration_since(built.with_timezone(&Utc));
                format!("{} ago", human_age(age.num_seconds()))
            }
            Err(_) => "at an unknown time".to_string(),
        };
        let commit = if self.head_sha.is_empty() {
            "an unknown commit".to_string()
        } else {
            short_sha(&self.head_sha)
        };
        let mut line = format!("built {when} at {commit}");
        if self.is_stale_at(current_head) {
            line.push_str(&format!(" (HEAD is now {})", short_sha(current_head)));
        }
        line
    }
}

#[cfg(test)]
mod provenance_tests {
    use super::*;
    use crate::services::agent_context::IndexManifest;

    const BUILT: &str = "2026-12-10T12:00:00+00:00";
    const OLD: &str = "aaaaaaaa1111111111111111111111111111aaaa";
    const NEW: &str = "bbbbbbbb2222222222222222222222222222bbbb";

    fn manifest(head_sha: &str) -> IndexManifest {
        IndexManifest {
            version: "1.4.0".to_string(),
            built_at: BUILT.to_string(),
            project_root: "/nonexistent".to_string(),
            head_sha: head_sha.to_string(),
            function_count: 1,
            file_count: 1,
            languages: vec![],
            avg_tdg_score: 100.0,
            tdg_scale: String::new(),
            file_checksums: Default::default(),
            last_incremental_changes: 0,
            run_counter: 0,
        }
    }

    fn at(hours: i64) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(BUILT)
            .unwrap()
            .with_timezone(&Utc)
            + chrono::Duration::hours(hours)
    }

    #[test]
    fn text_names_age_and_short_commit() {
        let line = manifest(OLD).provenance_text(OLD, at(3));
        assert_eq!(line, "built 3h ago at aaaaaaa");
    }

    #[test]
    fn text_flags_a_head_that_moved_on() {
        let line = manifest(OLD).provenance_text(NEW, at(0));
        assert_eq!(line, "built 0s ago at aaaaaaa (HEAD is now bbbbbbb)");
    }

    #[test]
    fn unknown_commit_is_not_called_stale() {
        let line = manifest("").provenance_text(NEW, at(0));
        assert_eq!(line, "built 0s ago at an unknown commit");
        assert!(!manifest("").is_stale_at(NEW));
        assert!(!manifest(OLD).is_stale_at(""));
    }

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

    #[test]
    fn future_build_time_reads_as_zero_age() {
        let line = manifest(OLD).provenance_text(OLD, at(-5));
        assert_eq!(line, "built 0s ago at aaaaaaa");
    }
}
