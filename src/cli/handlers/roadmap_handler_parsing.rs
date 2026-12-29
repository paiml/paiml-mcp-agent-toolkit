// Parsing and utility functions for roadmap/ticket data
// Included by roadmap_handler.rs - shares parent module scope

/// A line such as `- [ ] TICKET-PMAT-1001: Title`.
static TICKET_LINE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"- \[([ xX])\] (TICKET-PMAT-\d+)").expect("valid regex")
});

/// The ticket of the line, and whether its box is ticked.
fn ticket_of(line: &str) -> Option<(String, bool)> {
    let found = TICKET_LINE.captures(line)?;
    Some((found[2].to_string(), &found[1] != " "))
}

/// The line with the box of its ticket ticked or not.
fn with_checkbox(line: &str, ticked: bool) -> String {
    let ticket = if ticked { "- [x] $2" } else { "- [ ] $2" };
    TICKET_LINE.replace(line, ticket).into_owned()
}

/// Parse ticket IDs and checkbox status from roadmap
fn parse_roadmap_tickets(content: &str) -> BTreeMap<String, bool> {
    content.lines().filter_map(ticket_of).collect()
}

/// The text of the roadmap and its tickets. A roadmap in which pmat finds no ticket is an
/// error: "passed" and "up-to-date" would say something about a file nobody understood.
fn read_roadmap_tickets(roadmap_path: &Path) -> Result<(String, BTreeMap<String, bool>)> {
    let content = fs::read_to_string(roadmap_path).map_err(|_| {
        let error = crate::cli::error_context::roadmap_not_found(roadmap_path);
        anyhow::anyhow!(error.format_detailed())
    })?;
    let tickets = parse_roadmap_tickets(&content);
    if tickets.is_empty() {
        return Err(crate::cli_exit::analysis_error(anyhow::anyhow!(
            "no ticket in {}: pmat reads lines such as `- [ ] TICKET-PMAT-1001: Title`",
            roadmap_path.display()
        )));
    }
    Ok((content, tickets))
}

/// Whether the ticket is finished. `None` when its file is missing or does not say it clearly.
fn is_finished(tickets_dir: &Path, ticket_id: &str) -> Result<Option<bool>> {
    let file = tickets_dir.join(format!("{ticket_id}.md"));
    if !file.exists() {
        return Ok(None);
    }
    let status = get_ticket_status(&file)?;
    Ok((status != TicketStatus::Unknown).then_some(status == TicketStatus::Green))
}

/// Get ticket status from ticket file
fn get_ticket_status(ticket_path: &Path) -> Result<TicketStatus> {
    let content = fs::read_to_string(ticket_path)?;
    let status = content.lines().take(10).find_map(|line| {
        let status = line.strip_prefix("**Status**:");
        status.or_else(|| line.strip_prefix("**Status:**"))
    });
    Ok(status.map_or(TicketStatus::Unknown, parse_ticket_status))
}

/// The first word decides. "90% COMPLETE" and "PARTIALLY COMPLETE" are not finished, so another
/// first word is `Unknown` and no guess.
fn parse_ticket_status(status: &str) -> TicketStatus {
    let status = status.to_uppercase();
    let mut words = status.split(|c: char| !c.is_alphanumeric());
    match words.find(|word| !word.is_empty()) {
        Some("GREEN" | "COMPLETE" | "COMPLETED" | "DONE") => TicketStatus::Green,
        Some("RED" | "TODO" | "OPEN" | "PLANNED") => TicketStatus::Red,
        Some("YELLOW" | "REFACTOR" | "IN") => TicketStatus::Yellow,
        _ => TicketStatus::Unknown,
    }
}

/// Whether the box of a list item is ticked. A link at the start of an item is no box.
fn checkbox_of(line: &str) -> Option<bool> {
    let item = line.strip_prefix("- [")?;
    let ticked = item.starts_with("x]") || item.starts_with("X]");
    (ticked || item.starts_with(" ]")).then_some(ticked)
}

