/// Handle spec sync command - bidirectional spec-roadmap linking
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_spec_sync(
    spec_path: &Path,
    roadmap_path: &Path,
    dry_run: bool,
    direction: crate::cli::commands::SpecSyncDirection,
) -> anyhow::Result<()> {
    use crate::cli::commands::SpecSyncDirection;
    use crate::services::roadmap_service::RoadmapService;
    use regex::Regex;

    if matches!(direction, SpecSyncDirection::RoadmapToSpec) && !dry_run {
        return Err(crate::cli_exit::with_code(
            crate::cli_exit::ExitCode::MisuseError,
            anyhow::anyhow!(
                "--direction roadmap-to-spec is not implemented: pmat does not write into specs. \
                 With --dry-run it lists the specs that need a `Ticket:` line."
            ),
        ));
    }

    let parser = SpecParser::new();
    let specs = parser.find_specs(spec_path)?;
    let roadmap_service = RoadmapService::new(roadmap_path);

    if !roadmap_service.exists() {
        anyhow::bail!(
            "No roadmap found at {}. Run 'pmat work init' first.",
            roadmap_path.display()
        );
    }

    let mut roadmap = roadmap_service.load()?;
    let ticket_re = Regex::new(r"(?m)^\*?\*?Ticket\*?\*?:\s*(\S+)")?;
    let mut updates = Vec::new();
    let mut without_ticket = Vec::new();
    let mut unknown = Vec::new();

    if matches!(direction, SpecSyncDirection::SpecToRoadmap | SpecSyncDirection::Both) {
        unknown = sync_spec_to_roadmap(&specs, &ticket_re, &mut roadmap, dry_run, &mut updates)?;
    }

    if matches!(direction, SpecSyncDirection::RoadmapToSpec | SpecSyncDirection::Both) {
        find_specs_without_ticket(&ticket_re, &roadmap, &mut without_ticket)?;
    }

    print_sync_results(
        &updates,
        &sync_notes(&without_ticket, &unknown, updates.is_empty()),
        dry_run,
        &roadmap_service,
        &roadmap,
        roadmap_path,
    )?;
    Ok(())
}

/// Link the specs in the roadmap. Returns the specs whose ticket the roadmap does not have.
fn sync_spec_to_roadmap(
    specs: &[std::path::PathBuf],
    ticket_re: &regex::Regex,
    roadmap: &mut crate::models::roadmap::Roadmap,
    dry_run: bool,
    updates: &mut Vec<String>,
) -> anyhow::Result<Vec<String>> {
    let mut unknown = Vec::new();
    for spec_file in specs {
        let content = std::fs::read_to_string(spec_file)?;
        let ticket_id = match ticket_re.captures(&content).and_then(|c| c.get(1)) {
            Some(m) if !m.as_str().is_empty() => m.as_str().to_string(),
            _ => continue,
        };
        let rel_spec_path = spec_file
            .strip_prefix(std::env::current_dir()?)
            .unwrap_or(spec_file);
        if !update_roadmap_item(&mut roadmap.roadmap, &ticket_id, rel_spec_path, dry_run, updates) {
            unknown.push(format!("  {}: {ticket_id}", rel_spec_path.display()));
        }
    }
    Ok(unknown)
}

/// Returns whether the roadmap has the ticket.
fn update_roadmap_item(
    items: &mut [crate::models::roadmap::RoadmapItem],
    ticket_id: &str,
    rel_spec_path: &Path,
    dry_run: bool,
    updates: &mut Vec<String>,
) -> bool {
    for item in items.iter_mut() {
        if !item.id.eq_ignore_ascii_case(ticket_id) {
            continue;
        }
        let new_spec = Some(rel_spec_path.to_path_buf());
        if item.spec != new_spec {
            updates.push(format!("  {} → spec: {}", item.id, rel_spec_path.display()));
            if !dry_run {
                item.spec = new_spec;
            }
        }
        return true;
    }
    false
}

/// The specs that the roadmap links and that do not name their ticket.
fn find_specs_without_ticket(
    ticket_re: &regex::Regex,
    roadmap: &crate::models::roadmap::Roadmap,
    updates: &mut Vec<String>,
) -> anyhow::Result<()> {
    for item in &roadmap.roadmap {
        let spec_file = match &item.spec {
            Some(s) => s,
            None => continue,
        };
        let full_path = if spec_file.is_absolute() {
            spec_file.clone()
        } else {
            std::env::current_dir()?.join(spec_file)
        };
        if full_path.exists() {
            let content = std::fs::read_to_string(&full_path)?;
            if !ticket_re.is_match(&content) {
                updates.push(format!(
                    "  {} ← Ticket: {}",
                    spec_file.display(),
                    item.id
                ));
            }
        }
    }
    Ok(())
}

