//! Index loading, workspace indexing, incremental updates.

use crate::services::agent_context::AgentContextIndex;
use std::path::{Path, PathBuf};

/// True when `dir` is a git repository or sits inside one. The walk up stops
/// below `home`, so a dotfiles repo in `$HOME` does not vouch for `~/src`.
/// With no `home` to stop at (unset or missing), only `dir` itself counts:
/// a home can live anywhere (`/root`, `/var/lib/x`), so none is guessed.
fn is_within_repo(dir: &Path, home: Option<&Path>) -> bool {
    if dir.join(".git").exists() {
        return true;
    }
    let (Ok(canonical), Some(Ok(home))) = (dir.canonicalize(), home.map(Path::canonicalize)) else {
        return false;
    };
    canonical
        .ancestors()
        .take_while(|d| *d != home)
        .any(|d| d.join(".git").exists())
}

/// Refuse to index a multi-repo parent container directory (e.g. `~/src`) that
/// is not within a repository and has 2+ immediate child git repositories.
pub(super) fn reject_multi_repo_container(root: &Path, home: Option<&Path>) -> anyhow::Result<()> {
    if is_within_repo(root, home) {
        return Ok(());
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return Ok(());
    };
    let mut nested = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join(".git").exists() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                nested.push(name.to_string());
            }
        }
    }
    if nested.len() >= 2 {
        nested.sort();
        let sample = nested
            .iter()
            .take(4)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        anyhow::bail!(
            "refusing to index multi-repo container directory {:?} ({} nested git repos: {sample}); \
             run `pmat query` inside a single repository or pass `--project-path <repo>` (FS-2026-PMAT)",
            root,
            nested.len()
        );
    }
    Ok(())
}

/// Take the index writer lock without waiting. `Ok(Some)` holds it. `Err(())`
/// means the caller must skip its write: either a live writer holds the lock,
/// or the lock file cannot be opened (read-only `.pmat`, a directory in its
/// place). An unopenable lock is treated as busy, never as "no writer", so the
/// query serves the last good or in-memory index and writes nothing.
fn save_lock(index_path: &Path) -> Result<Option<std::fs::File>, ()> {
    match super::index_lock::try_writer_lock(index_path) {
        Ok(Some(file)) => Ok(Some(file)),
        Ok(None) => Err(()),
        Err(e) => {
            eprintln!(
                "Warning: cannot open the index lock ({e}); treating the index as busy \
                 and skipping the write"
            );
            Err(())
        }
    }
}

/// Writer lock for a rebuild: a busy lock fails fast instead of rebuilding in
/// parallel with the live writer.
fn lock_for_rebuild(index_path: &Path) -> anyhow::Result<Option<std::fs::File>> {
    save_lock(index_path).map_err(|()| {
        anyhow::anyhow!(
            "another pmat process is writing the index {}; retry shortly",
            index_path.display()
        )
    })
}

/// Rebuild and save while holding the writer lock (stale base or partial index).
/// The old index stays live through the whole build; the new one is swapped in
/// by renames after it is written, so a reader never sees "no index" mid-rebuild.
/// A busy lock returns before anything is written or deleted.
fn build_and_save_index_locked(
    project_path: &PathBuf,
    index_path: &PathBuf,
    max_files: usize,
) -> anyhow::Result<AgentContextIndex> {
    let _lock = lock_for_rebuild(index_path)?;
    let index = AgentContextIndex::build_with_max_files(project_path, max_files)
        .map_err(|e| anyhow::anyhow!("Failed to build index: {}", e))?;
    let _ = crate::utils::pmat_cache_dir::ensure_parent_dir(index_path);
    match index.save_via_staging(index_path) {
        Ok(()) => eprintln!("Index saved to {:?}", index_path),
        Err(e) => eprintln!(
            "Warning: Failed to save index ({}), using in-memory index",
            e
        ),
    }
    Ok(index)
}

/// Load the function index with workspace support.
///
/// Performance optimization: skip sibling discovery when no cross-project
/// flags are used. Local-only index loads in ~150ms vs ~90s for workspace.
pub(super) fn load_query_index(
    project_path: &PathBuf,
    rebuild_index: bool,
    include_project: &[PathBuf],
    quiet: bool,
    max_files: usize,
) -> anyhow::Result<AgentContextIndex> {
    // Refuse indexing a multi-repo container as `project_path` even when
    // `--include-project` is passed (primary `project_path` is always indexed);
    // valid single-repo `project_path` with `--include-project` proceeds normally.
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    reject_multi_repo_container(project_path, home.as_deref())?;
    let index_path = project_path.join(".pmat/context.idx");

    // Local only unless siblings are asked for; siblings are merged in memory
    // per query, never cached on disk (no workspace.db copy of context.db).
    if include_project.is_empty() && !rebuild_index {
        // No local index: seed from the shared base when one serves this tree.
        if let Some(shared) =
            super::shared_index::shared_fallback(project_path, &index_path, rebuild_index, quiet)
        {
            return Ok(shared);
        }
        return load_or_build_index(project_path, &index_path, false, quiet, max_files);
    }

    let mut siblings = AgentContextIndex::discover_sibling_indexes(project_path);
    extend_siblings_with_includes(&mut siblings, include_project, quiet);
    load_and_merge_index(
        project_path,
        &index_path,
        &siblings,
        rebuild_index,
        quiet,
        max_files,
    )
}

