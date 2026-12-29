/// Handle work add command (CRUD: Create)
///
/// FLOW-03 (#1440): refuses an untriaged ticket — no `--priority`, no kind, or
/// no `--epic` — before anything is written, then links the ticket's issue
/// under the epic on GitHub, then writes the row carrying `epic:`, the
/// priority and a `kind:` label. Contract: `pmat-work-add-triaged-v1`.
#[provable_contracts_macros::contract("pmat-work-add-triaged-v1.yaml", equation = "refuse_untriaged")]
pub async fn handle_work_add(
    title: String,
    description: Option<String>,
    triage: WorkAddTriage,
    tags: Option<String>,
    path: Option<PathBuf>,
    create_github: bool,
    level: Option<String>,
    explicit_id: Option<String>,
    github_issue: Option<u64>,
    sequential_id: bool,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let links = work_add_triage::GhCli::new(&project_path);
    let triaged = work_add_triage::gate(&triage, tags.as_deref(), github_issue, &links)?;
    refuse_taken_id(&project_path, triaged.child)?;
    guard_ghc_001(&project_path, &title, &triaged)?;
    // FLOW-OWNER-001 D5: a ticket under the pass mark is refused before the link or the row.
    let facts = work_add_triage::EpicLinks::issue(&links, triaged.child)?;
    crate::services::ticket_quality::rubric::refuse_low_score(
        &work_add_triage::rubric_ticket(&facts, &title),
        crate::services::ticket_quality::rubric::PASS_MARK,
    )?;
    if work_add_triage::ensure_linked(&triaged, &links)? {
        println!("linked #{} under epic #{}", triaged.child, triaged.epic);
    }
    let tags = work_add_triage::tags_with_kind(tags.as_deref(), triaged.kind);
    let derived = work_add_triage::derive_from_body(&facts.body);
    for (field, missing) in [
        ("spec", derived.spec.is_none()),
        ("acceptance_criteria", derived.acceptance.is_empty()),
    ] {
        if missing {
            eprintln!(
                "note: {field} not derived: issue #{} names none (#1414)",
                triaged.child
            );
        }
    }
    add_ticket_row_derived(
        title,
        description,
        triaged.priority,
        Some(tags),
        Some(project_path),
        create_github,
        level,
        explicit_id,
        github_issue,
        sequential_id,
        Some(triaged.epic),
        derived,
    )
    .await
}

/// GHC-001 (OUT-204): R1 (repo at its open-issue cap) and R3 (a milestone or an epic) refuse;
/// R5 (an open ticket already fits the title) only warns on stderr (OUT-281), judged from the open issues read
/// through GraphQL, before the epic link or the row is written. Policy:
/// `.pmat/github-comply.toml`. There is no bypass flag; an unreadable repo refuses.
fn guard_ghc_001(
    project_path: &Path,
    title: &str,
    triaged: &work_add_triage::Triaged,
) -> Result<()> {
    use crate::services::github_comply::{source, Policy};
    let repo = source::current_repo(project_path)?;
    let policy = Policy::load(project_path, &repo)?;
    let advisory = source::guard_filing(
        &source::GhGraphql,
        &repo,
        &policy,
        title,
        triaged.child,
        triaged.epic,
    )?;
    if let Some(note) = advisory {
        eprintln!("{note}");
    }
    Ok(())
}

/// Refuse, before GitHub is written to, an issue whose ticket already exists —
/// the row write would refuse it anyway, after the link was made.
fn refuse_taken_id(project_path: &Path, issue: u64) -> Result<()> {
    let id = authority_ticket_id(Some(issue), None)?;
    let roadmap = open_existing_roadmap(project_path)?.load()?;
    if roadmap.roadmap.iter().any(|i| i.id == id) {
        anyhow::bail!("refused: {id} already exists — nothing was linked or written");
    }
    Ok(())
}


