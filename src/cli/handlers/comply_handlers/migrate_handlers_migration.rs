// Migration, diff, and update handlers for comply subcommands.
//
// This file is include!()'d into migrate_handlers.rs scope,
// which itself is include!()'d into comply_handlers/mod.rs.
// No `use` imports or `#!` inner attributes allowed.

/// Copy the files a command is about to change to a new folder below `.pmat/backup/`.
/// Returns the folder, or `None` when there is nothing to save.
fn back_up(project_path: &Path, files: &[&str]) -> Result<Option<std::path::PathBuf>> {
    let files: Vec<_> = files.iter().map(|file| project_path.join(file)).collect();
    if !files.iter().any(|file| file.exists()) {
        return Ok(None);
    }
    // `.pmat/` first, so it gets its ignore rule (#1070) before the backup
    // subdirectory appears inside it.
    let backups = crate::utils::pmat_cache_dir::ensure_cache_dir(project_path).join("backup");
    fs::create_dir_all(&backups)?;
    // Numbered, so an earlier backup is never overwritten.
    let mut n = 1;
    let folder = loop {
        let folder = backups.join(n.to_string());
        match fs::create_dir(&folder) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            created => break created.map(|()| folder)?,
        }
    };
    for file in files.iter().filter(|file| file.exists()) {
        fs::copy(file, folder.join(file.file_name().unwrap_or_default()))?;
    }
    Ok(Some(folder))
}

/// Migrate project to latest PMAT standards
async fn handle_migrate(
    project_path: &Path,
    target_version: Option<&str>,
    dry_run: bool,
    no_backup: bool,
    force: bool,
) -> Result<()> {
    use crate::cli::colors as c;

    let target = target_version.unwrap_or(PMAT_VERSION);
    crate::status_println!("{}", c::header(&format!("Migrating project to PMAT v{}", target)));

    if dry_run {
        crate::status_println!("{}\n", c::dim("(dry-run mode - no changes will be made)"));
    }

    // #939: read, never create. This line used to call
    // `load_or_create_project_config`, which materialises
    // `.pmat/project.toml` when absent — so `comply migrate --dry-run`, whose
    // own banner says "no changes will be made", left a new `.pmat/` directory
    // behind on a pristine tree. Measured: `.pmat/project.toml` appeared after
    // a single `--dry-run` on a 2-file crate. Writing that file is
    // `pmat comply init`'s job; a migration writes it below, and only when it
    // is really migrating.
    let config = read_project_config(project_path)?;
    let current_version = &config.pmat.version;

    crate::status_println!("{} {}", c::label("Current version:"), current_version);
    crate::status_println!("{} {}\n", c::label("Target version: "), target);

    let breaking_changes = get_breaking_changes_since(current_version);
    if !breaking_changes.is_empty() && !force {
        println!(
            "{}",
            c::warn(&format!("{} breaking changes detected:", breaking_changes.len()))
        );
        for change in &breaking_changes {
            println!("  - v{}: {}", change.version, change.description);
        }
        println!("\nUse --force to proceed anyway\n");
        if !force {
            return Ok(());
        }
    }

    if !no_backup && !dry_run {
        if let Some(backup) = back_up(project_path, &[".pmat/project.toml", ".gitignore"])? {
            crate::status_println!("{} {}", c::pass("Created backup at:"), c::path(&backup.display().to_string()));
        }
    }

    let migrations = vec![
        (
            "Update project.toml version",
            migrate_project_version(project_path, target, dry_run),
        ),
        ("Update gitignore", migrate_gitignore(project_path, dry_run)),
    ];

    let mut failed = 0;
    crate::status_println!("\n{}", c::label("Migration steps:"));
    for (name, result) in migrations {
        match result {
            Ok(true) => crate::status_println!("  {}", c::pass(name)),
            Ok(false) => crate::status_println!("  {}", c::skip(&format!("{} (no changes needed)", name))),
            Err(e) => {
                failed += 1;
                println!("  {}", c::fail(&format!("{} - {}", name, e)));
            }
        }
    }

    // Update hooks (async operation)
    let hooks = update_project_hooks(project_path, dry_run).await;
    match &hooks {
        Ok(HookUpdate::Updated) => crate::status_println!("  {}", c::pass("Update git hooks")),
        Ok(HookUpdate::UpToDate) => {
            crate::status_println!("  {}", c::skip("Update git hooks (no changes needed)"));
        }
        Ok(HookUpdate::Kept) => {
            println!("  {}", c::warn(&format!("Update git hooks - {PRE_COMMIT_KEPT}")));
        }
        Ok(HookUpdate::NoRepository) => {
            crate::status_println!("  {}", c::skip("Update git hooks (not the root of a git repository)"));
        }
        Err(e) => {
            failed += 1;
            println!("  {}", c::fail(&format!("Update git hooks - {e:#}")));
        }
    }

    if failed > 0 {
        anyhow::bail!("{failed} migration step(s) failed");
    }
    if dry_run {
        crate::status_println!("\n{}", c::dim("(dry-run complete - no changes were made)"));
    } else if matches!(hooks, Ok(HookUpdate::Kept)) {
        println!("\n{}", c::warn("Migration complete, except for the git hooks"));
    } else {
        crate::status_println!("\n{}", c::pass("Migration complete!"));
    }

    Ok(())
}

