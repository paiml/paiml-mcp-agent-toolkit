// ── Suggest-rename mode ─────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub(super) fn handle_suggest_rename_mode(
    index: &AgentContextIndex,
    project_path: &std::path::Path,
    format: &QueryOutputFormat,
    path_pattern: &Option<String>,
    limit: usize,
    quiet: bool,
    apply: bool,
    fail_on_empty: bool,
    query: &str,
) -> anyhow::Result<()> {
    let path_filter = path_pattern.as_deref();
    let mut suggestions = suggest_renames(index, path_filter);

    // Filter out NoSignal entries (no useful suggestion)
    suggestions.retain(|s| s.signal != RenameSignal::NoSignal);

    if suggestions.len() > limit {
        suggestions.truncate(limit);
    }

    if !quiet {
        eprintln!(
            "Found {} _part_ files with rename suggestions",
            suggestions.len()
        );
    }

    match format {
        QueryOutputFormat::Json => {
            print_suggest_rename_json(&suggestions);
        }
        QueryOutputFormat::Markdown => {
            print_suggest_rename_markdown(&suggestions);
        }
        _ => {
            print_suggest_rename_text(&suggestions);
        }
    }

    if apply {
        execute_renames(&suggestions, project_path)?;
    }

    // A hit is a printed rename suggestion (`--fail-on-empty`, #2225).
    super::fail_on_empty_verdict(fail_on_empty, !suggestions.is_empty(), query)
}

fn print_suggest_rename_text(suggestions: &[RenameSuggestion]) {
    println!(
        "\n{BOLD}Rename Suggestions{RESET} ({} _part_ files found)\n",
        suggestions.len()
    );

    for (i, s) in suggestions.iter().enumerate() {
        let conf_color = if s.confidence >= 0.90 {
            BRIGHT_GREEN
        } else if s.confidence >= 0.70 {
            GREEN
        } else if s.confidence >= 0.50 {
            YELLOW
        } else {
            DIM
        };

        println!(
            "  {BOLD}{:>3}.{RESET} {conf_color}[{:.2}]{RESET} {DIM_CYAN}{}{RESET} -> {CYAN}{}{RESET}",
            i + 1,
            s.confidence,
            s.current_path,
            s.suggested_name
        );
        println!(
            "       {DIM}Signal: {signal:?} ({reasoning}) | {count} definitions{RESET}",
            signal = s.signal,
            reasoning = s.reasoning,
            count = s.definition_count
        );
        if let Some(ref parent) = s.parent_file {
            println!(
                "       {DIM}Parent: {parent} ({pattern}){RESET}",
                pattern = s.inclusion_pattern.as_deref().unwrap_or("unknown")
            );
        }
        println!();
    }
}

fn print_suggest_rename_json(suggestions: &[RenameSuggestion]) {
    match serde_json::to_string_pretty(suggestions) {
        Ok(json) => println!("{json}"),
        Err(e) => eprintln!("JSON serialization error: {e}"),
    }
}

fn print_suggest_rename_markdown(suggestions: &[RenameSuggestion]) {
    println!("# Rename Suggestions\n");
    println!("| # | Confidence | Current Path | Suggested Name | Signal | Definitions |");
    println!("|---|-----------|-------------|----------------|--------|-------------|");
    for (i, s) in suggestions.iter().enumerate() {
        println!(
            "| {} | {:.2} | `{}` | `{}` | {:?} | {} |",
            i + 1,
            s.confidence,
            s.current_path,
            s.suggested_name,
            s.signal,
            s.definition_count
        );
    }
}

fn execute_renames(
    suggestions: &[RenameSuggestion],
    project_path: &std::path::Path,
) -> anyhow::Result<()> {
    let applicable: Vec<&RenameSuggestion> = suggestions
        .iter()
        .filter(|s| s.confidence >= 0.70 && s.signal != RenameSignal::NoSignal)
        .collect();

    if applicable.is_empty() {
        eprintln!("{YELLOW}No suggestions with confidence >= 0.70 to apply{RESET}");
        return Ok(());
    }

    eprintln!("\n{BOLD}Applying {} renames...{RESET}\n", applicable.len());

    let mut success_count = 0;
    for s in &applicable {
        let old_path = project_path.join(&s.current_path);
        match rename_included_file(project_path, &old_path, &s.suggested_name) {
            Ok(updated) => {
                eprintln!(
                    "  {GREEN}Renamed{RESET} {} -> {}, updated {updated} file(s)",
                    s.current_path, s.suggested_name
                );
                success_count += 1;
            }
            Err(e) => eprintln!("  {RED}Not renamed{RESET} {}: {e:#}", s.current_path),
        }
    }

    eprintln!(
        "\n{BOLD}Done:{RESET} {success_count}/{} renames applied",
        applicable.len()
    );

    if success_count > 0 {
        eprintln!("{DIM}Run `cargo check` to verify the renames compile correctly{RESET}");
    }
    if success_count < applicable.len() {
        anyhow::bail!("{} rename(s) failed", applicable.len() - success_count);
    }

    Ok(())
}