/// [`add_ticket_row`] plus what the issue body stated (#1414): `spec:` and
/// `acceptance_criteria:` come from it; `--description` is the fallback criterion.
pub async fn add_ticket_row_derived(
    title: String,
    description: Option<String>,
    priority: crate::cli::commands::WorkPriority,
    tags: Option<String>,
    path: Option<PathBuf>,
    create_github: bool,
    level: Option<String>,
    explicit_id: Option<String>,
    github_issue: Option<u64>,
    sequential_id: bool,
    epic: Option<u64>,
    derived: work_add_triage::Derived,
) -> Result<()> {
    let claimed = level
        .as_deref()
        .map(crate::cli::handlers::work_contract::parse_level_arg)
        .transpose()?;
    use crate::cli::colors as c;
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let service = open_existing_roadmap(&project_path)?;

    // Everything about the item except its id, which only the allocator may
    // decide.
    let now = jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
    let item_priority = priority.to_roadmap_priority();
    let item_title = title.clone();
    let acceptance_criteria = if derived.acceptance.is_empty() {
        description
            .as_ref()
            .map(|d| vec![d.clone()])
            .unwrap_or_default()
    } else {
        derived.acceptance
    };
    let spec = derived.spec.map(PathBuf::from);
    let labels = ticket_labels(tags.as_deref(), claimed);

    // PMAT-673 (#1193, #1169): mint the id and write the item under ONE
    // exclusive lock. This used to be `generate_next_id(&service.load()?)`
    // followed by `upsert_item`, with the lock released in between: two
    // processes minted the same id and the second silently replaced the first
    // ticket.
    let build = move |id: String| crate::models::roadmap::RoadmapItem {
        release: None,
        epic,
        id,
        github_issue,
        item_type: crate::models::roadmap::ItemType::Task,
        title: item_title,
        status: crate::models::roadmap::ItemStatus::Planned,
        priority: item_priority,
        assigned_to: None,
        created: now.clone(),
        updated: now,
        spec,
        acceptance_criteria,
        phases: vec![],
        subtasks: vec![],
        estimated_effort: None,
        labels,
        notes: None,
    };
    // #1240, operator decision 2026-09-09: the sequential allocator is REFUSED.
    // `max(id) + 1` is derived from state one branch can see, so two agents
    // working at once compute the same answer and the merge deletes one of the
    // two tickets. Leaving it as a silent default meant the unsafe path was
    // still the one anyone got by typing the obvious command.
    //
    // `add_item_with_next_id` is kept, not deleted: `work init` and the tests
    // that pin PMAT-673/676/680 still exercise it, and it is the thing whose
    // behaviour those tickets describe.
    if sequential_id {
        // The explicit opt-in. `build` is consumed here, so this branch returns
        // the id and the common reporting below is reached the same way.
        let next_id = service.add_item_with_next_id(build)?;
        report_created(&next_id, &title, priority, description.as_deref(), tags.as_deref());
        return Ok(());
    }
    let id = authority_ticket_id(github_issue, explicit_id.as_deref())?;
    let next_id = service.add_item_with_id(&id, build)?;

    report_created(&next_id, &title, priority, description.as_deref(), tags.as_deref());

    if let Some(n) = github_issue {
        println!(
            "   {} #{n} (the id was derived from it, so it cannot collide — #1240)",
            c::label("GitHub issue:")
        );
    }

    // Create GitHub issue if requested
    if create_github {
        println!();
        println!("{}", c::warn("GitHub issue creation not yet implemented. Use 'pmat work sync' after creating the ticket."));
    }

    Ok(())
}

/// Open the roadmap under `project_path`, refusing when there is none.
fn open_existing_roadmap(project_path: &Path) -> Result<RoadmapService> {
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);

    // Validate roadmap exists
    if !service.exists() {
        anyhow::bail!(
            "No roadmap found at {}. Run 'pmat work init' first.",
            roadmap_path.display()
        );
    }
    Ok(service)
}