/// Add explicitly-included projects to the sibling list (deduplicated)
fn extend_siblings_with_includes(
    siblings: &mut Vec<(PathBuf, String)>,
    include_project: &[PathBuf],
    quiet: bool,
) {
    for project in include_project {
        let idx_path = project.join(".pmat/context.idx");
        if idx_path.exists() {
            let name = project
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| project.display().to_string());
            if !siblings.iter().any(|(_, n)| n == &name) {
                siblings.push((idx_path, name));
            }
        } else if !quiet {
            eprintln!(
                "Warning: No index at {:?}, run 'pmat query --rebuild-index' in that project first",
                idx_path
            );
        }
    }
}

/// Pre-load source and call graph into the index based on the query mode.
pub(super) fn prepare_index_for_mode(
    index: &mut AgentContextIndex,
    is_regex_or_literal: bool,
    is_ptx: bool,
    rank_by: &Option<String>,
) {
    if is_regex_or_literal || is_ptx {
        index.load_all_source();
    }
    let needs_call_graph = is_ptx
        || rank_by.as_deref() == Some("cross-project")
        || rank_by.as_deref() == Some("crossproject")
        || rank_by.as_deref() == Some("xproject");
    if needs_call_graph {
        index.ensure_call_graph();
    }
}

/// Print index stats to stderr (unless in quiet/JSON mode).
pub(super) fn emit_index_stats(index: &AgentContextIndex, quiet: bool) {
    if !quiet {
        let manifest = index.manifest();
        eprintln!(
            "Index: {} functions in {} files (avg TDG: {:.1})",
            manifest.function_count, manifest.file_count, manifest.avg_tdg_score
        );
    }
}

/// Collect sibling project indexes for workspace coverage merging.
pub(super) fn collect_siblings(
    project_path: &std::path::Path,
    include_project: &[PathBuf],
) -> Vec<(PathBuf, String)> {
    let mut siblings = AgentContextIndex::discover_sibling_indexes(project_path);
    for project in include_project {
        let idx_path = project.join(".pmat/context.idx");
        let name = project
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| project.display().to_string());
        if !siblings.iter().any(|(_, n)| n == &name) {
            siblings.push((idx_path, name));
        }
    }
    siblings
}

/// Backfill source code for query results from SQLite.
///
/// In deferred-source mode, `QueryResult.source` is `Some("")` (empty) for
/// semantic queries. This fetches source on-demand for the top N results
/// that need it for display (--include-source, --code, context lines).
///
/// No db_path guard here: `load_source_for()` already falls back from
/// in-memory to SQLite to filesystem, and an early return on a missing
/// db_path silently broke `--include-source` after incremental updates
/// (which used to drop the db_path).
pub(super) fn backfill_results_source(
    results: &mut [crate::services::agent_context::QueryResult],
    index: &AgentContextIndex,
) {
    let ro_conn = index.open_readonly_conn();
    for r in results.iter_mut() {
        // Skip results that already have non-empty source
        if r.source.as_ref().is_some_and(|s| !s.is_empty()) {
            continue;
        }
        // Only backfill if source was requested (Some(""))
        if r.source.is_none() {
            continue;
        }
        let src = index.load_source_for_with_conn(&r.file_path, r.start_line, ro_conn.as_ref());
        if !src.is_empty() {
            r.source = Some(src);
        }
    }
}

// ── Internal helpers ────────────────────────────────────────────────────────

/// Load local index, do incremental update if needed, and merge siblings.
///
/// Save threshold: only rewrites the full SQLite index when changes exceed
/// 50 files or 5% of the index. This avoids rewriting 660MB for a handful
/// of changes during development (#212).
fn try_incremental_update(
    project_path: &PathBuf,
    index_path: &PathBuf,
    existing: AgentContextIndex,
    quiet: bool,
    max_files: usize,
) -> anyhow::Result<AgentContextIndex> {
    if existing.manifest().file_checksums.is_empty() {
        return Ok(existing);
    }
    if !quiet {
        eprintln!("Checking for incremental updates...");
    }
    let mut updated = AgentContextIndex::build_incremental_owned_with_max_files(
        project_path,
        existing,
        max_files,
    )
    .map_err(|e| anyhow::anyhow!("Failed to update index: {e}"))?;
    if is_linked_worktree(project_path) {
        // Overlay: the changed files live in memory for this query only. The
        // base index on disk is shared with the checkout, so it is not written.
        if !quiet && updated.manifest().last_incremental_changes > 0 {
            eprintln!(
                "Overlay: {} changed file(s) kept in memory (linked worktree, index not written)",
                updated.manifest().last_incremental_changes
            );
        }
    } else {
        maybe_save_incremental(&mut updated, index_path, quiet);
    }
    Ok(updated)
}

/// A linked `git worktree` has a `.git` file where a checkout has a directory.
pub(super) fn is_linked_worktree(project_path: &Path) -> bool {
    crate::utils::pmat_cache_dir::is_linked_worktree(project_path)
}

