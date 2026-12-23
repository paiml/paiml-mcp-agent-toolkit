// Included via include!() in refactor_docs_handlers.rs
// Scanning: directory traversal, file processing, pattern matching, metadata helpers

/// Scan directories for cruft files
async fn scan_for_cruft(
    scan_dirs: &[PathBuf],
    patterns: &[(String, FileCategory)],
    preserve_patterns: &[String],
    min_age_days: u32,
    max_size_bytes: u64,
    recursive: bool,
) -> Result<RefactorDocsResult> {
    let mut result = RefactorDocsResult::default();
    let mut seen = HashSet::new();
    let now = SystemTime::now();

    for dir in scan_dirs {
        if !dir.exists() {
            let error = format!("Directory does not exist: {}", dir.display());
            result.errors.push(error);
            continue;
        }
        for file_path in collect_directory_files(dir, recursive).await? {
            // The search of the root finds the files in `docs/` too.
            if seen.insert(file_path.canonicalize().unwrap_or_else(|_| file_path.clone())) {
                process_file(
                    &file_path,
                    patterns,
                    preserve_patterns,
                    min_age_days,
                    max_size_bytes,
                    &now,
                    &mut result,
                );
            }
        }
    }

    result.summary = summarize(seen.len(), &result.cruft_files);
    Ok(result)
}

/// Collect files from directory based on recursive setting
async fn collect_directory_files(dir: &Path, recursive: bool) -> Result<Vec<PathBuf>> {
    if recursive {
        collect_files_recursive(dir).await
    } else {
        collect_files_flat(dir).await
    }
}

/// Process a single file for cruft classification
fn process_file(
    file_path: &Path,
    patterns: &[(String, FileCategory)],
    preserve_patterns: &[String],
    min_age_days: u32,
    max_size_bytes: u64,
    now: &SystemTime,
    result: &mut RefactorDocsResult,
) {
    if should_preserve(file_path, preserve_patterns) {
        result.preserved_files.push(file_path.to_path_buf());
        return;
    }

    let metadata = match get_file_metadata(file_path) {
        Ok(m) => m,
        Err(error) => {
            result.errors.push(error);
            return;
        }
    };

    if !passes_file_filters(&metadata, min_age_days, max_size_bytes, now) {
        return;
    }

    if let Some((pattern, category)) = matches_pattern(file_path, patterns) {
        let cruft = create_cruft_file(file_path, &metadata, category, &pattern, now);
        result.cruft_files.push(cruft);
    }
}

/// Get file metadata with error handling
fn get_file_metadata(file_path: &Path) -> Result<fs::Metadata, String> {
    fs::metadata(file_path)
        .map_err(|e| format!("Failed to read metadata for {}: {}", file_path.display(), e))
}

/// Check if file passes size and age filters
fn passes_file_filters(
    metadata: &fs::Metadata,
    min_age_days: u32,
    max_size_bytes: u64,
    now: &SystemTime,
) -> bool {
    if metadata.len() > max_size_bytes {
        return false;
    }

    let age_days = calculate_age_days(metadata, now);
    age_days >= min_age_days
}

/// Calculate file age in days
fn calculate_age_days(metadata: &fs::Metadata, now: &SystemTime) -> u32 {
    match metadata.modified() {
        Ok(modified) => {
            let duration = now.duration_since(modified).unwrap_or_default();
            (duration.as_secs() / 86400) as u32
        }
        Err(_) => 0,
    }
}

/// Create a `CruftFile` from metadata and classification
fn create_cruft_file(
    file_path: &Path,
    metadata: &fs::Metadata,
    category: FileCategory,
    pattern: &str,
    now: &SystemTime,
) -> CruftFile {
    let age_days = calculate_age_days(metadata, now);
    CruftFile {
        path: file_path.to_path_buf(),
        category,
        size_bytes: metadata.len(),
        modified: metadata.modified().unwrap_or(*now),
        age_days,
        reason: format!("Matches pattern: {pattern}"),
        pattern_matched: pattern.to_string(),
    }
}

/// The numbers of the report
fn summarize(total_files_scanned: usize, cruft_files: &[CruftFile]) -> CleanupSummary {
    let ages = cruft_files.iter().map(|file| file.age_days);
    let mut summary = CleanupSummary {
        total_files_scanned,
        cruft_files_found: cruft_files.len(),
        total_size_bytes: cruft_files.iter().map(|file| file.size_bytes).sum(),
        oldest_file_days: ages.clone().max().unwrap_or(0),
        newest_file_days: ages.min().unwrap_or(0),
        ..Default::default()
    };
    for file in cruft_files {
        let category = file.category.to_string();
        *summary.size_by_category.entry(category.clone()).or_default() += file.size_bytes;
        *summary.files_by_category.entry(category).or_default() += 1;
    }
    summary
}

/// Folders without documents of the user: hidden ones like `.git` (a branch named `fix-login`
/// is a file there, GH-2710), builds, dependencies and our own backups.
fn is_off_limits(folder: &std::ffi::OsStr) -> bool {
    let name = folder.to_string_lossy();
    name.starts_with('.')
        || name.starts_with(BACKUP_PREFIX)
        || matches!(&*name, "target" | "node_modules")
}

/// Collect files recursively
async fn collect_files_recursive(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut dirs_to_process = vec![dir.to_path_buf()];

    while let Some(current_dir) = dirs_to_process.pop() {
        let mut entries = tokio::fs::read_dir(&current_dir).await?;

        while let Some(entry) = entries.next_entry().await? {
            // Not the target of a link: it may be outside the project.
            let file_type = entry.file_type().await?;
            if file_type.is_file() {
                files.push(entry.path());
            } else if file_type.is_dir() && !is_off_limits(&entry.file_name()) {
                dirs_to_process.push(entry.path());
            }
        }
    }

    Ok(files)
}

/// Collect files in a single directory (non-recursive)
async fn collect_files_flat(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut entries = tokio::fs::read_dir(dir).await?;

    while let Some(entry) = entries.next_entry().await? {
        if entry.file_type().await?.is_file() {
            files.push(entry.path());
        }
    }

    Ok(files)
}

/// Check if a file should be preserved
fn should_preserve(path: &Path, preserve_patterns: &[String]) -> bool {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

    for pattern in preserve_patterns {
        if let Ok(pattern_glob) = glob::Pattern::new(pattern) {
            if pattern_glob.matches(file_name) {
                return true;
            }
        }
    }

    false
}

/// Check if a file matches any pattern
fn matches_pattern(
    path: &Path,
    patterns: &[(String, FileCategory)],
) -> Option<(String, FileCategory)> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

    for (pattern, category) in patterns {
        if let Ok(pattern_glob) = glob::Pattern::new(pattern) {
            if pattern_glob.matches(file_name) {
                return Some((pattern.clone(), *category));
            }
        }
    }

    None
}