/// Rename a file with `git mv` and update every `include!` of it. Returns how many files name
/// it. A file that none includes is a module, and its name is part of the code.
fn rename_included_file(
    project_path: &std::path::Path,
    old: &std::path::Path,
    new_name: &str,
) -> anyhow::Result<usize> {
    let new = old.with_file_name(new_name);
    if new.symlink_metadata().is_ok() {
        anyhow::bail!("{new_name} exists already");
    }
    let old = old.canonicalize()?;
    let skipped = ["target", ".git", ".pmat", "node_modules"];
    let updates: Vec<_> = walkdir::WalkDir::new(project_path)
        .into_iter()
        .filter_entry(|e| !skipped.iter().any(|dir| e.file_name() == *dir))
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "rs"))
        .filter_map(|e| {
            let text = std::fs::read_to_string(e.path()).ok()?;
            let updated = rename_in_strings(e.path(), &text, &old, new_name)?;
            Some((e.into_path(), updated))
        })
        .collect();
    if updates.is_empty() {
        anyhow::bail!("no include!() names it");
    }

    let git = std::process::Command::new("git")
        .arg("mv")
        .args([&old, &new])
        .current_dir(project_path)
        .output()?;
    if !git.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&git.stderr).trim());
    }
    for (path, text) in &updates {
        // The file that was renamed may name itself.
        let path = if path.exists() { path } else { &new };
        std::fs::write(path, text)?;
    }
    Ok(updates.len())
}

/// The text of `file` with a new name in each string that is the path of `old`.
fn rename_in_strings(
    file: &std::path::Path,
    text: &str,
    old: &std::path::Path,
    new_name: &str,
) -> Option<String> {
    let (dir, old_name) = (file.parent()?, old.file_name()?.to_str()?);
    let mut found = false;
    let parts: Vec<_> = text
        .split('"')
        .map(|part| match part.strip_suffix(old_name) {
            Some(folder) if dir.join(part).canonicalize().is_ok_and(|path| path == old) => {
                found = true;
                format!("{folder}{new_name}")
            }
            _ => part.to_string(),
        })
        .collect();
    found.then(|| parts.join("\""))
}

#[cfg(test)]
mod rename_tests {
    use super::*;

    fn git(dir: &std::path::Path, args: &[&str]) {
        let git = std::process::Command::new("git").args(args).current_dir(dir).output();
        assert!(git.expect("git").status.success(), "git {args:?}");
    }

    /// GH-2710: the file was renamed, and `include!("old.rs")` stayed.
    #[test]
    fn a_renamed_file_is_renamed_where_it_is_included() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (root, src) = (dir.path(), dir.path().join("src/sub"));
        std::fs::create_dir_all(&src).expect("mkdir");
        for (name, text) in [
            ("src/lib.rs", "include!(\"sub/a_part_01.rs\"); // not a_part_01.rs of x/\n"),
            ("src/sub/b.rs", "include!(\"a_part_01.rs\");\ninclude!(\"x/a_part_01.rs\");\n"),
            ("src/sub/a_part_01.rs", "const ME: &str = include_str!(\"a_part_01.rs\");\n"),
            ("src/sub/alone_part_01.rs", ""),
            ("src/sub/taken.rs", ""),
        ] {
            std::fs::write(root.join(name), text).expect(name);
        }
        git(root, &["init", "-q", "--template="]);
        git(root, &["add", "."]);
        let read = |name: &str| std::fs::read_to_string(root.join(name)).expect(name);

        let old = src.join("a_part_01.rs");
        assert!(rename_included_file(root, &old, "taken.rs").is_err());
        assert!(rename_included_file(root, &src.join("alone_part_01.rs"), "new.rs").is_err());
        assert!(old.exists() && src.join("alone_part_01.rs").exists());

        assert_eq!(rename_included_file(root, &old, "parser.rs").expect("rename"), 3);
        assert!(!old.exists());
        assert_eq!(
            read("src/lib.rs"),
            "include!(\"sub/parser.rs\"); // not a_part_01.rs of x/\n"
        );
        assert_eq!(
            read("src/sub/b.rs"),
            "include!(\"parser.rs\");\ninclude!(\"x/a_part_01.rs\");\n"
        );
        assert_eq!(
            read("src/sub/parser.rs"),
            "const ME: &str = include_str!(\"parser.rs\");\n"
        );
    }
}
