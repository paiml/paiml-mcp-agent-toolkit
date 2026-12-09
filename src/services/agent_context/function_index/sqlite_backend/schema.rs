#![cfg_attr(coverage_nightly, coverage(off))]

//! Database schema creation and connection setup.
//!
//! Handles opening SQLite connections with optimal pragmas and creating
//! all tables, indexes, and the FTS5 virtual table.

use rusqlite::{Connection, OpenFlags};
use std::path::Path;

/// Database schema version for migration tracking.
///
/// Bumped 2.0.0 → 3.0.0 in v3.30.0: the `functions.tdg_score` column changed
/// meaning (0-10 lower-is-better debt → 0-100 higher-is-better quality, the
/// scale `pmat tdg` reports) and `tdg_grade` widened from five letters to
/// `crate::tdg::Grade`'s eleven. The column layout is unchanged, so the version
/// alone would not stop a stale database from loading; the authoritative guard
/// is the `tdg_scale` metadata key checked by `stored_scale_is_current`.
pub(crate) const SCHEMA_VERSION: &str = "3.0.0";

/// Default SQLite mmap cap: 256 MiB (FS-2026-PMAT; reduced from 2 GiB so
/// concurrent `pmat query` processes cannot map multi-gigabyte slices into RSS).
pub(crate) const DEFAULT_MMAP_CAP_BYTES: i64 = 268_435_456;

/// Maximum configurable SQLite mmap cap (2 GiB) via `PMAT_SQLITE_MMAP_MB`.
pub(crate) const MAX_MMAP_CAP_BYTES: i64 = 2_147_483_648;

/// Default SQLite page cache size in KiB (`-64000` KiB = 62.5 MiB), preserving
/// SQLite's historical `-64000` default and `f068_cache_size`.
pub(crate) const DEFAULT_CACHE_SIZE_KIB: i64 = 64_000;

/// Minimum configurable SQLite page cache size in KiB (2 MiB = `-2048` KiB).
pub(crate) const MIN_CACHE_SIZE_KIB: i64 = 2_048;

/// Maximum configurable SQLite page cache size in KiB (1024 MiB = `-1048576` KiB).
pub(crate) const MAX_CACHE_SIZE_KIB: i64 = 1_048_576;

/// Compute bounded SQLite `PRAGMA mmap_size` in bytes.
///
/// Respects `env_mmap_mb` (`PMAT_SQLITE_MMAP_MB`): `"0"` disables mmap,
/// positive integers cap mmap at `min(mb * 1 MiB, 2 GiB)`, and unset/invalid
/// values default to 256 MiB. For existing files, maps 125% of file size
/// capped at the effective limit; for new/empty files, uses the effective limit.
pub(crate) fn compute_mmap_size_with_env(db_path: &Path, env_mmap_mb: Option<&str>) -> i64 {
    let cap = match env_mmap_mb.and_then(|raw| raw.trim().parse::<u64>().ok()) {
        Some(0) => return 0,
        Some(mb) => mb.saturating_mul(1_048_576).min(MAX_MMAP_CAP_BYTES as u64) as i64,
        None => DEFAULT_MMAP_CAP_BYTES,
    };
    let file_size = std::fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    if file_size > 0 {
        let scaled = (file_size.min(i64::MAX as u64) as i64).saturating_mul(5) / 4;
        scaled.min(cap)
    } else {
        cap
    }
}

/// Compute bounded SQLite `PRAGMA cache_size` (negative KiB of 1024 bytes).
///
/// When `env_cache_mb` (`PMAT_SQLITE_CACHE_MB`) is set to an integer MiB value,
/// converts exact MiB to KiB (`mb * 1024`) and clamps to `2..=1024` MiB
/// (`-2048..=-1048576` KiB). When unset or invalid, returns `-64000` KiB
/// (62.5 MiB, preserving `f068_cache_size`).
pub(crate) fn compute_cache_size_with_env(env_cache_mb: Option<&str>) -> i64 {
    let kib = match env_cache_mb.and_then(|raw| raw.trim().parse::<u64>().ok()) {
        Some(mb) => (mb.saturating_mul(1_024).min(MAX_CACHE_SIZE_KIB as u64) as i64)
            .clamp(MIN_CACHE_SIZE_KIB, MAX_CACHE_SIZE_KIB),
        None => DEFAULT_CACHE_SIZE_KIB,
    };
    -kib
}

