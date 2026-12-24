//! Spec Management CLI Handlers (master-plan-pmat-work-system.md)
//!
//! Implements S-001 through S-010 acceptance criteria for specification management.

#![cfg_attr(coverage_nightly, coverage(off))]

use crate::cli::commands::SpecOutputFormat;
use crate::services::spec_parser::{ParsedSpec, SpecParser};
use std::fs;
use std::path::Path;

// Command handlers: handle_spec_score, handle_spec_comply, handle_spec_create, handle_spec_list
include!("spec_handlers_commands.rs");

// Scoring and formatting: calculate_spec_score, format_spec_score_*
include!("spec_handlers_scoring.rs");

// Sync and drift: handle_spec_sync, handle_spec_drift
include!("spec_handlers_sync.rs");

include!("spec_handlers_review.rs");

// Tests split for file health compliance (CB-040). Re-enabled after fixing
// the nested `mod tests` issue per spec §4.5 R1 (revive broken-tests gate).
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
mod sync_pure_tests {
    //! Covers pure helpers from spec_handlers_sync.rs (298 lines, 0 tests
    //! reachable in the default build). Skips fn that hit the filesystem
    //! (sync_spec_to_roadmap, collect_drift_orphans, handle_spec_sync,
    //! handle_spec_drift) — those need the parent's broken-tests rig.
    use super::*;
    use crate::models::roadmap::RoadmapItem;
    use std::path::PathBuf;

    fn drift(path: &str, has_ticket: bool, ticket_id: Option<&str>, linked: bool) -> DriftInfo {
        DriftInfo {
            path: PathBuf::from(path),
            title: format!("{path}-title"),
            has_ticket,
            ticket_id: ticket_id.map(String::from),
            linked_in_roadmap: linked,
        }
    }

    // ── handle_spec_sync ──

    /// "Applied changes:" listed specs that were never written, and the roadmap was saved again.
    #[tokio::test]
    async fn test_a_spec_that_is_not_written_is_not_a_change() {
        use crate::cli::commands::SpecSyncDirection;
        let dir = tempfile::tempdir().expect("tempdir");
        let (specs, roadmap) = (dir.path().join("specs"), dir.path().join("roadmap.yaml"));
        std::fs::create_dir(&specs).expect("specs");
        let spec = specs.join("a.md");
        std::fs::write(&spec, "# A spec without a ticket\n").expect("a.md");
        let before = format!(
            "# mine\nroadmap_version: '1.0'\ngithub_enabled: false\nroadmap:\n- id: GH-1\n  title: One\n  status: planned\n  spec: {}\n",
            spec.display()
        );
        std::fs::write(&roadmap, &before).expect("roadmap.yaml");

        let sync = |dry_run, direction| handle_spec_sync(&specs, &roadmap, dry_run, direction);
        let refused = sync(false, SpecSyncDirection::RoadmapToSpec).await;
        let code = crate::cli_exit::code_for(&refused.expect_err("nothing can be written"));
        assert_eq!(code, crate::cli_exit::ExitCode::MisuseError);
        let listed = sync(true, SpecSyncDirection::RoadmapToSpec).await;
        listed.expect("a dry run lists the spec");
        sync(false, SpecSyncDirection::Both).await.expect("synced");
        let after = std::fs::read_to_string(&roadmap).expect("roadmap.yaml");
        assert_eq!(after, before, "nothing changed, so nothing is written");
    }

