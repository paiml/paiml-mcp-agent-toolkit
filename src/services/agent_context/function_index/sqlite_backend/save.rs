#![cfg_attr(coverage_nightly, coverage(off))]

//! Atomic save of the full index to a SQLite database.
//!
//! Builds a temporary DB then renames into place to prevent concurrent
//! readers from seeing a partial/empty file.

use super::insert::{
    insert_call_graph, insert_coverage_off_files, insert_functions, insert_graph_metrics,
    insert_metadata,
};
use super::schema::{create_schema, open_db};
use super::types::*;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Save the full index to a SQLite database.
///
/// Uses atomic write: builds a temporary DB, then renames into place.
/// This prevents concurrent readers from seeing a partial/empty file.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn save_to_sqlite(
    db_path: &Path,
    functions: &[FunctionEntry],
    calls: &HashMap<usize, Vec<usize>>,
    graph_metrics: &[GraphMetrics],
    manifest: &IndexManifest,
    coverage_off_files: &HashSet<String>,
) -> Result<(), String> {
    // Process-unique scratch path: a fixed shared name (`.db.tmp`) lets two
    // concurrent savers build into the same scratch file and rename each
    // other's half-built DB into place.
    let tmp_path = crate::utils::scratch::scratch_path(db_path);

    // Reclaim scratch DBs orphaned by crashed/killed saves (they can be
    // hundreds of MB); the 1h age guard protects concurrent live savers
    crate::utils::scratch::sweep_stale_scratch(db_path, std::time::Duration::from_secs(3600));
    let _ = std::fs::remove_file(&tmp_path);

    let conn = open_db(&tmp_path)?;
    create_schema(&conn)?;
    insert_functions(&conn, functions)?;
    insert_call_graph(&conn, calls)?;
    insert_graph_metrics(&conn, graph_metrics)?;
    insert_metadata(&conn, manifest)?;
    insert_coverage_off_files(&conn, coverage_off_files)?;

    // Flush WAL and switch scratch DB to DELETE journal mode so it ships as a
    // single self-contained file without sidecar -wal/-shm files.
    conn.execute_batch(
        "PRAGMA wal_checkpoint(TRUNCATE);
         PRAGMA journal_mode = DELETE;",
    )
    .map_err(|e| format!("Failed to finalize scratch DB journal mode: {e}"))?;

    // Close connection before rename
    drop(conn);

    // Clean up any sidecar files left by the scratch DB before rename
    remove_sqlite_sidecars(&tmp_path);

    // Durable before rename: a crash after the rename must not leave a torn DB
    // under the final name.
    std::fs::File::open(&tmp_path)
        .and_then(|f| f.sync_all())
        .map_err(|e| format!("Failed to sync temp DB: {e}"))?;

    // Atomic rename into place (same filesystem, so this is atomic on POSIX).
    std::fs::rename(&tmp_path, db_path)
        .map_err(|e| format!("Failed to rename temp DB into place: {e}"))?;
    // The rename is only durable once its directory entry is fsynced.
    sync_parent_dir(db_path)?;

    // Remove the -wal/-shm at `db_path`. They belong to the PREVIOUS file
    // (the new one is in DELETE mode and has none), and SQLite opens a DB in
    // WAL mode whenever a `-wal` exists beside it, so leaving one would make the
    // next opener replay the old file's frames onto the new file: corruption.
    //
    // What this does to a connection still open on the OLD file:
    // - Once it has read, it holds the old `-wal` open and the old `-shm`
    //   mapped. Unlinking a path does not close those (POSIX), so it keeps
    //   reading its old snapshot until it closes; it never re-resolves the
    //   sidecar paths. On close SQLite sees the DB file was renamed and skips
    //   deleting sidecars by path, so it cannot remove anything the new DB owns.
    //   `test_save_to_sqlite_keeps_open_old_reader_working` checks this.
    // - Residual race: a connection that opened the old file but has not read
    //   yet resolves the sidecar paths on its first read and finds them gone.
    //   The readers here run that first read right after opening
    //   (`check_schema_valid`), so the window is open-to-first-read, and an
    //   error there makes `try_load_sqlite_candidate` keep the DB and fall
    //   back rather than delete it. Keeping the sidecars instead would corrupt
    //   every later reader of the new file, which is the worse failure.
    remove_sqlite_sidecars(db_path);

    crate::status_eprintln!(
        "  SQLite index saved: {} functions, {} call edges, {}",
        functions.len(),
        calls.values().map(|v| v.len()).sum::<usize>(),
        humanize_bytes(db_path.metadata().map(|m| m.len()).unwrap_or(0)),
    );

    Ok(())
}

/// Flush the directory entry of `path` to disk.
///
/// `rename(2)` is atomic, but the new directory entry is durable only once the
/// containing directory is fsynced; without this a power loss after a save can
/// bring back the old name.
pub(crate) fn sync_parent_dir(path: &Path) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|e| format!("Failed to sync directory {}: {e}", dir.display()))
}

/// Remove SQLite `-wal` and `-shm` sidecar files for `db_path` if present.
fn remove_sqlite_sidecars(db_path: &Path) {
    let mut wal = db_path.as_os_str().to_os_string();
    wal.push("-wal");
    let _ = std::fs::remove_file(wal);

    let mut shm = db_path.as_os_str().to_os_string();
    shm.push("-shm");
    let _ = std::fs::remove_file(shm);
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn humanize_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if (bytes as f64 / 1024.0) < 1023.95 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if (bytes as f64 / (1024.0 * 1024.0)) < 1023.95 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod humanize_bytes_tests {
    use super::humanize_bytes;

    #[test]
    fn zero_and_sub_kib_values_are_shown_in_bytes() {
        assert_eq!(humanize_bytes(0), "0 B");
        assert_eq!(humanize_bytes(1023), "1023 B");
    }

    #[test]
    fn kib_range_starts_at_1024_with_one_decimal() {
        assert_eq!(humanize_bytes(1024), "1.0 KB");
        assert_eq!(humanize_bytes(1536), "1.5 KB");
    }

    #[test]
    fn kb_figure_that_would_round_to_1024_moves_to_mb() {
        assert_eq!(humanize_bytes(1048524), "1023.9 KB");
        assert_eq!(humanize_bytes(1048525), "1.0 MB");
        assert_eq!(humanize_bytes(1024 * 1024 - 1), "1.0 MB");
    }

    #[test]
    fn mib_range_starts_at_one_mib_with_one_decimal() {
        assert_eq!(humanize_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(humanize_bytes(3 * 1024 * 1024 + 512 * 1024), "3.5 MB");
    }

    #[test]
    fn mb_figure_that_would_round_to_1024_moves_to_gb() {
        assert_eq!(humanize_bytes(1073689395), "1023.9 MB");
        assert_eq!(humanize_bytes(1073689396), "1.0 GB");
        assert_eq!(humanize_bytes(1024 * 1024 * 1024), "1.0 GB");
        assert_eq!(
            humanize_bytes(5 * 1024 * 1024 * 1024 + 512 * 1024 * 1024),
            "5.5 GB"
        );
    }
}
