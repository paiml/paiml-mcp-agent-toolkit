// Tests for roadmap handler
// Included by roadmap_handler.rs - shares parent module scope

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_roadmap_tickets() {
        let content = r#"
- [x] TICKET-PMAT-5023: Quality gates
- [ ] TICKET-PMAT-5032: Maintain roadmap
        "#;

        let tickets = parse_roadmap_tickets(content);
        assert_eq!(tickets.len(), 2);
        assert_eq!(tickets.get("TICKET-PMAT-5023"), Some(&true));
        assert_eq!(tickets.get("TICKET-PMAT-5032"), Some(&false));
    }

    #[test]
    fn test_ticket_status_detection() {
        let content = "# TICKET-PMAT-5032\n\n**Status**: GREEN\n";
        let temp_file = std::env::temp_dir().join("test_ticket_5032.md");
        std::fs::write(&temp_file, content).unwrap();

        let status = get_ticket_status(&temp_file).unwrap();
        assert_eq!(status, TicketStatus::Green);

        std::fs::remove_file(temp_file).unwrap();
    }

    #[test]
    fn test_sprint_info_parsing() {
        let content = r#"
### Sprint 19: CLI Integration (2-3 days)
- [x] TICKET-PMAT-5030: Scaffold agent
- [ ] TICKET-PMAT-5032: Maintain roadmap
- [A link](https://example.com) is no ticket
        "#;

        let sprints = parse_sprint_info(content, Path::new("docs/tickets")).unwrap();
        assert_eq!(sprints.len(), 1);
        assert_eq!(sprints[0].total_tickets, 2);
        assert_eq!(sprints[0].completed_tickets, 1);
        assert_eq!(sprints[0].status, SprintStatus::InProgress);
    }

    /// `--fix` unticked a ticket whose file says COMPLETE, and with TICKET-PMAT-100 it also
    /// ticked TICKET-PMAT-1001.
    #[tokio::test]
    async fn fix_changes_only_the_boxes_it_is_sure_about() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (number, status) in [
            (100, "**Status**: GREEN ✅"),
            (1001, "**Status:** PLANNED 📋"),
            (1002, "**Status**: ✅ **COMPLETE**"),
            (1003, "**Status**: 90% COMPLETE"),
            (1004, "no status"),
        ] {
            let file = dir.path().join(format!("TICKET-PMAT-{number}.md"));
            std::fs::write(file, format!("# Title\n\n{status}\n")).expect("ticket");
        }
        let roadmap = dir.path().join("ROADMAP.md");
        let before = "- [ ] TICKET-PMAT-100: finished\r\n\
            - [ ] TICKET-PMAT-1001: planned\n\
            - [X] TICKET-PMAT-1001: planned, a second time\n\
            - [x] TICKET-PMAT-1002: finished\n\
            - [x] TICKET-PMAT-1003: not clear\n\
            - [x] TICKET-PMAT-1004: not clear\n\
            - [x] TICKET-PMAT-1005: no file";
        let after = before
            .replace("[ ] TICKET-PMAT-100:", "[x] TICKET-PMAT-100:")
            .replace("[X]", "[ ]");
        std::fs::write(&roadmap, before).expect("roadmap");
        let read = || std::fs::read_to_string(&roadmap).expect("read");

        let validation = validate_roadmap_internal(&roadmap, dir.path()).await;
        let validation = validation.expect("validate");
        assert_eq!(validation.errors.len(), 1, "{validation:?}");
        let not_compared = validation.warnings.iter();
        let not_compared = not_compared.filter(|warning| warning.contains("not compared"));
        assert_eq!(not_compared.count(), 2, "{validation:?}");

        for (dry_run, expected) in [(true, before), (false, &after), (false, &after)] {
            let fixed = fix_roadmap_status(&roadmap, dir.path(), dry_run).await;
            fixed.expect("fix");
            assert_eq!(read(), expected);
        }
    }

    #[tokio::test]
    async fn a_roadmap_without_a_ticket_is_no_success() {
        let dir = tempfile::tempdir().expect("tempdir");
        let roadmap = dir.path().join("ROADMAP.md");
        std::fs::write(&roadmap, "# Plan\n\n* ship it\n").expect("roadmap");
        let results = [
            validate_roadmap(&roadmap, dir.path()).await,
            fix_roadmap_status(&roadmap, dir.path(), false).await,
            generate_missing_ticket_files(&roadmap, dir.path(), false).await,
        ];
        for result in results {
            let error = result.expect_err("nothing was checked");
            assert!(error.to_string().contains("no ticket in"), "{error}");
            let code = crate::cli_exit::code_for(&error);
            assert_eq!(code, crate::cli_exit::ExitCode::AnalysisError);
        }
    }

    #[test]
    fn test_empty_roadmap() {
        let content = "";
        let sprints = parse_sprint_info(content, Path::new("docs/tickets")).unwrap();
        assert_eq!(sprints.len(), 0);
    }

    #[test]
    fn test_complete_sprint() {
        let content = r#"
### Sprint 18: Quality Gates
- [x] TICKET-PMAT-5023: CLI
- [x] TICKET-PMAT-5024: Config
        "#;

        let sprints = parse_sprint_info(content, Path::new("docs/tickets")).unwrap();
        assert_eq!(sprints.len(), 1);
        assert_eq!(sprints[0].status, SprintStatus::Complete);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn checkbox_parsing_stable(checked in any::<bool>(), ticket_num in 1u32..10000) {
            let checkbox = if checked { "x" } else { " " };
            let line = format!("- [{checkbox}] TICKET-PMAT-{ticket_num}: Description");
            let content = format!("# Roadmap\n\n{line}\n");

            let tickets = parse_roadmap_tickets(&content);
            let ticket_id = format!("TICKET-PMAT-{ticket_num}");
            prop_assert_eq!(tickets.get(&ticket_id), Some(&checked));
        }

        #[test]
        fn progress_calculation_valid(completed in 0u32..100, total in 1u32..100) {
            let completed = completed.min(total) as usize;
            let total = total as usize;

            let progress = if total > 0 {
                (completed as f64 / total as f64) * 100.0
            } else {
                0.0
            };

            prop_assert!((0.0..=100.0).contains(&progress));
        }
    }
}