/// Open or create a SQLite index database at the given path (read-write).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn open_db(db_path: &Path) -> Result<Connection, String> {
    let mmap_env = std::env::var("PMAT_SQLITE_MMAP_MB").ok();
    let cache_env = std::env::var("PMAT_SQLITE_CACHE_MB").ok();
    open_db_with_pragma_env(db_path, mmap_env.as_deref(), cache_env.as_deref())
}

pub(crate) fn open_db_with_pragma_env(
    db_path: &Path,
    env_mmap_mb: Option<&str>,
    env_cache_mb: Option<&str>,
) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Failed to open index DB: {e}"))?;

    let mmap_size = compute_mmap_size_with_env(db_path, env_mmap_mb);
    let cache_size = compute_cache_size_with_env(env_cache_mb);
    conn.execute_batch(&format!(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA cache_size = {cache_size};
         PRAGMA mmap_size = {mmap_size};
         PRAGMA temp_store = MEMORY;",
    ))
    .map_err(|e| format!("Failed to set pragmas: {e}"))?;

    Ok(conn)
}

/// Open an existing SQLite index database in strict read-only mode.
///
/// Never mutates the database or journal mode (no `PRAGMA journal_mode = WAL`),
/// so concurrent queries cannot advance `context.db` mtime or contend for write locks.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn open_db_readonly(db_path: &Path) -> Result<Connection, String> {
    let mmap_env = std::env::var("PMAT_SQLITE_MMAP_MB").ok();
    let cache_env = std::env::var("PMAT_SQLITE_CACHE_MB").ok();
    open_db_readonly_with_pragma_env(db_path, mmap_env.as_deref(), cache_env.as_deref())
}

pub(crate) fn open_db_readonly_with_pragma_env(
    db_path: &Path,
    env_mmap_mb: Option<&str>,
    env_cache_mb: Option<&str>,
) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Failed to open index DB read-only: {e}"))?;

    let mmap_size = compute_mmap_size_with_env(db_path, env_mmap_mb);
    let cache_size = compute_cache_size_with_env(env_cache_mb);
    conn.execute_batch(&format!(
        "PRAGMA busy_timeout = 5000;
         PRAGMA cache_size = {cache_size};
         PRAGMA mmap_size = {mmap_size};
         PRAGMA temp_store = MEMORY;",
    ))
    .map_err(|e| format!("Failed to set read-only pragmas: {e}"))?;

    Ok(conn)
}