/// Say what changed. The specs without a ticket were printed under "Applied changes:", and
/// nothing was ever written to them.
fn print_sync_results(
    updates: &[String],
    notes: &[String],
    dry_run: bool,
    roadmap_service: &crate::services::roadmap_service::RoadmapService,
    roadmap: &crate::models::roadmap::Roadmap,
    roadmap_path: &Path,
) -> anyhow::Result<()> {
    use crate::cli::colors as c;
    if !updates.is_empty() {
        if dry_run {
            println!("{}", c::dim("Dry run - would make these changes:"));
        } else {
            roadmap_service.save(roadmap)?;
            let path = roadmap_path.display().to_string();
            println!("{} {}", c::pass("Changed in"), c::path(&path));
        }
        for update in updates {
            println!("{update}");
        }
    }
    for note in notes {
        println!("{note}");
    }
    Ok(())
}

/// What is left to say after the changes. "In sync" needs a roadmap that has every ticket.
fn sync_notes(without_ticket: &[String], unknown: &[String], unchanged: bool) -> Vec<String> {
    let mut notes = Vec::new();
    for (heading, specs) in [
        (
            "Not changed: pmat does not write into specs. Add these lines yourself:",
            without_ticket,
        ),
        (
            "Not linked, because the roadmap does not have the ticket:",
            unknown,
        ),
    ] {
        if !specs.is_empty() {
            notes.push(heading.to_string());
            notes.extend_from_slice(specs);
        }
    }
    if notes.is_empty() && unchanged {
        let in_sync = "Specs and roadmap are in sync. No updates needed.";
        notes.push(crate::cli::colors::pass(in_sync));
    }
    notes
}

#[derive(Debug)]
struct DriftInfo {
    path: std::path::PathBuf,
    title: String,
    has_ticket: bool,
    ticket_id: Option<String>,
    linked_in_roadmap: bool,
}

/// Handle spec drift command - find specs without roadmap links
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_spec_drift(
    spec_path: &Path,
    roadmap_path: &Path,
    format: SpecOutputFormat,
) -> anyhow::Result<()> {
    use crate::services::roadmap_service::RoadmapService;
    use regex::Regex;
    use std::collections::HashSet;

    // A wrong -s used to satisfy the drift gate: find_specs returns an empty
    // vec for a missing directory and the empty orphan list renders as
    // "No drift detected. All specs are properly linked." with exit 0.
    if !spec_path.exists() {
        anyhow::bail!("spec path does not exist: {}", spec_path.display());
    }

    let parser = SpecParser::new();
    let specs = parser.find_specs(spec_path)?;
    if specs.is_empty() {
        anyhow::bail!(
            "no specs found under {}: nothing was examined, so drift cannot be cleared",
            spec_path.display()
        );
    }
    let roadmap_service = RoadmapService::new(roadmap_path);

    // A missing roadmap used to be swallowed here, leaving linked_specs empty
    // so every spec was reported "not in roadmap" — a read failure rendered as
    // a negative measurement. Report that we could not read it instead.
    if !roadmap_service.exists() {
        anyhow::bail!(
            "roadmap not found at {}. Run 'pmat work init' first.",
            roadmap_path.display()
        );
    }

    let mut linked_specs: HashSet<std::path::PathBuf> = HashSet::new();
    let roadmap = roadmap_service.load()?;
    for item in &roadmap.roadmap {
        if let Some(ref spec) = item.spec {
            linked_specs.insert(spec.clone());
        }
    }

    let ticket_re = Regex::new(r"(?m)^\*?\*?Ticket\*?\*?:\s*(\S+)")?;
    let orphans = collect_drift_orphans(&specs, &parser, &ticket_re, &linked_specs)?;
    print_drift_report(&orphans, format)?;
    Ok(())
}

fn collect_drift_orphans(
    specs: &[std::path::PathBuf],
    parser: &SpecParser,
    ticket_re: &regex::Regex,
    linked_specs: &std::collections::HashSet<std::path::PathBuf>,
) -> anyhow::Result<Vec<DriftInfo>> {
    let mut orphans = Vec::new();
    for spec_file in specs {
        let rel_path = spec_file
            .strip_prefix(std::env::current_dir()?)
            .unwrap_or(spec_file)
            .to_path_buf();
        let content = std::fs::read_to_string(spec_file)?;
        let ticket_match = ticket_re.captures(&content);
        let has_ticket = ticket_match.is_some();
        let ticket_id = ticket_match.and_then(|c| c.get(1).map(|m| m.as_str().to_string()));
        let linked = linked_specs.contains(&rel_path);
        let title = parser
            .parse_file(spec_file)
            .map(|s| s.title)
            .unwrap_or_else(|_| {
                spec_file.file_stem().and_then(|s| s.to_str()).unwrap_or("unknown").to_string()
            });
        if !has_ticket || !linked {
            orphans.push(DriftInfo { path: rel_path, title, has_ticket, ticket_id, linked_in_roadmap: linked });
        }
    }
    Ok(orphans)
}

