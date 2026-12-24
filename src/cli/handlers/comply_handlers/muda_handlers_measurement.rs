/// A JSON file that another pmat command or the project's hooks left in `.pmat/`.
fn read_cached(project_path: &Path, file: &str) -> Option<serde_json::Value> {
    let content = std::fs::read_to_string(project_path.join(".pmat").join(file)).ok()?;
    serde_json::from_str(&content).ok()
}

/// Overproduction waste: dead code percentage
/// Uses cached dead-code analysis if available
fn measure_overproduction(project_path: &Path) -> Option<f64> {
    let json = read_cached(project_path, "dead-code-cache.json")?;
    // Scale: 0% dead = 0 waste, 10%+ dead = 100 waste
    let percentage = json.get("dead_code_percentage").and_then(|v| v.as_f64());
    // Alternative: count dead items
    let items = json.get("dead_items").and_then(|v| v.as_array());
    percentage
        .map(|percentage| percentage * 10.0)
        .or_else(|| items.map(|items| items.len() as f64 * 2.0))
        .map(|waste| waste.clamp(0.0, 100.0))
}

/// Waiting waste: slow tests and builds
/// Checks cached test timing and build metrics
fn measure_waiting(project_path: &Path) -> Option<f64> {
    let json = read_cached(project_path, "hooks-cache/metrics.json")?;
    let seconds = |step: &str| Some(json.get(step)?.get("duration_ms")?.as_f64()? / 1000.0);
    // Scale: tests <30s = 0 waste, >300s = 100 waste
    let tests = seconds("test-fast").map(|s| ((s - 30.0) / 270.0 * 100.0).clamp(0.0, 100.0));
    // Scale: lint <10s = 0 waste, >60s = 100 waste
    let lint = seconds("lint").map(|s| ((s - 10.0) / 50.0 * 100.0).clamp(0.0, 100.0));
    if tests.is_none() && lint.is_none() {
        return None;
    }
    Some(tests.unwrap_or(0.0) * 0.5 + lint.unwrap_or(0.0) * 0.5)
}

/// Inventory waste: stale SATD markers (TODO/FIXME/HACK)
/// Counts SATD markers as inventory that should be processed
fn measure_inventory(project_path: &Path) -> f64 {
    // Check for SATD count in cached analysis
    let satd_cache = project_path.join(".pmat/satd-cache.json");
    if let Ok(content) = std::fs::read_to_string(&satd_cache) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
            if let Some(count) = json.get("total_count").and_then(|v| v.as_u64()) {
                // Scale: 0 SATD = 0 waste, 50+ SATD = 100 waste
                return ((count as f64) * 2.0).clamp(0.0, 100.0);
            }
        }
    }

    // Quick heuristic: count SATD markers in source
    let count = count_satd_markers(project_path);
    ((count as f64) * 2.0).clamp(0.0, 100.0)
}

/// Count SATD markers in Rust source files (quick heuristic)
fn count_satd_markers(project_path: &Path) -> usize {
    let src_dir = project_path.join("src");
    if !src_dir.exists() {
        return 0;
    }

    collect_rs_source_files(&src_dir)
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .map(|content| count_satd_in_content(&content))
        .sum()
}

/// Collect .rs files under a directory, excluding test files.
fn collect_rs_source_files(src_dir: &Path) -> Vec<std::path::PathBuf> {
    walkdir::WalkDir::new(src_dir)
        .max_depth(5)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.path().extension().is_some_and(|ext| ext == "rs")
                && !e.path().to_string_lossy().contains("test")
        })
        .map(|e| e.path().to_path_buf())
        .collect()
}

/// Count SATD markers (TODO/FIXME/HACK) in file content.
/// Only counts markers in actual production code comments, not string literals,
/// doc comments, security annotations, or test modules.
fn count_satd_in_content(content: &str) -> usize {
    let mut count = 0;
    let mut in_raw_string = false;
    let mut in_test_module = false;

    for line in content.lines() {
        let trimmed = line.trim();

        // Stop counting after #[cfg(test)] — everything below is test code
        if trimmed == "#[cfg(test)]" || trimmed.starts_with("#[cfg(all(test,") {
            in_test_module = true;
        }
        if in_test_module {
            continue;
        }

        // Track raw string boundaries (r#"..."#) to skip embedded comments
        if !in_raw_string && trimmed.contains("r#\"") {
            in_raw_string = true;
            // Check if it closes on the same line
            if trimmed.contains("\"#") && trimmed.rfind("\"#") > trimmed.find("r#\"") {
                in_raw_string = false;
            }
            continue;
        }
        if in_raw_string {
            if trimmed.contains("\"#") {
                in_raw_string = false;
            }
            continue;
        }

        if is_satd_marker(trimmed) {
            count += 1;
        }
    }
    count
}