/// Parse sprint information from roadmap
fn parse_sprint_info(content: &str, _tickets_dir: &Path) -> Result<Vec<SprintInfo>> {
    let mut sprints = Vec::new();

    // Simple parsing: find sprint headers
    for line in content.lines() {
        if line.starts_with("### Sprint ") {
            let name = line.trim_start_matches("### ").to_string();
            sprints.push(SprintInfo {
                name,
                total_tickets: 0,
                completed_tickets: 0,
                status: SprintStatus::NotStarted,
            });
        } else if let (Some(sprint), Some(ticked)) = (sprints.last_mut(), checkbox_of(line)) {
            sprint.total_tickets += 1;
            sprint.completed_tickets += usize::from(ticked);
        }
    }

    // Calculate status
    for sprint in &mut sprints {
        sprint.status =
            if sprint.completed_tickets == sprint.total_tickets && sprint.total_tickets > 0 {
                SprintStatus::Complete
            } else if sprint.completed_tickets > 0 {
                SprintStatus::InProgress
            } else {
                SprintStatus::NotStarted
            };
    }

    Ok(sprints)
}

/// Extract sprint name for a ticket from roadmap context
///
/// # Complexity
/// - Time: O(n) where n is lines in roadmap
/// - Cyclomatic: 4
fn extract_sprint_for_ticket(roadmap_content: &str, ticket_id: &str) -> String {
    let lines: Vec<&str> = roadmap_content.lines().collect();
    let mut current_sprint = "Unknown Sprint".to_string();

    for line in lines.iter() {
        // Look for sprint headers like "### Sprint 21:"
        if line.starts_with("### Sprint") || line.starts_with("## Sprint") {
            if let Some(sprint_name) = line.split(':').next() {
                current_sprint = sprint_name.trim_start_matches('#').trim().to_string();
            }
        }

        // Check if this line contains our ticket
        if line.contains(ticket_id) {
            return current_sprint;
        }
    }

    current_sprint
}

/// Generate ticket file template (TICKET-PMAT-6012)
///
/// # Complexity
/// - Time: O(1)
/// - Cyclomatic: 1
fn generate_ticket_template(ticket_id: &str, sprint: &str, status: &str) -> String {
    let today = jiff::ZonedDateTime::now().strftime("%Y-%m-%d");

    format!(
        r#"# {ticket_id}: [Title - TODO: Update from roadmap]

**Sprint:** {sprint}
**Priority:** [TBD - To be determined]
**Estimated Effort:** [TBD - To be estimated]
**Status**: {status}
**Created:** {today}

## Problem Statement

[TODO: Describe the problem this ticket solves]

## Solution

[TODO: Describe the proposed solution]

## Acceptance Criteria

- [ ] [TODO: Add acceptance criteria]

## Quality Metrics

- **CC:** [TBD]
- **Tests:** [TBD]
- **Coverage:** [TBD]

## Files Modified

- [TODO: List files to be modified]

## Related Tickets

- [TODO: Link to related tickets]

---

**Status:** {status}
**Delivered:** [TBD]
**Target Release:** [TBD]
"#
    )
}

/// Apply and report roadmap changes
fn apply_roadmap_changes(
    roadmap_path: &Path,
    updated_content: String,
    changes: &[(String, bool)],
    dry_run: bool,
) -> Result<()> {
    eprintln!("📝 Changes to apply:");
    for (ticket_id, checked) in changes {
        let action = if *checked { "✓" } else { "☐" };
        eprintln!("  {action} {ticket_id}");
    }

    if dry_run {
        eprintln!("\n🔍 Dry-run mode - no changes applied");
    } else {
        fs::write(roadmap_path, updated_content)?;
        eprintln!("\n✅ Updated {}", roadmap_path.display());
    }

    Ok(())
}
