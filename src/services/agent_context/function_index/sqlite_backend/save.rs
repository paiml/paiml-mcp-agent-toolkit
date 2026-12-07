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

    // Atomic rename into place (same filesystem, so this is atomic on POSIX).
    std::fs::rename(&tmp_path, db_path)
        .map_err(|e| format!("Failed to rename temp DB into place: {e}"))?;

    // Remove any stale -wal/-shm sidecars belonging to the previous DB file.
    // Because the newly renamed DB is in DELETE mode, a leftover -wal from an
    // older or crashed WAL-mode writer would otherwise be replayed onto the
    // new DB by the next reader, causing SQLite corruption. Concurrent
    // read-only readers that already opened the old inode keep their open
    // file descriptors on POSIX.
    remove_sqlite_sidecars(db_path);

    eprintln!(
        "  SQLite index saved: {} functions, {} call edges, {}",
        functions.len(),
        calls.values().map(|v| v.len()).sum::<usize>(),
        humanize_bytes(db_path.metadata().map(|m| m.len()).unwrap_or(0)),
    );

    Ok(())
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
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