/// Save the index only when changes exceed 50 files or 5% of index size.
/// Avoids rewriting 660MB SQLite for a handful of changes (#212).
///
/// Before saving, backfills deferred (empty) source for checksum-reused
/// entries: they were cloned from a lightweight SQLite load, and rewriting
/// the DB without their source would persist `source=''` for every reused
/// row, converging the index to all-empty source (the source-wipe bug).
/// The backfill is guarded by the save threshold so pure-read queries keep
/// their lazy-load performance.
fn maybe_save_incremental(index: &mut AgentContextIndex, index_path: &PathBuf, quiet: bool) {
    let changes = index.manifest().last_incremental_changes;
    if changes == 0 {
        return;
    }
    let total = index.functions.len();
    let pct = if total > 0 {
        changes as f64 / total as f64
    } else {
        0.0
    };
    if changes > 50 || pct > 0.05 {
        // A live writer owns the save: skip rather than write over its rebuild.
        let Ok(_lock) = save_lock(index_path) else {
            if !quiet {
                eprintln!(
                    "Skipping save ({changes} changes): another pmat process is writing the index"
                );
            }
            return;
        };
        if !quiet {
            // Announced as an ATTEMPT, before the attempt. The failure below is
            // what says whether it happened — this line never claims it did.
            eprintln!("Saving index ({} changes)...", changes);
        }
        // Must run before save(): it reads the old DB this save overwrites.
        index.load_all_source();
        // The success line is printed HERE, from the Ok arm, and nowhere else.
        // "Saving index (N changes)..." above is an attempt; a run that ends
        // with only the attempt line has told the reader nothing about whether
        // the bytes landed, and a success line printed beside the call would
        // claim they did whatever `save` returned.
        match index.save_via_staging(index_path) {
            Ok(()) => {
                if !quiet {
                    eprintln!("  Index saved ({changes} changes)");
                }
            }
            // A discarded error here meant a read-only or full `.pmat/` produced
            // a "Saving index (N changes)..." line and nothing else, and the
            // next run recomputed the same N changes forever, silently.
            Err(e) => eprintln!(
                "  Failed to save index to {}: {e} (the index on disk is unchanged)",
                index_path.display()
            ),
        }
    } else if !quiet {
        eprintln!("Skipping save ({} minor changes)", changes);
    }
}

/// Refuse an index rebuild on the read path when `PMAT_QUERY_NO_REBUILD=1` is set.
/// Returns an error naming the index, the reason, and the env var, so the caller
/// fails fast instead of rebuilding in-process (GH-2074).
fn refuse_rebuild_if_disabled(
    no_rebuild: bool,
    reason: &str,
    index_path: &std::path::Path,
) -> anyhow::Result<()> {
    if no_rebuild {
        anyhow::bail!(
            "index {} needs a rebuild ({reason}) but PMAT_QUERY_NO_REBUILD is set; run `pmat index` first",
            index_path.display()
        );
    }
    Ok(())
}

/// True when `PMAT_QUERY_NO_REBUILD` is set to `1`.
fn no_rebuild_requested() -> bool {
    std::env::var("PMAT_QUERY_NO_REBUILD").is_ok_and(|v| v == "1")
}

fn build_or_reuse_under_lock(
    project_path: &PathBuf,
    index_path: &PathBuf,
    db_path: &Path,
    rebuild_index: bool,
    quiet: bool,
    max_files: usize,
) -> anyhow::Result<AgentContextIndex> {
    let _lock = lock_for_rebuild(index_path)?;
    let has_index = index_path.exists() || db_path.exists();
    if !rebuild_index && has_index {
        if let Ok(existing) = AgentContextIndex::load(index_path) {
            return Ok(existing);
        }
    }
    if !has_index {
        refuse_rebuild_if_disabled(no_rebuild_requested(), "index missing", index_path)?;
    }
    if !quiet {
        eprintln!("Building index for {:?}...", project_path);
        eprintln!("  This may take 1-3 minutes for large repos (progress below).");
    }
    build_and_save_index(project_path, index_path, max_files)
}

fn load_or_build_index(
    project_path: &PathBuf,
    index_path: &PathBuf,
    rebuild_index: bool,
    quiet: bool,
    max_files: usize,
) -> anyhow::Result<AgentContextIndex> {
    // Check for either SQLite (.db) or blob (.idx/) index
    let db_path = index_path.with_extension("db");

    if is_linked_worktree(project_path) {
        return load_or_build_in_memory(
            project_path,
            index_path,
            &db_path,
            rebuild_index,
            quiet,
            max_files,
        );
    }

    // Fail-fast: detect partial/corrupt index (manifest exists but data missing)
    let manifest_exists = index_path.join("manifest.json").exists();
    let blob_exists = index_path.join("functions.lz4").exists();
    if !db_path.exists() && manifest_exists && !blob_exists {
        refuse_rebuild_if_disabled(no_rebuild_requested(), "partial index", index_path)?;
        eprintln!("Detected partial index (manifest without data), rebuilding...");
        return build_and_save_index_locked(project_path, index_path, max_files);
    }

    if (!index_path.exists() && !db_path.exists()) || rebuild_index {
        return build_or_reuse_under_lock(
            project_path,
            index_path,
            &db_path,
            rebuild_index,
            quiet,
            max_files,
        );
    }
    if !quiet {
        eprintln!("Loading index from {:?}...", index_path);
    }
    match AgentContextIndex::load(index_path) {
        Ok(existing) => {
            try_incremental_update(project_path, index_path, existing, quiet, max_files)
        }
        Err(e) => {
            eprintln!("Failed to load index ({}), rebuilding...", e);
            eprintln!("  This may take 1-3 minutes for large repos.");
            eprintln!("  Hint: run 'pmat index' explicitly if this is slow.");
            build_and_save_index_locked(project_path, index_path, max_files)
        }
    }
}