/// Check if a line is a genuine SATD comment (not a string literal,
/// doc comment, or security annotation).
fn is_satd_marker(trimmed: &str) -> bool {
    // Must be a line comment (not doc comment)
    if !trimmed.starts_with("//") || trimmed.starts_with("///") || trimmed.starts_with("//!") {
        return false;
    }

    // Extract the comment text after //
    let comment = trimmed.get(2..).unwrap_or("");

    // Exclude security annotations — these are hardening notes, not debt
    if comment.trim_start().starts_with("SECURITY:") || comment.trim_start().starts_with("SAFETY:")
    {
        return false;
    }

    // The marker must appear in the comment text itself, not in a string
    // literal that happens to be on this line. If the line has quotes before
    // the marker, it's likely a string literal reference.
    let has_marker =
        comment.contains("TODO") || comment.contains("FIXME") || comment.contains("HACK");
    if !has_marker {
        return false;
    }

    // Exclude lines where the marker appears only inside quotes
    // (test fixtures, string constants referencing SATD patterns)
    let unquoted = strip_quoted_strings(trimmed);
    unquoted.contains("TODO") || unquoted.contains("FIXME") || unquoted.contains("HACK")
}

/// Strip content inside double quotes to avoid matching string literals.
fn strip_quoted_strings(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut in_quote = false;
    let mut prev_escape = false;
    for ch in s.chars() {
        if ch == '"' && !prev_escape {
            in_quote = !in_quote;
        } else if !in_quote {
            result.push(ch);
        }
        prev_escape = ch == '\\' && !prev_escape;
    }
    result
}

/// Collect top files with dead code from the dead-code cache.
/// Returns up to 5 file paths sorted by dead item count descending.
fn collect_overproduction_files(project_path: &Path) -> Vec<String> {
    let cache = std::fs::read_to_string(project_path.join(".pmat/dead-code-cache.json")).ok();
    let json = cache.and_then(|content| serde_json::from_str(&content).ok());
    let mut counts = json.map_or_else(Vec::new, |json| dead_items_per_file(&json));
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counts
        .into_iter()
        .take(5)
        .map(|(path, count)| format!("{path} ({count} dead)"))
        .collect()
}

/// From the "files" map (`{ "path": { "dead_count": N } }`), or else from the "dead_items"
/// array (`[{ "file": "path", … }]`).
fn dead_items_per_file(json: &serde_json::Value) -> Vec<(String, u64)> {
    if let Some(files) = json.get("files").and_then(|v| v.as_object()) {
        let dead = |value: &serde_json::Value| value.get("dead_count").and_then(|c| c.as_u64());
        return files
            .iter()
            .map(|(path, value)| (path.clone(), dead(value).unwrap_or(0)))
            .filter(|(_, count)| *count > 0)
            .collect();
    }
    let items = json.get("dead_items").and_then(|v| v.as_array());
    let mut counts = std::collections::BTreeMap::new();
    for item in items.into_iter().flatten() {
        if let Some(file) = item.get("file").and_then(|f| f.as_str()) {
            *counts.entry(file.to_string()).or_insert(0u64) += 1;
        }
    }
    counts.into_iter().collect()
}

/// Collect top files with stale SATD markers (TODO/FIXME/HACK).
/// Returns up to 5 file paths sorted by SATD count descending.
fn collect_inventory_files(project_path: &Path) -> Vec<String> {
    let src_dir = project_path.join("src");
    if !src_dir.exists() {
        return Vec::new();
    }

    let mut file_counts: Vec<(String, usize)> = collect_rs_source_files(&src_dir)
        .iter()
        .filter_map(|p| {
            let content = std::fs::read_to_string(p).ok()?;
            let count = count_satd_in_content(&content);
            if count > 0 {
                let rel = p
                    .strip_prefix(project_path)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .to_string();
                Some((rel, count))
            } else {
                None
            }
        })
        .collect();

    file_counts.sort_by_key(|b| std::cmp::Reverse(b.1));
    file_counts
        .into_iter()
        .take(5)
        .map(|(p, c)| format!("{} ({} SATD)", p, c))
        .collect()
}