/// The labels a new ticket carries: the comma-separated `--tags`, plus the
/// claimed `--level` as its single `level:<L>` label.
fn ticket_labels(
    tags: Option<&str>,
    claimed: Option<crate::cli::handlers::work_verification_level::VerificationLevel>,
) -> Vec<String> {
    let mut labels: Vec<String> = tags
        .map(|t| t.split(',').map(|s| s.trim().to_string()).collect())
        .unwrap_or_default();
    // #1186: `--level` is recorded as a `level:<L>` label until `work start`
    // writes the contract, which reads it back.
    if let Some(lv) = claimed {
        labels.retain(|l| !l.starts_with("level:"));
        labels.push(format!("level:{lv}"));
    }
    labels
}

/// The id for a ticket minted without the sequential allocator: derived from
/// `--github-issue`, else the caller's `--id`, else a refusal.
///
/// #1240, ask 1: the id space is collision-proof exactly when the number
/// comes from an authority both branches must go through. A GitHub issue
/// number is one — GitHub allocates it centrally, so two agents cannot be
/// handed the same one whatever either can see of the other. `max(id) + 1`
/// has the opposite property: both branches read the same roadmap, both
/// compute the same answer, and the merge deletes one of the two tickets.
///
/// Order matters. `--github-issue` derives the id, `--id` takes one the
/// caller already allocated, and only with neither is the sequential
/// allocator consulted — the unsafe-in-parallel path is now the fallback
/// rather than the default.
///
/// `{n:03}` is not cosmetic: the allocator mints `PMAT-{next:03}`
/// (roadmap_service_operations.rs), so an unpadded `PMAT-2` would be a
/// DIFFERENT id from the existing `PMAT-002` — two rows that read as the same
/// ticket, which is the hazard this whole flag exists to remove. Issue numbers
/// past 999 are unaffected; the padding only binds below 100.
fn authority_ticket_id(github_issue: Option<u64>, explicit_id: Option<&str>) -> Result<String> {
    let derived = github_issue.map(|n| format!("PMAT-{n:03}"));
    let Some(id) = derived.as_deref().or(explicit_id) else {
        anyhow::bail!(
            "refusing to mint a ticket id from `max(id) + 1`.\n\n\
             That number comes from what THIS branch can see, so two agents \
             working at once both compute it, both are right locally, and the \
             merge keeps one entry per id — silently deleting one of the two \
             tickets while its DAG rows, receipt filenames, commit trailers and \
             PR body go on citing that id (#1240).\n\n\
             Pass one of:\n  \
             --github-issue <N>   derive the id from the issue number. GitHub \
             allocates those centrally, so two agents cannot be handed the same \
             one. This is the path to prefer.\n  \
             --id <ID>            an id you allocated deliberately from some \
             other authority."
        )
    };
    Ok(id.to_string())
}

/// Resolve `--status` into the one status it names.
///
/// The whole alias vocabulary lives in `ItemStatus::from_string`, which is also
/// what `work list-statuses` prints; going through it is what keeps the filter
/// and the advertised aliases from drifting apart. An unparseable value is an
/// error — returning "no items" for a status nobody can spell is the failure
/// mode this replaced.
fn parse_status_filter(status: Option<&str>) -> Result<Option<crate::models::roadmap::ItemStatus>> {
    match status {
        Some(s) => crate::models::roadmap::ItemStatus::from_string(s)
            .map(Some)
            .map_err(|e| anyhow::anyhow!("{e}")),
        None => Ok(None),
    }
}

