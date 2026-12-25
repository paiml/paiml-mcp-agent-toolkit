// Tests for roadmap_service: unit tests, property-based tests, and edge cases.
// Included by roadmap_service.rs - shares parent module scope.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::roadmap::ItemStatus;
    use tempfile::TempDir;

    fn setup_temp_service() -> (TempDir, RoadmapService) {
        let temp_dir = TempDir::new().unwrap();
        let roadmap_path = temp_dir.path().join("roadmap.yaml");
        let service = RoadmapService::new(&roadmap_path);
        (temp_dir, service)
    }

    #[test]
    fn test_load_nonexistent_returns_empty() {
        let (_temp, service) = setup_temp_service();
        let roadmap = service.load().unwrap();
        assert!(roadmap.roadmap.is_empty());
    }

    #[test]
    fn test_save_and_load() {
        let (_temp, service) = setup_temp_service();

        let mut roadmap = Roadmap::new(Some("paiml/pmat".to_string()));
        let item = RoadmapItem::from_github_issue(42, "Test issue".to_string());
        roadmap.upsert_item(item);

        service.save(&roadmap).unwrap();
        assert!(service.exists());

        let loaded = service.load().unwrap();
        assert_eq!(loaded.roadmap.len(), 1);
        assert_eq!(loaded.roadmap[0].id, "GH-42");
        assert_eq!(loaded.github_repo, Some("paiml/pmat".to_string()));
    }

    #[test]
    fn test_initialize() {
        let (_temp, service) = setup_temp_service();

        service.initialize(Some("paiml/pmat".to_string())).unwrap();
        assert!(service.exists());

        let roadmap = service.load().unwrap();
        assert_eq!(roadmap.github_repo, Some("paiml/pmat".to_string()));
        assert!(roadmap.github_enabled);
        assert!(roadmap.roadmap.is_empty());
    }

    #[test]
    fn test_yaml_format() {
        let (_temp, service) = setup_temp_service();

        let mut roadmap = Roadmap::new(Some("paiml/pmat".to_string()));
        let item = RoadmapItem::from_github_issue(42, "Test issue".to_string());
        roadmap.upsert_item(item);

        service.save(&roadmap).unwrap();

        // Verify YAML format is human-readable
        let contents = fs::read_to_string(service.path()).unwrap();
        assert!(contents.contains("roadmap_version:"));
        assert!(contents.contains("github_enabled:"));
        assert!(contents.contains("github_repo:"));
        assert!(contents.contains("- id: GH-42"));
        assert!(contents.contains("title: Test issue"));
    }

    // Property-based tests using proptest
    mod property_tests {
        use super::*;
        use crate::models::roadmap::{ItemStatus, Priority};
        use proptest::prelude::*;

        // Custom strategy for ItemStatus (proptest doesn't auto-derive for our enums)
        fn arb_item_status() -> impl Strategy<Value = ItemStatus> {
            prop_oneof![
                Just(ItemStatus::Planned),
                Just(ItemStatus::InProgress),
                Just(ItemStatus::Blocked),
                Just(ItemStatus::Review),
                Just(ItemStatus::Completed),
                Just(ItemStatus::Cancelled),
            ]
        }

        // Custom strategy for Priority
        fn arb_priority() -> impl Strategy<Value = Priority> {
            prop_oneof![
                Just(Priority::Low),
                Just(Priority::Medium),
                Just(Priority::High),
                Just(Priority::Critical),
            ]
        }

        // Generate arbitrary roadmap items for testing
        fn arb_roadmap_item() -> impl Strategy<Value = RoadmapItem> {
            (
                "[A-Z]{2,4}-[0-9]{1,4}",          // id
                proptest::option::of(1u64..1000), // github_issue
                any::<String>(),                  // title (any valid string)
                arb_item_status(),                // status
                arb_priority(),                   // priority
            )
                .prop_map(|(id, github_issue, title, status, priority)| {
                    let mut item = RoadmapItem::new(id, title);
                    item.github_issue = github_issue;
                    item.status = status;
                    item.priority = priority;
                    item
                })
        }
    }

    // Edge case tests
    mod edge_cases {
        use super::*;

        #[test]
        fn test_malformed_yaml_recovery() {
            let temp_dir = TempDir::new().unwrap();
            let roadmap_path = temp_dir.path().join("roadmap.yaml");
            let service = RoadmapService::new(&roadmap_path);

            // Write malformed YAML
            let malformed = "roadmap_version: '1.0'\ninvalid: yaml: structure:";
            fs::write(&roadmap_path, malformed).unwrap();

            // Load should fail gracefully with enhanced error message
            let result = service.load();
            assert!(result.is_err());
            let error_msg = result.unwrap_err().to_string();
            assert!(error_msg.contains("Failed to parse roadmap YAML"));
            // Enhanced error should include troubleshooting steps
            assert!(error_msg.contains("Troubleshooting steps"));
        }

        #[test]
        fn test_invalid_item_type_error() {
            let temp_dir = TempDir::new().unwrap();
            let roadmap_path = temp_dir.path().join("roadmap.yaml");
            let service = RoadmapService::new(&roadmap_path);

            // Invalid item_type 'bugfix' (should be 'bug')
            let invalid_format = r#"roadmap_version: '1.0'
roadmap:
  - id: TASK-001
    title: Example task
    item_type: bugfix
    status: completed
"#;
            fs::write(&roadmap_path, invalid_format).unwrap();

            // Load should fail with helpful error message
            let result = service.load();
            assert!(result.is_err());
            let error_msg = result.unwrap_err().to_string();

            // Should show parse error with location
            assert!(error_msg.contains("Parse error") || error_msg.contains("unknown variant"));

            // Should mention the invalid field
            assert!(error_msg.contains("bugfix") || error_msg.contains("item_type"));

            // Should suggest a migration path. Previously this asserted on
            // `pmat work init`, which is a no-op on an existing roadmap (it
            // refuses to overwrite) and so never helped the user who hit this.
            assert!(error_msg.contains("pmat work migrate"));
            assert!(error_msg.contains("pmat work validate"));

            // Should list common issues or expected values
            assert!(error_msg.contains("Common issues") || error_msg.contains("expected"));
        }

        /// Guards issue #628: the parse error pointed at `docs/roadmap-schema.md`
        /// for years while that file did not exist, which left reverse-engineering
        /// the vocabulary from repeated failures as the only route. Every doc path
        /// the message cites must resolve on disk.
        #[test]
        fn test_referenced_schema_doc_exists() {
            let temp_dir = TempDir::new().unwrap();
            let roadmap_path = temp_dir.path().join("roadmap.yaml");
            let service = RoadmapService::new(&roadmap_path);
            fs::write(&roadmap_path, "roadmap_version: '1.0'\nroadmap: [{}]\n").unwrap();

            let error_msg = service.load().unwrap_err().to_string();

            let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            let mut checked = 0;
            for token in error_msg.split_whitespace() {
                let candidate = token.trim_matches(|c: char| !c.is_ascii_graphic() || c == ')');
                if candidate.starts_with("docs/") && candidate.ends_with(".md") {
                    checked += 1;
                    assert!(
                        repo_root.join(candidate).is_file(),
                        "parse error cites '{candidate}', which does not exist in the repo"
                    );
                }
            }
            assert!(
                checked > 0,
                "expected the parse error to cite at least one docs/*.md path"
            );
        }

        #[test]
        fn test_missing_parent_directory() {
            let temp_dir = TempDir::new().unwrap();
            let nested_path = temp_dir
                .path()
                .join("a")
                .join("b")
                .join("c")
                .join("roadmap.yaml");
            let service = RoadmapService::new(&nested_path);

            // Should create parent directories
            let roadmap = Roadmap::new(None);
            service.save(&roadmap).unwrap();

            assert!(nested_path.exists());
        }
    }
}