/// Linked-worktree path: nothing is ever written under the worktree's
/// `.pmat`. A usable index is read and overlaid; anything else is built and
/// held in memory for this query only.
fn load_or_build_in_memory(
    project_path: &PathBuf,
    index_path: &PathBuf,
    db_path: &Path,
    rebuild_index: bool,
    quiet: bool,
    max_files: usize,
) -> anyhow::Result<AgentContextIndex> {
    let has_index = index_path.exists() || db_path.exists();
    if !rebuild_index && has_index {
        // Read without discarding: a torn or stale index belongs to the checkout.
        if let Ok(existing) = AgentContextIndex::load_overlay(index_path) {
            return try_incremental_update(project_path, index_path, existing, quiet, max_files);
        }
    }
    if !rebuild_index && !has_index {
        refuse_rebuild_if_disabled(no_rebuild_requested(), "index missing", index_path)?;
    }
    if !quiet {
        eprintln!(
            "Building index in memory for linked worktree {:?} (nothing is written under .pmat)...",
            project_path
        );
    }
    build_index_timed(project_path, max_files)
}

fn load_and_merge_index(
    project_path: &PathBuf,
    index_path: &PathBuf,
    siblings: &[(PathBuf, String)],
    rebuild_index: bool,
    quiet: bool,
    max_files: usize,
) -> anyhow::Result<AgentContextIndex> {
    let mut index = load_or_build_index(project_path, index_path, rebuild_index, quiet, max_files)?;
    if !siblings.is_empty() {
        if !quiet {
            eprintln!("Merging {} sibling project(s):", siblings.len());
        }
        index.merge_siblings(siblings);
    }
    Ok(index)
}

/// Build index and save to disk.
///
/// Save failures are non-fatal: the in-memory index is returned so the query
/// can still proceed. This prevents "database is locked" errors from killing
/// the entire query (#161).
fn build_and_save_index(
    project_path: &PathBuf,
    index_path: &PathBuf,
    max_files: usize,
) -> anyhow::Result<AgentContextIndex> {
    let index = build_index_timed(project_path, max_files)?;

    // Create .pmat, with the rule that keeps it out of the analysed project's
    // git status (#1050 P8). `pmat query` on a clean checkout used to leave
    // `?? .pmat/` holding `context.db` and `context.idx` — the same defect the
    // tdg and dead-code caches had, in the command this repo runs most.
    if let Some(parent) = index_path.parent() {
        if parent.file_name().is_some_and(|name| name == ".pmat") {
            if let Some(project) = parent.parent() {
                let _ = crate::utils::pmat_cache_dir::ensure_cache_dir(project);
            }
        }
        let _ = std::fs::create_dir_all(parent);
    }

    // Save index -- non-fatal on failure (index is still usable in memory).
    // Callers hold the writer lock; the staged swap keeps the old index until the new one is in place.
    match index.save_via_staging(index_path) {
        Ok(()) => eprintln!("Index saved to {:?}", index_path),
        Err(e) => eprintln!(
            "Warning: Failed to save index ({}), using in-memory index",
            e
        ),
    }

    Ok(index)
}

