// ── Analysis & Execution ───────────────────────────────────────────────────

/// Compute cohesion: ratio of internal edges to max possible edges.
fn compute_cohesion(
    local_indices: &[usize],
    index: &AgentContextIndex,
    func_indices: &[usize],
    global_to_local: &HashMap<usize, usize>,
) -> f64 {
    if local_indices.len() < 2 {
        return 1.0;
    }

    let local_set: HashSet<usize> = local_indices.iter().copied().collect();
    let mut internal_edges = 0usize;

    for &li in local_indices {
        let global_idx = func_indices[li];
        if let Some(callees) = index.calls.get(&global_idx) {
            for &callee_global in callees {
                if let Some(&callee_local) = global_to_local.get(&callee_global) {
                    if local_set.contains(&callee_local) && callee_local != li {
                        internal_edges += 1;
                    }
                }
            }
        }
    }

    let n = local_indices.len() as f64;
    let max_edges = n * (n - 1.0);
    if max_edges == 0.0 {
        return 1.0;
    }
    internal_edges as f64 / max_edges
}

/// Compute split impact: which files import this module, and which of them are
/// already in a mutual dependency with it.
///
/// A *circular risk* is a file that both calls into this file **and** is called
/// by it. The cycle already exists at file level; splitting this file spreads its
/// two halves of that cycle across separate modules, where the same mutual
/// dependency becomes a module-level import cycle that the compiler and the
/// reader both have to reckon with. Those files are the ones to look at before
/// executing the plan, so they are reported rather than left for the user to find.
fn compute_impact(index: &AgentContextIndex, file_path: &str) -> SplitImpact {
    let mut importing_files = Vec::new();

    // Scan for files that reference functions in this file
    let target_indices: HashSet<usize> = index
        .file_index
        .get(file_path)
        .map(|v| v.iter().copied().collect())
        .unwrap_or_default();

    // Files this file calls into (outgoing edges), for cycle detection below.
    let outgoing_files = outgoing_dependency_files(index, file_path, &target_indices);
    let mut circular_risks = Vec::new();

    for (other_file, other_indices) in &index.file_index {
        if other_file == file_path {
            continue;
        }
        // Check if any function in other_file calls a function in our file
        let has_dependency = other_indices.iter().any(|&gi| {
            index
                .calls
                .get(&gi)
                .map(|callees| callees.iter().any(|c| target_indices.contains(c)))
                .unwrap_or(false)
        });
        if has_dependency {
            // Incoming edge. If we also call into it, the two files form a cycle.
            if outgoing_files.contains(other_file.as_str()) {
                circular_risks.push(other_file.clone());
            }
            importing_files.push(other_file.clone());
        }
    }

    importing_files.sort();
    circular_risks.sort();

    SplitImpact {
        importing_files,
        circular_risks,
    }
}

/// Files (other than `file_path`) containing a function called by `target_indices`.
fn outgoing_dependency_files<'a>(
    index: &'a AgentContextIndex,
    file_path: &str,
    target_indices: &HashSet<usize>,
) -> HashSet<&'a str> {
    // Reverse the file → functions map once; callees are global function indices.
    let mut file_of: HashMap<usize, &str> = HashMap::new();
    for (other_file, indices) in &index.file_index {
        for &gi in indices {
            file_of.insert(gi, other_file.as_str());
        }
    }

    target_indices
        .iter()
        .filter_map(|gi| index.calls.get(gi))
        .flatten()
        .filter_map(|callee| file_of.get(callee).copied())
        .filter(|f| *f != file_path)
        .collect()
}

// ── Execute Split ──────────────────────────────────────────────────────────

/// Write each cluster of a split plan to a new file next to the source file.
///
/// The source file is not changed, and no file is overwritten: when `{base}_{cluster_name}.rs`
/// is taken, by the user's file or by another cluster, a number is added to the name.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn execute_split(plan: &SplitPlan, project_root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let source_path = project_root.join(&plan.source_file);
    let source_content = std::fs::read_to_string(&source_path)?;
    let source_lines: Vec<&str> = source_content.lines().collect();

    let parent_dir = source_path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("No parent directory for {}", plan.source_file))?;
    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow::anyhow!("Invalid file stem for {}", plan.source_file))?;

    let mut created_files = Vec::new();
    for cluster in &plan.clusters {
        let mut ranges: Vec<(usize, usize)> =
            cluster.items.iter().map(|item| item.line_range).collect();
        ranges.sort_unstable();

        let mut cluster_lines = Vec::new();
        for (start, end) in ranges {
            // Lines are 1-indexed in FunctionEntry
            let end = end.min(source_lines.len());
            cluster_lines.extend_from_slice(&source_lines[start.saturating_sub(1).min(end)..end]);
            cluster_lines.push(""); // blank line separator
        }

        let base = format!("{}_{}", stem, cluster.suggested_name);
        let content = cluster_lines.join("\n");
        created_files.push(write_new_file(parent_dir, &base, &content)?);
    }
    Ok(created_files)
}

/// Write `content` to `{base}.rs`, or to `{base}_2.rs` and so on if that is taken.
fn write_new_file(dir: &Path, base: &str, content: &str) -> anyhow::Result<PathBuf> {
    use std::io::{ErrorKind, Write};
    let mut path = dir.join(format!("{base}.rs"));
    let mut n = 1;
    loop {
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(content.as_bytes())?;
                return Ok(path);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                n += 1;
                path = dir.join(format!("{base}_{n}.rs"));
            }
            Err(e) => return Err(anyhow::anyhow!("cannot write {}: {e}", path.display())),
        }
    }
}
