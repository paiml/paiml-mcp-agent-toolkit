// Display and formatting functions for roadmap health reports
// Included by roadmap_handler.rs - shares parent module scope

/// The report exists as a table, JSON and YAML. Any other format is refused by name,
/// before `--fix` or `--generate-tickets` write something (GH-2726).
fn reject_unsupported_health_format(format: OutputFormat) -> Result<()> {
    if matches!(
        format,
        OutputFormat::Markdown | OutputFormat::Csv | OutputFormat::Summary | OutputFormat::Junit
    ) {
        anyhow::bail!(
            "the roadmap health report has no format `{format}`. Use table, text, plain, json or yaml."
        );
    }
    Ok(())
}

/// Show roadmap health report
async fn show_health_report(
    roadmap_path: &Path,
    tickets_dir: &Path,
    format: &OutputFormat,
) -> Result<()> {
    let roadmap_content = fs::read_to_string(roadmap_path).map_err(|_| {
        let error = crate::cli::error_context::roadmap_not_found(roadmap_path);
        anyhow::anyhow!(error.format_detailed())
    })?;
    let sprints = parse_sprint_info(&roadmap_content, tickets_dir)?;

    match format {
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&sprints)?);
        }
        OutputFormat::Yaml => {
            print_health_yaml(&sprints);
        }
        _ => print_health_console(&sprints),
    }

    Ok(())
}

/// Print health report in console format
fn print_health_console(sprints: &[SprintInfo]) {
    use crate::cli::colors as c;
    eprintln!("{}", c::header("Roadmap Health Report"));
    eprintln!();
    if sprints.is_empty() {
        eprintln!("No sprint found: pmat reads headings such as `### Sprint 1: Name`");
    }

    for sprint in sprints {
        let progress = if sprint.total_tickets > 0 {
            (sprint.completed_tickets as f64 / sprint.total_tickets as f64) * 100.0
        } else {
            0.0
        };

        let (status_icon, color) = match sprint.status {
            SprintStatus::Complete => ("✓", c::GREEN),
            SprintStatus::InProgress => ("◉", c::YELLOW),
            SprintStatus::NotStarted => ("○", c::DIM),
        };

        eprintln!("{color}{status_icon}{} {}{}", c::RESET, c::BOLD, sprint.name);
        eprintln!(
            "{}   Progress: {}{}/{}{} ({})",
            c::RESET,
            c::BOLD_WHITE,
            sprint.completed_tickets,
            c::RESET,
            sprint.total_tickets,
            c::pct(progress, 80.0, 50.0)
        );
        eprintln!();
    }
}

/// Print health report in YAML format
fn print_health_yaml(sprints: &[SprintInfo]) {
    println!("roadmap_health:");
    for sprint in sprints {
        let progress = if sprint.total_tickets > 0 {
            (sprint.completed_tickets as f64 / sprint.total_tickets as f64) * 100.0
        } else {
            0.0
        };

        println!("  - name: {}", sprint.name);
        println!("    total_tickets: {}", sprint.total_tickets);
        println!("    completed_tickets: {}", sprint.completed_tickets);
        println!("    progress: {:.0}%", progress);
        println!("    status: {:?}", sprint.status);
    }
}

#[cfg(test)]
mod roadmap_handler_display_coverage_tests {
    use super::*;

    #[tokio::test]
    async fn test_roadmap_health_report_all_formats_and_statuses() {
        let dir = tempfile::tempdir().expect("tempdir");
        let tickets_dir = dir.path().join("tickets");
        std::fs::create_dir_all(&tickets_dir).expect("mkdir tickets");
        let roadmap_path = dir.path().join("ROADMAP.md");

        // Missing roadmap -> Err
        assert!(show_health_report(&roadmap_path, &tickets_dir, &OutputFormat::Json)
            .await
            .is_err());

        // Valid roadmap: every format that exists
        std::fs::write(
            &roadmap_path,
            "# Roadmap\n\n## Sprint 1: Core\n- [x] TICKET-1 done\n\n## Sprint 2: Next\n- [ ] TICKET-2 todo\n",
        )
        .expect("write roadmap");
        for fmt in [
            OutputFormat::Json,
            OutputFormat::Yaml,
            OutputFormat::Table,
            OutputFormat::Text,
            OutputFormat::Plain,
        ] {
            show_health_report(&roadmap_path, &tickets_dir, &fmt)
                .await
                .expect("health report");
        }

        // Direct print_health_console & print_health_yaml covering all 3 SprintStatus arms & 0 tickets
        let sprints = vec![
            SprintInfo {
                name: "S1".into(),
                total_tickets: 2,
                completed_tickets: 2,
                status: SprintStatus::Complete,
            },
            SprintInfo {
                name: "S2".into(),
                total_tickets: 2,
                completed_tickets: 1,
                status: SprintStatus::InProgress,
            },
            SprintInfo {
                name: "S3".into(),
                total_tickets: 0,
                completed_tickets: 0,
                status: SprintStatus::NotStarted,
            },
        ];
        print_health_console(&sprints);
        print_health_yaml(&sprints);
    }
}