/// Handle work list command (CRUD: Read - simple list)
///
/// Lists all work tickets with optional filtering.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_list(
    status: Option<String>,
    priority: Option<crate::cli::commands::WorkPriority>,
    count_only: bool,
    path: Option<PathBuf>,
) -> Result<()> {
    use crate::cli::colors as c;
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);

    if !service.exists() {
        anyhow::bail!(
            "No roadmap found at {}. Run 'pmat work init' first.",
            roadmap_path.display()
        );
    }

    let roadmap = service.load()?;

    // `--status` used to be matched with `format!("{:?}", item.status)
    // .to_lowercase().contains(&s.to_lowercase())` — a Debug-string substring
    // test. Every alias `work list-statuses` advertises (done/finished/closed,
    // in-progress/wip, todo/open/pending) therefore matched nothing and
    // returned an empty list, indistinguishable from "no work in that state".
    // `ItemStatus::from_string` already implements the whole advertised alias
    // vocabulary; parse once, compare exactly, and reject an unknown value
    // instead of silently returning zero rows.
    let status_filter = parse_status_filter(status.as_deref())?;

    // Filter items
    let items: Vec<_> = roadmap
        .roadmap
        .iter()
        .filter(|item| {
            // Filter by status if specified
            if let Some(ref wanted) = status_filter {
                if item.status != *wanted {
                    return false;
                }
            }
            // Filter by priority if specified
            if let Some(ref p) = priority {
                let roadmap_priority = p.to_roadmap_priority();
                if item.priority != roadmap_priority {
                    return false;
                }
            }
            true
        })
        .collect();

    if count_only {
        println!("{}", items.len());
        return Ok(());
    }

    if items.is_empty() {
        println!("{}", c::dim("No tickets found matching criteria."));
        return Ok(());
    }

    // Print header
    println!(
        "{}{:<12} {:<12} {:<10} TITLE{}",
        c::BOLD, "ID", "STATUS", "PRIORITY", c::RESET
    );
    println!("{}", c::separator());

    // Print items
    for item in items {
        let status_str = format!("{:?}", item.status).to_lowercase();
        let priority_str = format!("{:?}", item.priority).to_lowercase();
        let title_truncated = if item.title.len() > 40 {
            format!("{}...", item.title.get(..37).unwrap_or(&item.title))
        } else {
            item.title.clone()
        };
        println!(
            "{}{:<12}{} {:<12} {:<10} {}",
            c::CYAN, item.id, c::RESET, status_str, priority_str, title_truncated
        );
    }

    Ok(())
}

/// Handle work edit command (CRUD: Update)
///
/// Edits an existing work ticket.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_edit(
    id: String,
    title: Option<String>,
    description: Option<String>,
    priority: Option<crate::cli::commands::WorkPriority>,
    status: Option<String>,
    tags: Option<String>,
    path: Option<PathBuf>,
    level: Option<String>,
    implements: Vec<String>,
    notes: Option<String>,
) -> Result<()> {
    use crate::cli::colors as c;
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);

    if !service.exists() {
        anyhow::bail!(
            "No roadmap found at {}. Run 'pmat work init' first.",
            roadmap_path.display()
        );
    }

    // Find the item (with fuzzy matching)
    let item = find_item_fuzzy(&service, &id)?;
    let mut updated_item = item.clone();
    let mut changes = vec![];

    // Apply changes
    if let Some(new_title) = title {
        updated_item.title = new_title.clone();
        changes.push(format!("title: {}", new_title));
    }

    if let Some(desc) = description {
        updated_item.acceptance_criteria = vec![desc.clone()];
        changes.push(format!("description: {}", desc));
    }

    if let Some(p) = priority {
        updated_item.priority = p.to_roadmap_priority();
        changes.push(format!("priority: {:?}", p));
    }

    if let Some(s) = status {
        let new_status = crate::models::roadmap::ItemStatus::from_string(&s)
            .map_err(|e| anyhow::anyhow!("Invalid status '{}': {}", s, e))?;
        // DBC §work_lifecycle: Validate state transition via adjacency matrix
        if !updated_item.status.can_transition_to(new_status) {
            anyhow::bail!(
                "Invalid transition: {} → {}. See work-dbc-v1.yaml §work_lifecycle for valid transitions.",
                updated_item.status.display_name(),
                new_status.display_name(),
            );
        }
        updated_item.status = new_status;
        changes.push(format!("status: {}", s));
    }

    if let Some(t) = tags {
        updated_item.labels = t.split(',').map(|s| s.trim().to_string()).collect();
        changes.push(format!("labels: {}", t));
    }

    // PMAT-900001: `notes:` had no writer, so a cross-reference could only
    // replace the acceptance criteria through --description.
    if let Some(n) = notes {
        updated_item.notes = Some(n.clone());
        changes.push(format!("notes: {}", n));
    }

    // #1186: the claim and the bindings live on the contract, which exists once the
    // ticket was started; both may change while InProgress — start is one-shot.
    if level.is_some() || !implements.is_empty() {
        changes.extend(rebind_contract(&project_path, &item.id, level.as_deref(), &implements)?);
    }
    if changes.is_empty() {
        println!("{}", c::warn("No changes specified. Use --title, --description, --priority, --status, --tags, --notes, --level, or --implements."));
        return Ok(());
    }

    // Update timestamp
    updated_item.updated = jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();

    // Save. PMAT-679 (#1193, #1169): by replacing THIS ROW'S raw text, under
    // the write lock, after the PMAT-676 (#1199) check that refuses a roadmap
    // `pmat work validate` rejects. `edit` used to save the whole serde model
    // over the file, so editing one title rewrote every line: comments,
    // unknown keys, flow-style rows and block scalars belonging to rows nobody
    // edited were reformatted or dropped, and every concurrent branch
    // conflicted on the roadmap.
    service.replace_item_raw(&item.id, &updated_item)?;

    println!("{}", c::pass(&format!("Updated ticket: {}", c::path(&item.id))));
    for change in changes {
        println!("   {}", change);
    }

    Ok(())
}