/// Build the index for `project_path`, reporting the count and elapsed time.
/// Writes nothing: saving is the caller's decision.
fn build_index_timed(
    project_path: &PathBuf,
    max_files: usize,
) -> anyhow::Result<AgentContextIndex> {
    let start = std::time::Instant::now();
    let index = AgentContextIndex::build_with_max_files(project_path, max_files)
        .map_err(|e| anyhow::anyhow!("Failed to build index: {}", e))?;
    eprintln!(
        "  Index built: {} functions in {:.1}s",
        index.all_functions().len(),
        start.elapsed().as_secs_f32()
    );
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::agent_context::function_index::sqlite_backend;

    fn write_file(root: &std::path::Path, rel: &str, content: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn build_and_save(project: &std::path::Path) -> PathBuf {
        let index_path = project.join(".pmat/context.idx");
        std::fs::create_dir_all(index_path.parent().unwrap()).unwrap();
        let built = AgentContextIndex::build(project).unwrap();
        built.save(&index_path).unwrap();
        index_path
    }

    /// Regression (source wipe): an incremental update that crosses the save
    /// threshold must not rewrite the database with empty source for
    /// checksum-reused entries. Before the fix, every reused row persisted
    /// with source='' and repeated saves converged the DB to all-empty.
    #[test]
    fn test_incremental_save_keeps_source_in_db() {
        let temp = tempfile::TempDir::new().unwrap();
        let project = temp.path().to_path_buf();
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");
        write_file(&project, "src/b.rs", "fn beta() { let b = 2; }\n");
        write_file(&project, "src/c.rs", "fn gamma() { let c = 3; }\n");
        let index_path = build_and_save(&project);

        let loaded = AgentContextIndex::load(&index_path).unwrap();

        // Change 1/3 files: 1 reparse out of 4 functions (25% > 5% threshold)
        write_file(
            &project,
            "src/c.rs",
            "fn gamma() { let c = 30; }\nfn delta() { let d = 4; }\n",
        );

        let updated = try_incremental_update(&project, &index_path, loaded, true, 0)
            .expect("incremental update");
        assert!(
            updated.db_path().is_some(),
            "incremental index must keep the db_path it loaded from"
        );

        let conn = sqlite_backend::open_db(&index_path.with_extension("db")).unwrap();
        let rows = sqlite_backend::load_functions(&conn).unwrap();
        assert_eq!(rows.len(), 4);
        for row in &rows {
            assert!(
                !row.source.is_empty(),
                "incremental save wiped source for '{}'",
                row.function_name
            );
        }
    }

    /// Regression (Bug B): queries served right after an incremental update
    /// must return non-empty source. The incremental build used to reset
    /// db_path to None, so backfill_results_source early-returned and
    /// --include-source / pmat_get_function returned source:"" even with a
    /// healthy database on disk.
    #[test]
    fn test_backfill_results_source_after_incremental_update() {
        let temp = tempfile::TempDir::new().unwrap();
        let project = temp.path().to_path_buf();
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");
        let index_path = build_and_save(&project);

        let loaded = AgentContextIndex::load(&index_path).unwrap();

        // No file changes: pure reuse pass, below save threshold, so the
        // in-memory entries keep deferred (empty) source.
        let updated = try_incremental_update(&project, &index_path, loaded, true, 0)
            .expect("incremental update");

        let result = updated
            .get_function("src/a.rs", "alpha")
            .expect("alpha should be indexed");
        let mut results = [result];
        assert_eq!(
            results[0].source.as_deref(),
            Some(""),
            "precondition: source is deferred after incremental update"
        );

        backfill_results_source(&mut results, &updated);
        let source = results[0].source.as_deref().unwrap_or("");
        assert!(
            source.contains("alpha"),
            "expected backfilled source, got {source:?}"
        );
    }

    /// GH-2074: with the no-rebuild guard on, a missing index must fail fast
    /// with a message that names the index and the env var, not rebuild.
    #[test]
    fn test_no_rebuild_guard_refuses_missing_index() {
        let index_path = PathBuf::from("/nonexistent/.pmat/context.idx");
        let err = refuse_rebuild_if_disabled(true, "manifest missing", &index_path)
            .expect_err("guard must refuse a rebuild when no-rebuild is on");
        let msg = err.to_string();
        assert!(msg.contains("PMAT_QUERY_NO_REBUILD"), "message: {msg}");
        assert!(msg.contains("manifest missing"), "message: {msg}");
        assert!(refuse_rebuild_if_disabled(false, "manifest missing", &index_path).is_ok());
    }

    /// Every path under `<project>/.pmat`, sorted. Empty when there is no `.pmat`.
    fn pmat_entries(project: &std::path::Path) -> Vec<PathBuf> {
        fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                }
                out.push(path);
            }
        }
        let mut out = Vec::new();
        walk(&project.join(".pmat"), &mut out);
        out.sort();
        out
    }

    /// A linked `git worktree` holds a `.git` FILE, not a directory.
    fn make_linked_worktree(root: &std::path::Path) {
        write_file(root, ".git", "gitdir: /nonexistent/.git/worktrees/x\n");
    }

    /// (a) A fresh linked worktree answers its first query from memory and
    /// never creates `.pmat`.
    #[test]
    fn linked_worktree_first_query_answers_in_memory_and_writes_no_pmat() {
        let temp = tempfile::TempDir::new().unwrap();
        let project = temp.path().to_path_buf();
        make_linked_worktree(&project);
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");

        let index = load_query_index(&project, false, &[], true, 0).expect("query index");

        assert!(
            !index.all_functions().is_empty(),
            "first query in a linked worktree must find results"
        );
        assert!(
            !project.join(".pmat").exists(),
            "a linked worktree must never create .pmat"
        );
    }

    /// (b) A partial index in a linked worktree is rebuilt in memory; no
    /// file under the worktree's `.pmat` is created, changed or removed.
    #[test]
    fn linked_worktree_partial_index_gets_no_new_writes() {
        let temp = tempfile::TempDir::new().unwrap();
        let project = temp.path().to_path_buf();
        make_linked_worktree(&project);
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");
        write_file(&project, ".pmat/context.idx/manifest.json", "{}");
        let before = pmat_entries(&project);

        let index = load_query_index(&project, false, &[], true, 0).expect("query index");

        assert!(!index.all_functions().is_empty());
        // A torn manifest belongs to the checkout that wrote it: a linked
        // worktree may read it but must never delete it, and nothing new may
        // appear under .pmat.
        assert!(
            project.join(".pmat/context.idx/manifest.json").exists(),
            "a linked worktree must not delete the index it reads"
        );
        let after = pmat_entries(&project);
        assert!(
            after.iter().all(|p| before.contains(p)),
            "a linked worktree must not create anything under .pmat: {after:?}"
        );
    }

    /// A linked worktree's subdirectory is the same worktree: querying from
    /// `<worktree>/src` writes no `.pmat` in the subdirectory or the root.
    #[test]
    fn linked_worktree_subdirectory_query_writes_no_pmat() {
        let temp = tempfile::TempDir::new().unwrap();
        let project = temp.path().to_path_buf();
        make_linked_worktree(&project);
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");

        load_query_index(&project.join("src"), false, &[], true, 0).expect("query index");

        assert!(
            !project.join("src/.pmat").exists(),
            "a subdirectory of a linked worktree must not create .pmat"
        );
        assert!(!project.join(".pmat").exists());
    }

    /// A submodule's `.git` is also a file, but it points into `modules/`, not
    /// `worktrees/`: a submodule is a checkout and keeps persisting its index.
    #[test]
    fn submodule_checkout_still_persists_its_index() {
        let temp = tempfile::TempDir::new().unwrap();
        let project = temp.path().join("sub");
        write_file(&project, ".git", "gitdir: ../.git/modules/sub\n");
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");

        load_query_index(&project, false, &[], true, 0).expect("query index");

        assert!(
            project.join(".pmat/context.db").exists(),
            "a submodule checkout must keep persisting its index"
        );
    }

    /// `--rebuild-index` in a linked worktree stays in memory as well.
    #[test]
    fn linked_worktree_rebuild_index_gets_no_new_writes() {
        let temp = tempfile::TempDir::new().unwrap();
        let project = temp.path().to_path_buf();
        make_linked_worktree(&project);
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");
        write_file(&project, ".pmat/context.idx/manifest.json", "{}");
        let before = pmat_entries(&project);

        let index = load_query_index(&project, true, &[], true, 0).expect("query index");

        assert!(!index.all_functions().is_empty());
        assert_eq!(pmat_entries(&project), before);
    }

    /// (c) A normal checkout still persists its index.
    #[test]
    fn normal_checkout_query_still_persists_its_index() {
        let temp = tempfile::TempDir::new().unwrap();
        let project = temp.path().to_path_buf();
        std::fs::create_dir_all(project.join(".git")).unwrap();
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");

        load_query_index(&project, false, &[], true, 0).expect("query index");

        assert!(
            project.join(".pmat/context.db").exists(),
            "a normal checkout must keep persisting its index"
        );
    }

    #[test]
    fn test_rejects_multi_repo_container_directory_falsifier() {
        let tmp = tempfile::TempDir::new().expect("test step");
        std::fs::create_dir_all(tmp.path().join("repo_a/.git")).expect("test step");
        std::fs::create_dir_all(tmp.path().join("repo_b/.git")).expect("test step");
        let err = reject_multi_repo_container(tmp.path(), None)
            .expect_err("container dir with 2+ nested .git repos must be refused");
        let msg = err.to_string();
        assert!(msg.contains("multi-repo container"), "msg: {msg}");
        assert!(
            msg.contains("repo_a") && msg.contains("repo_b"),
            "msg: {msg}"
        );
    }

    #[test]
    fn test_accepts_single_repo_with_git_root() {
        let tmp = tempfile::TempDir::new().expect("test step");
        std::fs::create_dir_all(tmp.path().join(".git")).expect("test step");
        std::fs::create_dir_all(tmp.path().join("sub_a/.git")).expect("test step");
        std::fs::create_dir_all(tmp.path().join("sub_b/.git")).expect("test step");
        assert!(reject_multi_repo_container(tmp.path(), None).is_ok());
    }

    /// A subdirectory of a repository (e.g. a submodule folder) is not a
    /// multi-repo container.
    #[test]
    fn test_accepts_nested_repos_inside_an_enclosing_repo() {
        let tmp = tempfile::TempDir::new().expect("test step");
        std::fs::create_dir_all(tmp.path().join(".git")).expect("test step");
        std::fs::create_dir_all(tmp.path().join("vendor/a/.git")).expect("test step");
        std::fs::create_dir_all(tmp.path().join("vendor/b/.git")).expect("test step");
        let home = tempfile::TempDir::new().expect("test step");
        let vendor = tmp.path().join("vendor");
        assert!(reject_multi_repo_container(&vendor, Some(home.path())).is_ok());
    }

    #[test]
    fn test_dotfiles_repo_in_home_does_not_exempt_a_container() {
        let home = tempfile::TempDir::new().expect("test step");
        std::fs::create_dir_all(home.path().join(".git")).expect("test step");
        std::fs::create_dir_all(home.path().join("src/a/.git")).expect("test step");
        std::fs::create_dir_all(home.path().join("src/b/.git")).expect("test step");
        let src = home.path().join("src");
        assert!(reject_multi_repo_container(&src, Some(home.path())).is_err());
    }

    /// With no usable `$HOME` the walk up has nowhere to stop, so a dotfiles
    /// `.git` above the container must not vouch for it, wherever home lives.
    #[test]
    fn test_unknown_home_does_not_exempt_a_container() {
        let home = tempfile::TempDir::new().expect("test step");
        std::fs::create_dir_all(home.path().join(".git")).expect("test step");
        std::fs::create_dir_all(home.path().join("src/a/.git")).expect("test step");
        std::fs::create_dir_all(home.path().join("src/b/.git")).expect("test step");
        let src = home.path().join("src");
        let missing = home.path().join("no-such-home");
        assert!(
            reject_multi_repo_container(&src, None).is_err(),
            "HOME unset"
        );
        assert!(
            reject_multi_repo_container(&src, Some(&missing)).is_err(),
            "HOME missing"
        );
    }

    #[test]
    fn test_unavailable_lock_is_busy_and_writes_nothing() {
        let tmp = tempfile::TempDir::new().expect("test step");
        let project = tmp.path().to_path_buf();
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");
        // A file where the directory belongs: the lock cannot be opened.
        write_file(&project, ".pmat", "");
        let index_path = project.join(".pmat/context.idx");

        // An unopenable lock is busy, never "no writer": the write is skipped.
        assert!(matches!(save_lock(&index_path), Err(())));

        let db = index_path.with_extension("db");
        assert!(
            build_or_reuse_under_lock(&project, &index_path, &db, false, true, 0).is_err(),
            "a query whose lock cannot be opened must not build or write"
        );
        assert!(
            !db.exists(),
            "no context.db may be written over a possible live writer"
        );
    }

    /// An explicit subdirectory stays the scope of the query: widening it only
    /// for the index loader left every other consumer of `project_path` (raw
    /// search, enrichments, rename) joining root-relative paths onto the subdir.
    #[test]
    fn test_subdirectory_project_path_is_not_widened_to_repo_root() {
        let tmp = tempfile::TempDir::new().expect("test step");
        std::fs::create_dir_all(tmp.path().join(".git")).expect("test step");
        write_file(tmp.path(), "outside.rs", "fn outside() { let a = 1; }\n");
        write_file(tmp.path(), "sub/inside.rs", "fn inside() { let b = 2; }\n");

        let index =
            load_query_index(&tmp.path().join("sub"), false, &[], true, 0).expect("test step");

        assert!(index.get_function("inside.rs", "inside").is_some());
        assert_eq!(index.all_functions().len(), 1, "query scope was widened");
    }

    /// Taking the lock creates `.pmat/`, and the build may never finish
    /// (refusal, error, deadline), so the ignore rule has to come with it.
    #[test]
    fn test_lock_leaves_a_self_ignoring_pmat_dir() {
        let tmp = tempfile::TempDir::new().expect("test step");
        let _lock =
            super::super::index_lock::try_writer_lock(&tmp.path().join(".pmat/context.idx"))
                .expect("index lock must open")
                .expect("index lock must be free");
        assert!(tmp.path().join(".pmat/.gitignore").exists());
    }

    #[test]
    fn test_include_project_works_on_single_repo_and_refuses_container() {
        let tmp = tempfile::TempDir::new().expect("test step");
        let repo_a = tmp.path().join("repo_a");
        let repo_b = tmp.path().join("repo_b");
        std::fs::create_dir_all(repo_a.join(".git")).expect("test step");
        std::fs::create_dir_all(repo_b.join(".git")).expect("test step");
        write_file(&repo_a, "src/a.rs", "fn from_a() { let x = 1; }\n");
        write_file(&repo_b, "src/b.rs", "fn from_b() { let y = 2; }\n");

        // Build repo_b's index first so --include-project merges it cleanly.
        build_and_save(&repo_b);

        let merged = load_query_index(&repo_a, false, std::slice::from_ref(&repo_b), true, 0)
            .expect("single repo with --include-project must succeed");
        assert!(merged.get_function("src/a.rs", "from_a").is_some());
        assert!(
            merged
                .all_functions()
                .iter()
                .any(|f| f.function_name == "from_b"),
            "included project function must be merged"
        );

        // Multi-repo container root is still refused even with --include-project.
        let container_err = load_query_index(
            &tmp.path().to_path_buf(),
            false,
            std::slice::from_ref(&repo_a),
            true,
            0,
        )
        .err()
        .expect("multi-repo container must be refused even with --include-project");
        assert!(
            container_err.to_string().contains("multi-repo container"),
            "unexpected error: {container_err}"
        );
    }

    /// A second writer must not rebuild while another holds the lock: it returns
    /// at once with an error, and writes nothing.
    #[test]
    fn test_cold_build_skips_while_another_writer_holds_the_lock() {
        let tmp = tempfile::TempDir::new().expect("test step");
        let project = tmp.path().to_path_buf();
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");
        let index_path = project.join(".pmat/context.idx");
        let holder = super::super::index_lock::try_writer_lock(&index_path)
            .expect("test step")
            .expect("test step");

        let db = index_path.with_extension("db");
        let skipped = build_or_reuse_under_lock(&project, &index_path, &db, false, true, 0);
        assert!(skipped.is_err(), "build proceeded while the lock was held");
        assert!(
            !db.exists(),
            "the skipped writer must not write the database"
        );

        drop(holder);
        wait_for_writer_release(&index_path);
        let index = build_or_reuse_under_lock(&project, &index_path, &db, false, true, 0)
            .expect("test step");
        assert_eq!(index.all_functions().len(), 1);
    }

    /// Poll the writer lock until it is free, for at most 5 s, in 10 ms steps.
    ///
    /// A lock file descriptor can outlive its guard for a moment: a parallel test
    /// that spawns a child process holds a copy of the fd until the child execs.
    /// Waiting for the release makes the post-release assertions deterministic.
    /// The held-lock assertions never use this helper.
    fn wait_for_writer_release(index_path: &Path) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !writer_lock_free(index_path) {
            assert!(
                std::time::Instant::now() < deadline,
                "writer lock still held 5 s after its guard was dropped"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// Take and release the writer lock once; `true` when it was free.
    fn writer_lock_free(index_path: &Path) -> bool {
        match super::super::index_lock::try_writer_lock(index_path) {
            Ok(Some(guard)) => {
                drop(guard);
                true
            }
            Ok(None) => false,
            Err(e) => panic!("cannot open the writer lock: {e:?}"),
        }
    }

    #[test]
    fn test_max_files_cap_enforced_on_cold_and_incremental_builds() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let project = tmp.path().to_path_buf();
        for i in 0..5usize {
            write_file(
                &project,
                &format!("src/f{i}.rs"),
                &format!("fn f{i}() {{}}\n"),
            );
        }

        // Cold build with cap 3 refuses 5-file repo.
        let err = load_query_index(&project, true, &[], true, 3)
            .err()
            .expect("cold build exceeding --max-files must fail");
        assert!(
            err.to_string()
                .contains("refusing to index more than 3 source files"),
            "unexpected error: {err}"
        );

        // Cold build with exact cap 5 succeeds.
        wait_for_writer_release(&project.join(".pmat/context.idx"));
        let built = load_query_index(&project, true, &[], true, 5)
            .expect("cold build at exact --max-files boundary must succeed");
        assert_eq!(built.manifest().file_count, 5);

        // Adding a 6th file makes incremental update with cap 5 fail loudly.
        write_file(&project, "src/f5.rs", "fn f5() {}\n");
        wait_for_writer_release(&project.join(".pmat/context.idx"));
        let inc_err = load_query_index(&project, false, &[], true, 5)
            .err()
            .expect("incremental update exceeding --max-files must fail");
        assert!(
            inc_err
                .to_string()
                .contains("refusing to index more than 5 source files"),
            "unexpected incremental error: {inc_err}"
        );

        // Cap 0 disables the limit.
        let unlimited = load_query_index(&project, false, &[], true, 0)
            .expect("--max-files 0 must allow unlimited files");
        assert_eq!(unlimited.manifest().file_count, 6);
    }

    /// Every file under `dir` with its bytes, for "this run wrote nothing" checks.
    fn snapshot(dir: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    out.extend(snapshot(&path));
                } else if let Ok(bytes) = std::fs::read(&path) {
                    out.push((path, bytes));
                }
            }
        }
        out.sort();
        out
    }

    /// A linked worktree (`.git` is a file) with a base index and two dirty
    /// edits, one changed and one untracked: the query must see both and must
    /// leave `.pmat/` byte-identical.
    #[test]
    fn test_worktree_overlay_finds_dirty_edits_and_writes_no_pmat() {
        let temp = tempfile::TempDir::new().expect("test step");
        let project = temp.path().to_path_buf();
        std::fs::write(
            project.join(".git"),
            "gitdir: /nonexistent/.git/worktrees/x\n",
        )
        .expect("test step");
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");
        write_file(&project, "src/b.rs", "fn beta() { let b = 2; }\n");
        build_and_save(&project);
        let before = snapshot(&project.join(".pmat"));

        write_file(
            &project,
            "src/a.rs",
            "fn alpha() { let a = 1; }\nfn modified_fn() { let m = 3; }\n",
        );
        write_file(&project, "src/new.rs", "fn fresh_fn() { let f = 4; }\n");

        let index = load_query_index(&project, false, &[], true, 0).expect("test step");
        assert!(
            index.get_function("src/a.rs", "modified_fn").is_some(),
            "tracked edit missing from the overlay"
        );
        assert!(
            index.get_function("src/new.rs", "fresh_fn").is_some(),
            "untracked file missing from the overlay"
        );
        assert_eq!(
            snapshot(&project.join(".pmat")),
            before,
            "the overlay wrote into .pmat"
        );
    }

    /// Merging siblings for a query must not write a `workspace.db` (a full
    /// copy of the merged rows next to `context.db`).
    #[test]
    fn test_query_never_writes_workspace_db() {
        let temp = tempfile::TempDir::new().expect("test step");
        let project = temp.path().join("project");
        let sibling = temp.path().join("sibling");
        write_file(&project, "src/a.rs", "fn alpha() { let a = 1; }\n");
        write_file(&sibling, "src/s.rs", "fn from_sibling() { let s = 1; }\n");
        build_and_save(&project);
        build_and_save(&sibling);

        let merged = load_query_index(&project, false, std::slice::from_ref(&sibling), true, 0)
            .expect("test step");
        // Sibling paths are prefixed with the project name on merge.
        assert!(merged
            .all_functions()
            .iter()
            .any(|f| f.function_name == "from_sibling"));
        assert!(!project.join(".pmat/workspace.db").exists());
        assert!(!project.join(".pmat/workspace.idx").exists());
    }

    #[test]
    fn test_resolve_max_files_env_and_owned_fallback() {
        // Library env parser defaults to 0 (unlimited) on unset/invalid values,
        // and honors explicit non-negative integers.
        assert_eq!(AgentContextIndex::resolve_max_files_env(None), 0);
        assert_eq!(AgentContextIndex::resolve_max_files_env(Some("0")), 0);
        assert_eq!(AgentContextIndex::resolve_max_files_env(Some("42")), 42);
        assert_eq!(AgentContextIndex::resolve_max_files_env(Some(" 100 ")), 100);
        assert_eq!(AgentContextIndex::resolve_max_files_env(Some("abc")), 0);
        assert_eq!(AgentContextIndex::resolve_max_files_env(Some(" ")), 0);
        assert_eq!(AgentContextIndex::resolve_max_files_env(Some("-1")), 0);

        // Pin legacy `build_incremental_owned` fallback when an explicit env cap
        // is exceeded: returns previous index unchanged rather than panicking,
        // and updates normally when env is unset/unlimited.
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let project = tmp.path().to_path_buf();
        for i in 0..3usize {
            write_file(
                &project,
                &format!("src/g{i}.rs"),
                &format!("fn g{i}() {{}}\n"),
            );
        }
        let existing =
            AgentContextIndex::build_with_max_files(&project, 3).expect("initial 3-file build");
        assert_eq!(existing.manifest().file_count, 3);

        write_file(&project, "src/g3.rs", "fn g3() {}\n");
        let kept =
            AgentContextIndex::build_incremental_owned_with_env(&project, existing, Some("3"));
        assert_eq!(
            kept.manifest().file_count,
            3,
            "exceeding explicit env cap in legacy owned API must preserve existing index"
        );

        let updated = AgentContextIndex::build_incremental_owned_with_env(&project, kept, None);
        assert_eq!(
            updated.manifest().file_count,
            4,
            "unset env in legacy owned API must remain unlimited and index the new file"
        );
    }
}