/// Create all tables and indexes if they don't exist.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn create_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS functions (
            id INTEGER PRIMARY KEY,
            file_path TEXT NOT NULL,
            function_name TEXT NOT NULL,
            signature TEXT NOT NULL,
            definition_type TEXT NOT NULL DEFAULT 'Function',
            doc_comment TEXT,
            source TEXT NOT NULL,
            start_line INTEGER NOT NULL,
            end_line INTEGER NOT NULL,
            language TEXT NOT NULL,
            checksum TEXT NOT NULL,
            tdg_score REAL NOT NULL DEFAULT 0.0,
            tdg_grade TEXT NOT NULL DEFAULT 'A',
            complexity INTEGER NOT NULL DEFAULT 1,
            cognitive_complexity INTEGER NOT NULL DEFAULT 1,
            big_o TEXT NOT NULL DEFAULT 'O(1)',
            satd_count INTEGER NOT NULL DEFAULT 0,
            loc INTEGER NOT NULL DEFAULT 0,
            commit_count INTEGER NOT NULL DEFAULT 0,
            churn_score REAL NOT NULL DEFAULT 0.0,
            clone_count INTEGER NOT NULL DEFAULT 0,
            pattern_diversity REAL NOT NULL DEFAULT 0.0,
            fault_annotations TEXT NOT NULL DEFAULT '[]',
            contract_level TEXT,
            contract_equation TEXT
        );

        CREATE TABLE IF NOT EXISTS call_graph (
            caller_id INTEGER NOT NULL REFERENCES functions(id),
            callee_id INTEGER NOT NULL REFERENCES functions(id),
            PRIMARY KEY (caller_id, callee_id)
        ) WITHOUT ROWID;

        CREATE TABLE IF NOT EXISTS graph_metrics (
            function_id INTEGER PRIMARY KEY REFERENCES functions(id),
            pagerank REAL NOT NULL DEFAULT 0.0,
            centrality REAL NOT NULL DEFAULT 0.0,
            in_degree INTEGER NOT NULL DEFAULT 0,
            out_degree INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS metadata (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_functions_file ON functions(file_path);
        CREATE INDEX IF NOT EXISTS idx_functions_name ON functions(function_name);
        CREATE INDEX IF NOT EXISTS idx_functions_lang ON functions(language);
        CREATE INDEX IF NOT EXISTS idx_functions_grade ON functions(tdg_grade);
        CREATE INDEX IF NOT EXISTS idx_call_graph_callee ON call_graph(callee_id);

        CREATE TABLE IF NOT EXISTS entropy_violations (
            id INTEGER PRIMARY KEY,
            file_path TEXT NOT NULL,
            pattern_type TEXT NOT NULL,
            pattern_hash TEXT NOT NULL,
            repetitions INTEGER NOT NULL,
            variation_score REAL NOT NULL,
            estimated_loc_reduction INTEGER NOT NULL,
            severity TEXT NOT NULL,
            example_code TEXT,
            UNIQUE(file_path, pattern_hash)
        );

        CREATE TABLE IF NOT EXISTS provability_scores (
            id INTEGER PRIMARY KEY,
            function_id INTEGER,
            file_path TEXT NOT NULL,
            function_name TEXT NOT NULL,
            provability_score REAL NOT NULL,
            verified_properties INTEGER DEFAULT 0,
            FOREIGN KEY (function_id) REFERENCES functions(id)
        );

        CREATE TABLE IF NOT EXISTS quality_violations (
            id INTEGER PRIMARY KEY,
            check_type TEXT NOT NULL,
            severity TEXT NOT NULL,
            file_path TEXT NOT NULL,
            line INTEGER,
            message TEXT NOT NULL,
            details_json TEXT,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );

        CREATE INDEX IF NOT EXISTS idx_entropy_file ON entropy_violations(file_path);
        CREATE INDEX IF NOT EXISTS idx_entropy_severity ON entropy_violations(severity);
        CREATE INDEX IF NOT EXISTS idx_provability_score ON provability_scores(provability_score);
        CREATE INDEX IF NOT EXISTS idx_provability_file ON provability_scores(file_path);
        CREATE INDEX IF NOT EXISTS idx_qv_check_type ON quality_violations(check_type);
        CREATE INDEX IF NOT EXISTS idx_qv_file ON quality_violations(file_path);
        CREATE INDEX IF NOT EXISTS idx_qv_severity ON quality_violations(severity);",
    )
    .map_err(|e| format!("Failed to create schema: {e}"))?;

    // FTS5 virtual table for BM25 search (standalone, not content-synced)
    // porter tokenizer provides stemming (Porter, 1980)
    conn.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS functions_fts USING fts5(
            function_name,
            signature,
            doc_comment,
            file_path,
            identifiers,
            tokenize='porter unicode61 remove_diacritics 2'
        );",
    )
    .map_err(|e| format!("Failed to create FTS5 table: {e}"))?;

    // Note: Document index tables (`documents`, `documents_fts`, `doc_files`)
    // now live in `.pmat/documents.db` (GH-2157), NOT `context.db`. Omitting
    // them here ensures every `save_to_sqlite` produces a clean `context.db`
    // without orphaned legacy document tables.

    Ok(())
}