fn print_drift_report(orphans: &[DriftInfo], format: SpecOutputFormat) -> anyhow::Result<()> {
    match format {
        SpecOutputFormat::Text => print_drift_text(orphans),
        SpecOutputFormat::Json => print_drift_json(orphans)?,
        SpecOutputFormat::Markdown => print_drift_markdown(orphans),
    }
    Ok(())
}

fn print_drift_json(orphans: &[DriftInfo]) -> anyhow::Result<()> {
    let json: Vec<_> = orphans
        .iter()
        .map(|o| {
            serde_json::json!({
                "path": o.path.display().to_string(),
                "title": o.title,
                "has_ticket": o.has_ticket,
                "ticket_id": o.ticket_id,
                "linked_in_roadmap": o.linked_in_roadmap,
            })
        })
        .collect();
    println!("{}", serde_json::to_string_pretty(&json)?);
    Ok(())
}

fn print_drift_markdown(orphans: &[DriftInfo]) {
    println!("# Spec Drift Report\n");
    if orphans.is_empty() {
        println!("✅ No drift detected.");
    } else {
        println!("| Spec | Has Ticket | In Roadmap |");
        println!("|------|------------|------------|");
        for o in orphans {
            let ticket = if o.has_ticket { "✅" } else { "❌" };
            let roadmap = if o.linked_in_roadmap { "✅" } else { "❌" };
            println!("| {} | {} | {} |", o.path.display(), ticket, roadmap);
        }
    }
}

fn print_drift_text(orphans: &[DriftInfo]) {
    use crate::cli::colors as c;
    if orphans.is_empty() {
        println!("{}", c::pass("No drift detected. All specs are properly linked."));
    } else {
        println!(
            "{}",
            c::warn(&format!("Found {} specs with drift:", orphans.len()))
        );
        println!();
        println!(
            "{}{:<45}{} {:>10} {:>12}",
            c::BOLD, "SPEC", c::RESET, "HAS_TICKET", "IN_ROADMAP"
        );
        println!("{}", c::separator());
        for o in orphans {
            let ticket_status = if o.has_ticket {
                o.ticket_id.as_deref().unwrap_or("yes")
            } else {
                "missing"
            };
            let ticket_display = if o.has_ticket {
                c::pass(ticket_status)
            } else {
                c::fail(ticket_status)
            };
            let roadmap_display = if o.linked_in_roadmap {
                c::pass("yes")
            } else {
                c::fail("no")
            };
            println!(
                "{:<45} {:>18} {:>20}",
                c::path(&o.path.display().to_string()),
                ticket_display,
                roadmap_display
            );
        }
        println!(
            "\n{} Fix with: {}",
            c::dim("Tip:"),
            c::label("pmat spec sync --dry-run")
        );
    }
}

#[cfg(test)]
mod drift_input_validation_tests {
    //! Regression tests for the two ways `spec drift` used to pass without
    //! measuring anything: a nonexistent -s printed the all-clear, and a
    //! missing -r was swallowed so every spec was reported unlinked.
    use super::*;
    use crate::cli::commands::SpecOutputFormat;

    fn write_spec(dir: &Path) -> std::path::PathBuf {
        let spec = dir.join("example.md");
        std::fs::write(&spec, "# Example\n\nTicket: PMAT-1\n").unwrap();
        spec
    }

    #[tokio::test]
    async fn test_drift_nonexistent_spec_path_is_an_error() {
        let missing = Path::new("/does/not/exist/pmat-spec-drift");
        let err = handle_spec_drift(missing, Path::new("roadmap.yaml"), SpecOutputFormat::Text)
            .await
            .expect_err("a wrong -s must not clear the drift gate");
        assert!(
            err.to_string().contains("spec path does not exist"),
            "unexpected error: {err}"
        );
    }

    #[tokio::test]
    async fn test_drift_empty_spec_dir_does_not_report_all_clear() {
        let dir = tempfile::tempdir().unwrap();
        let err = handle_spec_drift(dir.path(), Path::new("roadmap.yaml"), SpecOutputFormat::Text)
            .await
            .expect_err("zero specs examined is not a clean drift report");
        assert!(err.to_string().contains("no specs found"), "unexpected: {err}");
    }

    #[tokio::test]
    async fn test_drift_missing_roadmap_is_an_error_not_a_measurement() {
        let dir = tempfile::tempdir().unwrap();
        write_spec(dir.path());
        let roadmap = dir.path().join("no-such-roadmap.yaml");
        let err = handle_spec_drift(dir.path(), &roadmap, SpecOutputFormat::Text)
            .await
            .expect_err("an unreadable roadmap must not be reported as 'not in roadmap'");
        assert!(err.to_string().contains("roadmap not found"), "unexpected: {err}");
    }
}
