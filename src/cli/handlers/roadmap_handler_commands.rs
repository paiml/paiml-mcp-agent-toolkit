// Command handler functions for roadmap maintenance
// Included by roadmap_handler.rs - shares parent module scope

/// Handle roadmap maintenance command (TICKET-PMAT-6012)
///
/// # Complexity
/// - Time: O(n) where n is number of tickets
/// - Cyclomatic: 7
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_maintain_roadmap(
    roadmap_path: PathBuf,
    tickets_dir: PathBuf,
    config: RoadmapMaintenanceConfig,
    format: OutputFormat,
) -> Result<()> {
    if config.health || !config.has_actions() {
        reject_unsupported_health_format(format)?;
    }

    if config.validate {
        validate_roadmap(&roadmap_path, &tickets_dir).await?;
    }

    if config.health {
        show_health_report(&roadmap_path, &tickets_dir, &format).await?;
    }

    if config.fix {
        fix_roadmap_status(&roadmap_path, &tickets_dir, config.dry_run).await?;
    }

    if config.generate_tickets {
        generate_missing_ticket_files(&roadmap_path, &tickets_dir, config.dry_run).await?;
    }

    if !config.has_actions() {
        // Default: show health
        show_health_report(&roadmap_path, &tickets_dir, &format).await?;
    }

    Ok(())
}

/// Validate roadmap structure and ticket consistency (internal, reusable)
/// (TICKET-PMAT-6019)
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn validate_roadmap_internal(
    roadmap_path: &Path,
    tickets_dir: &Path,
) -> Result<RoadmapValidation> {
    let (_, roadmap_tickets) = read_roadmap_tickets(roadmap_path)?;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    // Check each ticket file
    for (ticket_id, checkbox_status) in &roadmap_tickets {
        let ticket_path = tickets_dir.join(format!("{ticket_id}.md"));

        if !ticket_path.exists() {
            errors.push(format!("Missing ticket file: {ticket_id}.md"));
            continue;
        }

        let ticket_status = get_ticket_status(&ticket_path)?;

        // Check consistency
        warnings.extend(match (ticket_status, *checkbox_status) {
            (TicketStatus::Unknown, _) => Some(format!(
                "{ticket_id}: not compared, its file has no status pmat knows"
            )),
            (TicketStatus::Green, false) => Some(format!(
                "{ticket_id}: Unchecked in roadmap but status is GREEN"
            )),
            (status @ (TicketStatus::Red | TicketStatus::Yellow), true) => Some(format!(
                "{ticket_id}: Checked in roadmap but status is {status:?}"
            )),
            _ => None,
        });
    }

    Ok(RoadmapValidation {
        valid: errors.is_empty(),
        errors,
        warnings,
    })
}

/// Validate roadmap structure and ticket consistency (CLI wrapper)
async fn validate_roadmap(roadmap_path: &Path, tickets_dir: &Path) -> Result<()> {
    let validation = validate_roadmap_internal(roadmap_path, tickets_dir).await?;

    // Report results
    if validation.valid && validation.warnings.is_empty() {
        crate::status_eprintln!("✅ Roadmap validation passed!");
    } else {
        if !validation.errors.is_empty() {
            eprintln!("❌ Validation errors:");
            for error in &validation.errors {
                eprintln!("  - {error}");
            }
        }
        if !validation.warnings.is_empty() {
            eprintln!("⚠️  Warnings:");
            for warning in &validation.warnings {
                eprintln!("  - {warning}");
            }
        }
        if !validation.valid {
            std::process::exit(1);
        }
    }

    Ok(())
}