/// Handle work delete command (CRUD: Delete)
///
/// Deletes a work ticket from roadmap.yaml.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_delete(id: String, force: bool, path: Option<PathBuf>) -> Result<()> {
    use crate::cli::colors as c;
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);

    if !service.exists() {
        anyhow::bail!(
            "No roadmap found at {}. Run 'pmat work init' first.",
            roadmap_path.display()
        );
    }

    // Find the item (with fuzzy matching)
    let item = find_item_fuzzy(&service, &id)?;

    // Confirm deletion unless --force
    if !force {
        println!("{}", c::subheader("About to delete ticket:"));
        println!("  {} {}", c::label("ID:"), c::path(&item.id));
        println!("  {} {}", c::label("Title:"), item.title);
        println!("  {} {:?}", c::label("Status:"), item.status);
        println!();
        println!("{}", c::warn("Use --force to skip this confirmation."));
        return Ok(());
    }

    // Delete
    service.remove_item(&item.id)?;
    println!("🗑️  Deleted ticket: {} - {}", c::path(&item.id), item.title);

    Ok(())
}

#[cfg(test)]
mod status_filter_tests {
    use super::parse_status_filter;
    use crate::models::roadmap::ItemStatus;

    /// `work list --status done` returned 0 items while `--status completed`
    /// returned 169: the filter was a Debug-string substring test, so none of
    /// the aliases `work list-statuses` documents ever matched.
    #[test]
    fn every_documented_alias_resolves_to_its_canonical_status() {
        let cases = [
            ("completed", ItemStatus::Completed),
            ("done", ItemStatus::Completed),
            ("finished", ItemStatus::Completed),
            ("closed", ItemStatus::Completed),
            ("inprogress", ItemStatus::InProgress),
            ("In-Progress", ItemStatus::InProgress),
            ("in_progress", ItemStatus::InProgress),
            ("InProgress", ItemStatus::InProgress),
            ("wip", ItemStatus::InProgress),
            ("planned", ItemStatus::Planned),
            ("todo", ItemStatus::Planned),
            ("open", ItemStatus::Planned),
            ("pending", ItemStatus::Planned),
        ];

        for (input, expected) in cases {
            assert_eq!(
                parse_status_filter(Some(input)).expect("documented alias must parse"),
                Some(expected),
                "--status {input} must select {expected:?}"
            );
        }
    }

    /// The alias table itself is the contract; walk it rather than a copy.
    #[test]
    fn the_whole_status_table_is_filterable() {
        for &(canonical, aliases, _) in ItemStatus::STATUS_TABLE {
            let expected = ItemStatus::from_string(canonical).expect("canonical parses");
            for alias in aliases.split(',').map(str::trim).filter(|a| !a.is_empty()) {
                assert_eq!(
                    parse_status_filter(Some(alias)).expect("table alias must parse"),
                    Some(expected),
                    "--status {alias} must select {canonical}"
                );
            }
        }
    }