/// Show changelog between versions
async fn handle_diff(
    project_path: &Path,
    from_version: Option<&str>,
    to_version: Option<&str>,
    breaking_only: bool,
) -> Result<()> {
    use crate::cli::colors as c;

    // #939: `comply diff` prints a changelog. It has no business creating
    // `.pmat/project.toml` in the tree it is describing.
    let config = read_project_config(project_path)?;
    let from = from_version.unwrap_or(&config.pmat.version);
    let to = to_version.unwrap_or(PMAT_VERSION);

    crate::status_println!("{}\n", c::header(&format!("PMAT Changelog: v{} \u{2192} v{}", from, to)));

    let changes = get_changelog_entries(from, to);

    if breaking_only {
        println!("{}\n", c::warn("Breaking Changes Only:"));
        let breaking: Vec<_> = changes.iter().filter(|c| c.breaking).collect();
        if breaking.is_empty() {
            println!("  {}", c::dim("No breaking changes between these versions."));
        } else {
            for entry in breaking {
                println!(
                    "  {}[BREAKING]{} v{}: {}",
                    c::BOLD_RED, c::RESET,
                    entry.version, entry.description
                );
            }
        }
    } else {
        for entry in &changes {
            if entry.breaking {
                println!(
                    "  {}[BREAKING]{} v{}: {}",
                    c::BOLD_RED, c::RESET,
                    entry.version, entry.description
                );
            } else {
                println!(
                    "  {}[FEATURE]{} v{}: {}",
                    c::BOLD_GREEN, c::RESET,
                    entry.version, entry.description
                );
            }
        }
    }

    Ok(())
}

/// Update hooks and configs
async fn handle_update(
    project_path: &Path,
    update_hooks: bool,
    update_config: bool,
    dry_run: bool,
) -> Result<()> {
    use crate::cli::colors as c;

    let update_both = !update_hooks && !update_config;

    if dry_run {
        crate::status_println!("{}\n", c::dim("(dry-run mode - no changes will be made)"));
    }

    let mut hooks = Ok(HookUpdate::UpToDate);
    if update_hooks || update_both {
        crate::status_println!("{}", c::label("Updating hooks..."));
        hooks = update_project_hooks(project_path, dry_run).await;
        match &hooks {
            Ok(HookUpdate::Updated) => {
                crate::status_println!("  {}", c::pass("Hooks updated to latest templates"));
            }
            Ok(HookUpdate::UpToDate) => {
                crate::status_println!("  {}", c::skip("Hooks already up to date"));
            }
            Ok(HookUpdate::Kept) => {
                println!("  {}", c::warn(&format!("Hooks not updated: {PRE_COMMIT_KEPT}")));
            }
            Ok(HookUpdate::NoRepository) => {
                println!("  {}", c::warn("Hooks not updated: this is not the root of a git repository"));
            }
            Err(e) => println!("  {}", c::fail(&format!("Hooks not updated: {e:#}"))),
        }
    }

    if update_config || update_both {
        crate::status_println!("{}", c::label("Updating config..."));
        if update_project_config(project_path, dry_run)? {
            crate::status_println!("  {}", c::pass(&format!("Config updated to v{}", PMAT_VERSION)));
        } else {
            crate::status_println!("  {}", c::skip("Config already up to date"));
        }
    }

    // `--hooks` asks for the hooks, so that one was kept is no success then.
    if matches!(hooks?, HookUpdate::Kept | HookUpdate::NoRepository) && update_hooks {
        anyhow::bail!("the hooks were not updated");
    }
    Ok(())
}