/// Fix roadmap checkbox status based on ticket files. A box changes only when the file of its
/// ticket says clearly whether the ticket is finished.
async fn fix_roadmap_status(roadmap_path: &Path, tickets_dir: &Path, dry_run: bool) -> Result<()> {
    let (roadmap_content, _) = read_roadmap_tickets(roadmap_path)?;
    let mut updated_content = String::with_capacity(roadmap_content.len());
    let mut changes = Vec::new();
    let mut not_compared = Vec::new();

    for line in roadmap_content.split_inclusive('\n') {
        let Some((ticket_id, checked)) = ticket_of(line) else {
            updated_content.push_str(line);
            continue;
        };
        match is_finished(tickets_dir, &ticket_id)? {
            Some(finished) if finished != checked => {
                updated_content.push_str(&with_checkbox(line, finished));
                changes.push((ticket_id, finished));
                continue;
            }
            Some(_) => {}
            None => not_compared.push(ticket_id),
        }
        updated_content.push_str(line);
    }

    if !not_compared.is_empty() {
        eprintln!(
            "⚠️  Not compared, because there is no ticket file or it has no status pmat knows: {}",
            not_compared.join(", ")
        );
    }
    if !changes.is_empty() {
        return apply_roadmap_changes(roadmap_path, updated_content, &changes, dry_run);
    }
    if not_compared.is_empty() {
        crate::status_eprintln!("✅ Roadmap is already up-to-date!");
    } else {
        crate::status_eprintln!("No checkbox was changed");
    }
    Ok(())
}

/// Generate missing ticket files from roadmap (internal, reusable)
/// (TICKET-PMAT-6021)
///
/// # Complexity
/// - Time: O(n) where n is number of tickets
/// - Cyclomatic: 6
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn generate_tickets_internal(
    roadmap_path: &Path,
    tickets_dir: &Path,
    dry_run: bool,
) -> Result<TicketGenerationResult> {
    let (roadmap_content, roadmap_tickets) = read_roadmap_tickets(roadmap_path)?;

    let mut generated = Vec::new();
    let mut skipped = Vec::new();

    for (ticket_id, checked) in &roadmap_tickets {
        let ticket_path = tickets_dir.join(format!("{ticket_id}.md"));

        if ticket_path.exists() {
            skipped.push(ticket_id.clone());
            continue;
        }

        generated.push(ticket_id.clone());

        // Extract sprint context from roadmap
        let sprint = extract_sprint_for_ticket(&roadmap_content, ticket_id);
        let status = if *checked {
            "GREEN ✅"
        } else {
            "PLANNED 📋"
        };

        let template = generate_ticket_template(ticket_id, &sprint, status);

        if !dry_run {
            fs::create_dir_all(tickets_dir)?;
            fs::write(&ticket_path, template)?;
        }
    }

    Ok(TicketGenerationResult { generated, skipped })
}