    /// A status nobody can spell must say so, not quietly return zero rows.
    #[test]
    fn an_unknown_status_is_an_error() {
        let err = parse_status_filter(Some("definitely-not-a-status"))
            .expect_err("an unknown --status must be rejected");
        assert!(err.to_string().contains("unknown status"), "{err}");
    }

    #[test]
    fn no_status_means_no_filter() {
        assert_eq!(parse_status_filter(None).expect("no filter"), None);
    }
}

/// Apply `--level` / `--implements` from `work edit` to the ticket's contract.
/// Returns the change lines to print. Refuses when no contract exists (the
/// ticket was never started), an unknown equation, or a malformed level.
fn rebind_contract(
    project_path: &Path,
    id: &str,
    level: Option<&str>,
    implements: &[String],
) -> Result<Vec<String>> {
    use crate::cli::handlers::work_contract::{parse_level_arg, WorkContract};
    use crate::cli::handlers::work_verification_level::VerificationLevel;
    if !WorkContract::exists(project_path, id) {
        anyhow::bail!(
            "'{id}' has no contract yet: run `pmat work start {id}` first (--level and --implements act on the contract)"
        );
    }
    let mut contract = WorkContract::load(project_path, id)?;
    let mut changes = Vec::new();
    if !implements.is_empty() {
        let new = crate::cli::handlers::work_contract_binding::resolve_all(project_path, implements)?;
        let mut added = 0usize;
        for b in new {
            if contract.implements.iter().any(|e| e.key() == b.key()) {
                continue;
            }
            changes.push(format!(
                "bound: {} (sha: {}...)",
                b.key(),
                &b.sha[..b.sha.len().min(12)]
            ));
            contract.implements.push(b);
            added += 1;
        }
        if added > 0 && level.is_none() && contract.verification_level < VerificationLevel::L2 {
            contract.verification_level = VerificationLevel::L2;
            changes.push("verification_level: L2 (bound)".to_string());
        }
    }
    if let Some(raw) = level {
        let lv = parse_level_arg(raw)?;
        contract.verification_level = lv;
        changes.push(format!("verification_level: {lv}"));
    }
    contract.save(project_path)?;
    Ok(changes)
}

/// What `work add` prints once a row has landed, whichever path minted the id.
fn report_created(
    id: &str,
    title: &str,
    priority: crate::cli::commands::WorkPriority,
    description: Option<&str>,
    tags: Option<&str>,
) {
    use crate::cli::colors as c;
    println!("{}", c::pass(&format!("Created ticket: {}", c::path(id))));
    println!("   {} {}", c::label("Title:"), title);
    println!("   {} {:?}", c::label("Priority:"), priority);
    if let Some(desc) = description {
        println!("   {} {}", c::label("Description:"), desc);
    }
    if let Some(t) = tags {
        println!("   {} {}", c::label("Tags:"), t);
    }
}

/// Write one ticket row: mint the id and append the row (or its fragment).
/// No triage — [`handle_work_add`] is the gate; the allocator tests call this
/// directly because they pin the allocator, not the gate.
#[cfg(test)]
pub async fn add_ticket_row(
    title: String,
    description: Option<String>,
    priority: crate::cli::commands::WorkPriority,
    tags: Option<String>,
    path: Option<PathBuf>,
    create_github: bool,
    level: Option<String>,
    explicit_id: Option<String>,
    github_issue: Option<u64>,
    sequential_id: bool,
    epic: Option<u64>,
) -> Result<()> {
    add_ticket_row_derived(
        title,
        description,
        priority,
        tags,
        path,
        create_github,
        level,
        explicit_id,
        github_issue,
        sequential_id,
        epic,
        work_add_triage::Derived::default(),
    )
    .await
}