    /// A spec with a ticket that the roadmap does not have was skipped, and "in sync" followed.
    #[test]
    fn a_ticket_that_is_not_in_the_roadmap_is_not_in_sync() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = dir.path().join("spec.md");
        std::fs::write(&spec, "**Ticket**: GH-77\n").expect("spec");
        let ticket = regex::Regex::new(r"(?m)^\*?\*?Ticket\*?\*?:\s*(\S+)").expect("regex");
        let sync = |id: &str| {
            let mut roadmap = crate::models::roadmap::Roadmap::default();
            roadmap
                .roadmap
                .push(RoadmapItem::new(id.into(), "x".into()));
            let (specs, mut updates) = ([spec.clone()], Vec::new());
            let unknown = sync_spec_to_roadmap(&specs, &ticket, &mut roadmap, true, &mut updates);
            sync_notes(&[], &unknown.expect("sync"), updates.is_empty()).join("\n")
        };
        let notes = sync("GH-1");
        assert!(
            notes.contains("GH-77") && !notes.contains("in sync"),
            "{notes}"
        );
        assert_eq!(sync("GH-77"), "", "the change is what there is to say");
        assert!(sync_notes(&[], &[], true).join("").contains("in sync"));
    }

    // ── update_roadmap_item ──

    #[test]
    fn test_update_roadmap_item_no_match_no_changes() {
        let mut items = vec![RoadmapItem::new("OTHER-1".into(), "x".into())];
        let mut updates = Vec::new();
        let found = update_roadmap_item(
            &mut items,
            "PMAT-1",
            Path::new("docs/foo.md"),
            false,
            &mut updates,
        );
        assert!(!found);
        assert!(updates.is_empty());
        assert!(items[0].spec.is_none());
    }

    #[test]
    fn test_update_roadmap_item_case_insensitive_match() {
        let mut items = vec![RoadmapItem::new("PMAT-100".into(), "x".into())];
        let mut updates = Vec::new();
        // Lowercase "pmat-100" should still match "PMAT-100".
        update_roadmap_item(
            &mut items,
            "pmat-100",
            Path::new("docs/spec.md"),
            false,
            &mut updates,
        );
        assert_eq!(updates.len(), 1);
        assert_eq!(items[0].spec, Some(PathBuf::from("docs/spec.md")));
    }

    #[test]
    fn test_update_roadmap_item_dry_run_records_but_no_mutation() {
        let mut items = vec![RoadmapItem::new("PMAT-1".into(), "x".into())];
        let mut updates = Vec::new();
        update_roadmap_item(
            &mut items,
            "PMAT-1",
            Path::new("docs/spec.md"),
            true, // dry_run
            &mut updates,
        );
        assert_eq!(updates.len(), 1);
        // dry_run → no mutation.
        assert!(items[0].spec.is_none());
    }

    #[test]
    fn test_update_roadmap_item_already_correct_no_update() {
        let mut items = vec![RoadmapItem::new("PMAT-1".into(), "x".into())];
        items[0].spec = Some(PathBuf::from("docs/spec.md"));
        let mut updates = Vec::new();
        update_roadmap_item(
            &mut items,
            "PMAT-1",
            Path::new("docs/spec.md"),
            false,
            &mut updates,
        );
        // No change needed — no update emitted.
        assert!(updates.is_empty());
    }

    // ── print_drift_* ──

    #[test]
    fn test_print_drift_text_empty_emits_pass_message() {
        // Smoke: no panic on empty input, writes to stdout.
        print_drift_text(&[]);
    }

    #[test]
    fn test_print_drift_text_with_orphans() {
        let orphans = vec![
            drift("docs/a.md", true, Some("PMAT-1"), false),
            drift("docs/b.md", false, None, false),
        ];
        print_drift_text(&orphans);
    }

    #[test]
    fn test_print_drift_markdown_empty() {
        print_drift_markdown(&[]);
    }

    #[test]
    fn test_print_drift_markdown_with_orphans_emits_table() {
        let orphans = vec![drift("docs/a.md", true, Some("PMAT-1"), true)];
        print_drift_markdown(&orphans);
    }

    #[test]
    fn test_print_drift_json_returns_ok() {
        let orphans = vec![drift("docs/a.md", false, None, false)];
        // Parsable JSON output, no panic.
        print_drift_json(&orphans).unwrap();
    }

    #[test]
    fn test_print_drift_json_empty() {
        print_drift_json(&[]).unwrap();
    }

    #[test]
    fn test_print_drift_report_dispatcher_arms() {
        let orphans = vec![drift("docs/a.md", true, Some("X"), true)];
        print_drift_report(&orphans, SpecOutputFormat::Text).unwrap();
        print_drift_report(&orphans, SpecOutputFormat::Json).unwrap();
        print_drift_report(&orphans, SpecOutputFormat::Markdown).unwrap();
    }
}