/// Generate missing ticket files from roadmap (CLI wrapper)
/// (TICKET-PMAT-6012)
async fn generate_missing_ticket_files(
    roadmap_path: &Path,
    tickets_dir: &Path,
    dry_run: bool,
) -> Result<()> {
    crate::status_eprintln!("📝 Checking for missing ticket files...\n");

    let result = generate_tickets_internal(roadmap_path, tickets_dir, dry_run).await?;

    // Print each generated ticket
    for ticket_id in &result.generated {
        if dry_run {
            let roadmap_content = fs::read_to_string(roadmap_path)?;
            let sprint = extract_sprint_for_ticket(&roadmap_content, ticket_id);
            eprintln!("Would create: {ticket_id}.md (Sprint: {sprint})");
        } else {
            eprintln!("Created: {ticket_id}.md");
        }
    }

    crate::status_eprintln!();
    let count = result.generated.len();
    if count == 0 {
        crate::status_eprintln!("✅ No missing ticket files");
    } else if dry_run {
        crate::status_eprintln!("🔍 Dry-run mode - {count} ticket file(s) would be created");
    } else {
        crate::status_eprintln!("✅ Generated {count} ticket file(s)");
    }

    if !result.skipped.is_empty() {
        crate::status_eprintln!("⏭️  Skipped {} existing ticket(s)", result.skipped.len());
    }

    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod roadmap_handler_commands_wave2_tests {
    use super::*;

    #[tokio::test]
    async fn test_validate_fix_generate_and_health_roadmap_commands() {
        let dir = tempfile::tempdir().expect("tempdir");
        let roadmap = dir.path().join("ROADMAP.md");
        let tickets = dir.path().join("tickets");
        std::fs::create_dir_all(&tickets).expect("mkdir tickets");

        // Missing roadmap returns Err
        assert!(validate_roadmap_internal(&roadmap, &tickets).await.is_err());

        std::fs::write(
            &roadmap,
            "# Roadmap\n- [ ] TICKET-PMAT-1001: First task\n- [x] TICKET-PMAT-1002: Second task\n- [ ] TICKET-PMAT-1003: Missing ticket\n",
        )
        .expect("write roadmap");
        std::fs::write(
            tickets.join("TICKET-PMAT-1001.md"),
            "# TICKET-PMAT-1001\nStatus: GREEN\n",
        )
        .expect("write t1");
        std::fs::write(
            tickets.join("TICKET-PMAT-1002.md"),
            "# TICKET-PMAT-1002\nStatus: RED\n",
        )
        .expect("write t2");

        let val = validate_roadmap_internal(&roadmap, &tickets)
            .await
            .expect("validate roadmap");
        assert!(!val.valid, "missing ticket 1003 must fail validation");
        assert!(!val.errors.is_empty());
        assert!(!val.warnings.is_empty());

        // Generate missing ticket files (dry_run=true then false)
        let gen_dry = generate_tickets_internal(&roadmap, &tickets, true)
            .await
            .expect("dry generate");
        assert_eq!(gen_dry.generated, vec!["TICKET-PMAT-1003".to_string()]);
        assert!(!tickets.join("TICKET-PMAT-1003.md").exists());

        let gen_real = generate_tickets_internal(&roadmap, &tickets, false)
            .await
            .expect("real generate");
        assert_eq!(gen_real.generated, vec!["TICKET-PMAT-1003".to_string()]);
        assert!(tickets.join("TICKET-PMAT-1003.md").exists());

        // Now handle_maintain_roadmap with validate + health + fix (dry_run=false) + default
        let cfg_all = RoadmapMaintenanceConfig {
            validate: true,
            health: true,
            fix: true,
            generate_tickets: true,
            dry_run: false,
        };
        handle_maintain_roadmap(
            roadmap.clone(),
            tickets.clone(),
            cfg_all,
            OutputFormat::Json,
        )
        .await
        .expect("maintain roadmap all actions succeeds");

        let cfg_default = RoadmapMaintenanceConfig {
            validate: false,
            health: false,
            fix: false,
            generate_tickets: false,
            dry_run: true,
        };
        handle_maintain_roadmap(roadmap, tickets, cfg_default, OutputFormat::Table)
            .await
            .expect("maintain roadmap default health succeeds");
    }

    /// GH-2726: csv, markdown, summary and junit printed the table.
    #[tokio::test]
    async fn a_health_format_that_does_not_exist_is_refused_before_anything_is_written() {
        let dir = tempfile::tempdir().expect("a folder");
        let roadmap = dir.path().join("ROADMAP.md");
        let text = "# Roadmap\n\n### Sprint 1: Core\n- [ ] TICKET-PMAT-1001 todo\n";
        std::fs::write(&roadmap, text).expect("a roadmap");
        for format in [
            OutputFormat::Csv,
            OutputFormat::Markdown,
            OutputFormat::Summary,
            OutputFormat::Junit,
        ] {
            let config = RoadmapMaintenanceConfig {
                validate: false,
                health: true,
                fix: false,
                generate_tickets: true,
                dry_run: false,
            };
            let tickets = dir.path().join("tickets");
            let error = handle_maintain_roadmap(roadmap.clone(), tickets.clone(), config, format)
                .await
                .expect_err("the format does not exist");
            assert!(error.to_string().contains(&format.to_string()), "{error}");
            assert!(!tickets.exists(), "refused, but tickets were written");
        }
    }
}