// R30: the "was this written on the current TDG scale?" predicate used to live
// here as `stored_scale_is_current`, a second decision point beside the blob
// path's inline manifest comparison — and `pmat sql` had no third. It now lives
// once, in `super::super::scale_guard`, which owns both the reader
// (`db_scale`) and the verdict (`stale_scale_reason`).

/// Check if the database has a valid v2.0 schema (all required tables exist),
/// surfacing SQLite read/lock/hot-journal errors as `Err` instead of `false`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn check_schema_valid(conn: &Connection) -> Result<bool, String> {
    let count: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('functions', 'metadata', 'call_graph', 'graph_metrics')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("SQLite schema query failed: {e}"))?;
    Ok(count == 4)
}

/// Check if the database has a valid v2.0 schema (all required tables exist).
#[cfg(test)]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn has_valid_schema(conn: &Connection) -> bool {
    check_schema_valid(conn).unwrap_or(false)
}

#[cfg(test)]
mod pragma_memory_cap_tests {
    use super::*;

    #[test]
    fn compute_mmap_size_defaults_to_256mib_and_respects_env_overrides() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let missing = tmp.path().join("new.db");

        // Unset/invalid env uses 256 MiB default cap.
        assert_eq!(
            compute_mmap_size_with_env(&missing, None),
            DEFAULT_MMAP_CAP_BYTES
        );
        assert_eq!(
            compute_mmap_size_with_env(&missing, Some("bogus")),
            DEFAULT_MMAP_CAP_BYTES
        );

        // "0" disables mmap completely.
        assert_eq!(compute_mmap_size_with_env(&missing, Some("0")), 0);

        // Explicit smaller cap (16 MiB) and upper clamp at 2 GiB.
        assert_eq!(
            compute_mmap_size_with_env(&missing, Some("16")),
            16 * 1_048_576
        );
        assert_eq!(
            compute_mmap_size_with_env(&missing, Some("99999")),
            MAX_MMAP_CAP_BYTES
        );

        // Existing small file maps 125% of file size, bounded by cap.
        let small = tmp.path().join("small.db");
        std::fs::write(&small, vec![0u8; 4096]).expect("write small db");
        assert_eq!(compute_mmap_size_with_env(&small, None), 5120);
        assert_eq!(compute_mmap_size_with_env(&small, Some("0")), 0);
    }

    #[test]
    fn compute_cache_size_defaults_to_64000kib_and_clamps_env_overrides() {
        assert_eq!(compute_cache_size_with_env(None), -DEFAULT_CACHE_SIZE_KIB);
        assert_eq!(
            compute_cache_size_with_env(Some("not-a-num")),
            -DEFAULT_CACHE_SIZE_KIB
        );
        assert_eq!(compute_cache_size_with_env(Some("16")), -16_384);
        assert_eq!(compute_cache_size_with_env(Some("0")), -MIN_CACHE_SIZE_KIB);
        assert_eq!(
            compute_cache_size_with_env(Some("99999")),
            -MAX_CACHE_SIZE_KIB
        );
    }

    #[test]
    fn open_db_and_readonly_apply_bounded_sqlite_pragmas() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let db = tmp.path().join("bounded.db");

        let rw = open_db_with_pragma_env(&db, Some("0"), Some("16")).expect("open rw");
        let rw_cache: i64 = rw
            .query_row("PRAGMA cache_size", [], |r| r.get(0))
            .expect("query rw cache_size");
        let rw_mmap: i64 = rw
            .query_row("PRAGMA mmap_size", [], |r| r.get(0))
            .expect("query rw mmap_size");
        assert_eq!(rw_cache, -16_384);
        assert_eq!(rw_mmap, 0);
        drop(rw);

        let ro = open_db_readonly_with_pragma_env(&db, Some("0"), Some("8")).expect("open ro");
        let ro_cache: i64 = ro
            .query_row("PRAGMA cache_size", [], |r| r.get(0))
            .expect("query ro cache_size");
        let ro_mmap: i64 = ro
            .query_row("PRAGMA mmap_size", [], |r| r.get(0))
            .expect("query ro mmap_size");
        assert_eq!(ro_cache, -8_192);
        assert_eq!(ro_mmap, 0);
    }
}
