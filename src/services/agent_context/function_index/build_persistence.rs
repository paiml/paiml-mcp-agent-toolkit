/// Enrich functions with contract metadata from SQLite (optional columns).
///
/// Handles old schema gracefully — if contract_level/contract_equation
/// columns don't exist, silently skips enrichment.
fn enrich_contract_metadata(conn: &rusqlite::Connection, functions: &mut [FunctionEntry]) {
    let query = "SELECT id, contract_level, contract_equation FROM functions WHERE contract_level IS NOT NULL ORDER BY id";
    let Ok(mut stmt) = conn.prepare(query) else {
        return; // Column doesn't exist in old schema — skip
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)? as usize,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
        ))
    }) else {
        return;
    };
    for row in rows.flatten() {
        let (id, level, equation) = row;
        if id >= 1 && id <= functions.len() {
            functions[id - 1].quality.contract_level = level;
            functions[id - 1].quality.contract_equation = equation;
        }
    }
}

/// Serialize a manifest to `<index_path>/manifest.json` atomically.
///
/// Writes `manifest.json.tmp` beside the target and renames it over the
/// destination. The temp file is created (not just opened), so a directory
/// that cannot be written fails HERE rather than silently truncating an
/// existing manifest in place — which is how a failed incremental save used to
/// look like a successful one.
fn write_manifest_atomically(index_path: &Path, manifest: &IndexManifest) -> Result<(), String> {
    let manifest_json = serde_json::to_string_pretty(manifest)
        .map_err(|e| format!("Failed to serialize manifest: {e}"))?;
    let tmp = index_path.join("manifest.json.tmp");
    let mut file = fs::File::create(&tmp).map_err(|e| format!("Failed to write manifest: {e}"))?;
    std::io::Write::write_all(&mut file, manifest_json.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("Failed to write manifest: {e}"))?;
    fs::rename(&tmp, index_path.join("manifest.json")).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to replace manifest: {e}")
    })?;
    super::sqlite_backend::sync_parent_dir(&index_path.join("manifest.json"))
}

/// Reject an index whose `manifest.json` is present but not parseable.
///
/// The SQLite fast path reads its metadata from `context.db` and never opens
/// `manifest.json`, so a manifest torn by a crash mid-save was invisible: the
/// index kept serving rows from a database whose companion record of what was
/// indexed no longer said anything. Half a manifest is not a manifest — the
/// pair is treated as corrupt and the caller rebuilds.
fn check_manifest_integrity(index_path: &Path) -> Result<(), String> {
    let manifest_file = index_path.join("manifest.json");
    if !manifest_file.exists() {
        return Ok(());
    }
    let raw = fs::read_to_string(&manifest_file).map_err(|e| {
        format!(
            "manifest.json at {} is unreadable: {e}",
            index_path.display()
        )
    })?;
    serde_json::from_str::<IndexManifest>(&raw)
        .map(|_| ())
        .map_err(|e| {
            format!(
                "manifest.json at {} is torn or corrupt ({e})",
                index_path.display()
            )
        })
}

/// Refuse a pair whose `context.db` was written AFTER its `manifest.json`.
///
/// [`AgentContextIndex::save`] writes the database first and renames the
/// manifest over the old one last, so in a pair produced by one save the
/// manifest's mtime is never older than the database's. A database that is
/// newer therefore had a writer the manifest knows nothing about: a save that
/// died between the two writes, a `.db` restored from a backup beside an
/// untouched manifest, a second process. The manifest still describes the
/// previous contents, and the SQLite fast path would serve rows from the newer
/// database under it.
///
/// The two FILE mtimes are compared, not `built_at` against the db's mtime:
/// `built_at` is the moment the build STARTED, which necessarily predates
/// writing either artifact, so a clean pair would fail that comparison every
/// time. Comparing the two writes to each other is the only form of the
/// question that a clean save answers "no".
///
/// A missing artifact is not this function's problem (the blob path and the
/// scale guard report those), and a metadata error is treated as no evidence.
fn check_manifest_not_older_than_db(index_path: &Path) -> Result<(), String> {
    let manifest_file = index_path.join("manifest.json");
    let db_file = index_path.with_extension("db");
    let (Ok(manifest_meta), Ok(db_meta)) = (fs::metadata(&manifest_file), fs::metadata(&db_file))
    else {
        return Ok(());
    };
    let (Ok(manifest_mtime), Ok(db_mtime)) = (manifest_meta.modified(), db_meta.modified()) else {
        return Ok(());
    };
    if db_mtime > manifest_mtime && !db_describes_manifest(index_path, &db_file) {
        return Err(format!(
            "the index is stale: {} was written after {}, so the manifest does not describe the database",
            db_file.display(),
            manifest_file.display()
        ));
    }
    Ok(())
}

/// True when the database holds the same save as the manifest beside it.
///
/// A later write that leaves the saved contents alone (the quality gate adds
/// rows to this database) moves the db's mtime without changing what it
/// indexed, so the mtime alone is not evidence of a foreign writer. The stored
/// `built_at` names the save: equal means one save, different means the pair
/// was split. Any read failure counts as a split, as it did before this check.
fn db_describes_manifest(index_path: &Path, db_file: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(index_path.join("manifest.json")) else {
        return false;
    };
    let Ok(manifest) = serde_json::from_str::<IndexManifest>(&raw) else {
        return false;
    };
    let Ok(conn) = super::sqlite_backend::open_db_readonly(db_file) else {
        return false;
    };
    super::sqlite_backend::load_metadata(&conn)
        .is_ok_and(|stored| stored.built_at == manifest.built_at)
}

impl AgentContextIndex {
    /// Save index to directory
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn save(&self, index_path: &Path) -> Result<(), String> {
        fs::create_dir_all(index_path)
            .map_err(|e| format!("Failed to create index directory: {e}"))?;

        // Phase 3 (#159): Write only SQLite + FTS5 index (no more LZ4 blob)
        // context.db lives alongside context.idx directory.
        //
        // The DATABASE goes first and the manifest last, because that is what
        // makes "the db is newer than the manifest" a detectable fault rather
        // than the normal case (see `check_manifest_not_older_than_db`). A save
        // interrupted between the two leaves a manifest older than its db, and
        // the next `load()` rebuilds instead of serving one under the other.
        let db_path = index_path.with_extension("db");
        super::sqlite_backend::save_to_sqlite(
            &db_path,
            &self.functions,
            &self.calls,
            &self.graph_metrics,
            &self.manifest,
            &self.coverage_off_files,
        )?;

        // Save manifest ATOMICALLY: temp file in the same directory, then
        // rename. `fs::write` truncates first, so a crash (or a full disk)
        // between truncate and write left a half-written manifest next to a
        // complete database — the torn pair `load()` now has to detect. rename(2)
        // within a directory is atomic, so a reader sees either the old
        // manifest or the new one, never half of either.
        write_manifest_atomically(index_path, &self.manifest)?;

        Ok(())
    }


    /// Save this index beside the live one, then swap it into place.
    ///
    /// The caller must hold the writer lock for `index_path`. The new pair is
    /// written into a staging directory first, so the live database and manifest
    /// stay readable for the whole write. Only then are the two files renamed
    /// over the live ones, database first and manifest last, the order `save`
    /// keeps. Each rename replaces its old file atomically, so no old artifact is
    /// deleted before the new one is in place. The one exception is the old
    /// database's `-wal`/`-shm` sidecars, removed after the new database lands.
    ///
    /// From then on the index searches in that database, as the next command that
    /// loads it does. Without it a search only compares substrings (GH-2822).
    pub fn save_via_staging(&mut self, index_path: &Path) -> Result<(), String> {
        let pmat_dir = index_path
            .parent()
            .ok_or_else(|| format!("index path {} has no parent", index_path.display()))?;
        let staging = pmat_dir.join("rebuild-staging");
        // Left behind only by a writer that was killed mid-swap: the lock holder owns it.
        let _ = fs::remove_dir_all(&staging);
        let staged_idx = staging.join("context.idx");
        self.save(&staged_idx)?;

        fs::create_dir_all(index_path)
            .map_err(|e| format!("Failed to create index directory: {e}"))?;
        let live_db = index_path.with_extension("db");
        fs::rename(staged_idx.with_extension("db"), &live_db)
            .map_err(|e| format!("Failed to install the index database: {e}"))?;
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = live_db.clone().into_os_string();
            sidecar.push(suffix);
            let _ = fs::remove_file(std::path::PathBuf::from(sidecar));
        }
        fs::rename(
            staged_idx.join("manifest.json"),
            index_path.join("manifest.json"),
        )
        .map_err(|e| format!("Failed to install the index manifest: {e}"))?;
        if let Ok(dir) = fs::File::open(pmat_dir) {
            let _ = dir.sync_all();
        }
        let _ = fs::remove_dir_all(&staging);
        self.db_path = Some(live_db);
        Ok(())
    }

    /// Try loading `context.db` over a single read-only connection.
    ///
    /// Never deletes: a read-only open or lazy-query failure (lock, hot journal,
    /// missing `-shm`, I/O) and a schema mismatch both fall back to the rebuild
    /// path, which runs under the writer lock.
    fn try_load_sqlite_candidate(db_candidate: &Path) -> Option<Self> {
        let checked = super::sqlite_backend::open_db_readonly(db_candidate).and_then(|conn| {
            super::sqlite_backend::check_schema_valid(&conn).map(|valid| (conn, valid))
        });
        match checked {
            Ok((conn, true)) => match Self::load_from_sqlite_conn(&conn, db_candidate) {
                Ok(index) => Some(index),
                Err(e) => {
                    eprintln!("  Warning: SQLite load failed, falling back to blob: {e}");
                    None
                }
            },
            Ok((_, false)) => {
                // SQLite confirmed the required tables are missing. Readers never
                // delete: the lock holder's rebuild overwrites this file.
                eprintln!("  Warning: context.db lacks required tables, falling back to blob.");
                None
            }
            Err(e) => {
                // Never delete context.db when read-only open OR the first lazy schema
                // query fails (e.g. SQLITE_BUSY lock, hot journal, missing -shm);
                // preserve the file and fall back to blob/rebuild.
                eprintln!(
                    "  Warning: SQLite read-only open/check failed, preserving DB and falling back to blob: {e}"
                );
                None
            }
        }
    }

    /// Load index from disk.
    ///
    /// Prefers SQLite `context.db` when available (v2.0), falls back to
    /// LZ4+bincode blob `context.idx/functions.lz4` (v1.x).
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn load(index_path: &Path) -> Result<Self, String> {
        Self::discard_unusable_index(index_path)?;

        // Try SQLite path first (v2.0) — single read-only connection
        let db_candidate = index_path.with_extension("db");
        if db_candidate.exists() {
            if let Some(index) = Self::try_load_sqlite_candidate(&db_candidate) {
                return Ok(index);
            }
        }

        Self::load_from_blob(index_path)
    }

    /// Load an index that this process does not own (a shared base), without
    /// deleting or writing anything. Unlike [`Self::load`], every failed check
    /// leaves the files in place, and `project_root` is rewritten in memory
    /// only (the file on disk keeps the publisher's root).
    pub fn load_read_only(index_path: &Path, project_root: &str) -> Result<Self, String> {
        Self::check_read_only_files(index_path)?;
        let mut index = Self::load_read_only_db(&index_path.with_extension("db"))?;
        index.manifest.project_root = project_root.to_string();
        Ok(index)
    }

    /// Open `db_candidate` read-only, require its schema, and load the index from it.
    fn load_read_only_db(db_candidate: &Path) -> Result<Self, String> {
        let conn = super::sqlite_backend::open_db_readonly(db_candidate)?;
        if !super::sqlite_backend::check_schema_valid(&conn)? {
            return Err(format!(
                "{} lacks the required tables",
                db_candidate.display()
            ));
        }
        Self::load_from_sqlite_conn(&conn, db_candidate)
    }

    /// The manifest and scale checks a read-only load runs before it opens the database.
    fn check_read_only_files(index_path: &Path) -> Result<(), String> {
        check_manifest_integrity(index_path)?;
        check_manifest_not_older_than_db(index_path)?;
        super::scale_guard::verify_index_scale(index_path)
    }

    /// Reject an index no backend may answer from: a torn manifest, a manifest
    /// older than its database, or a pre-0-100 score scale. `Err` carries the
    /// reason. Never deletes: this runs on the lock-free read path, where a
    /// database newer than its manifest is usually a live writer mid-save. The
    /// lock holder that rebuilds does the removal (see `discard_for_rebuild`).
    fn discard_unusable_index(index_path: &Path) -> Result<(), String> {
        // R30: ONE scale check, ahead of both backends, with ONE remediation.
        //
        // A pre-v3.30.0 index has every required table and every required
        // column, so the structural check below passes it happily — while its
        // `tdg_score` column holds 0-10 lower-is-better debt numbers that
        // today's readers report as 0-100 quality scores, turning a stored 0.12
        // (the BEST legacy score) into an F. Structure valid does not mean
        // contents readable.
        //
        // The remediation is ONE verdict for both backends: report the reason and
        // return it. The lock holder rebuilds and overwrites the stale pair; this
        // read path never deletes, so a live writer's files are never removed.
        // Both backends therefore answer the same way (MCP's `IndexManager`
        // propagates the error and serves its last good index or retries).
        // A torn manifest invalidates the whole pair, whichever backend is
        // about to answer. Checked before the scale guard so the message names
        // the real problem rather than "no scale marker".
        if let Err(reason) = check_manifest_integrity(index_path) {
            eprintln!("  {reason} — the index needs a rebuild.");
            return Err(reason);
        }

        // A manifest that predates its database is the same class of fault as a
        // torn one — the two artifacts no longer describe one save — so it is
        // judged in the same place, before either backend answers.
        if let Err(reason) = check_manifest_not_older_than_db(index_path) {
            eprintln!("  {reason} — the index needs a rebuild.");
            return Err(reason);
        }

        if let Err(reason) = super::scale_guard::verify_index_scale(index_path) {
            eprintln!(
                "  Index at {} is stale: {reason} (scores are now 0-100, higher is better).",
                index_path.display()
            );
            return Err(reason);
        }
        Ok(())
    }

    /// Load index from an already-opened read-only SQLite connection (v2.0 fast path).
    ///
    /// Reads functions (without source) and graph metrics from `context.db`.
    /// Skips corpus (FTS5 handles search), call graph (queried on-demand),
    /// and source code (loaded on-demand for display or regex/literal search).
    fn load_from_sqlite_conn(conn: &rusqlite::Connection, db_path: &Path) -> Result<Self, String> {
        use super::sqlite_backend::{
            load_functions_lightweight, load_graph_metrics, load_metadata,
        };

        let manifest = load_metadata(conn)?;
        let mut functions = load_functions_lightweight(conn)?;
        // Enrich with contract metadata (optional columns, may not exist in old schemas)
        enrich_contract_metadata(conn, &mut functions);
        let graph_metrics = load_graph_metrics(conn)?;
        // Call graph loaded on-demand via get_calls()/get_called_by() SQLite fallback
        let calls = HashMap::new();
        let called_by = HashMap::new();

        // Build name_index + file_index only (no corpus — FTS5 handles search)
        let indices = build_indices_without_corpus(&functions);
        let name_frequency = compute_name_frequency(&indices.name_index, functions.len());

        let project_root = PathBuf::from(&manifest.project_root);

        // Load cached coverage_off_files from SQLite metadata
        let coverage_off_files = load_coverage_off_files(conn);

        Ok(Self {
            functions,
            name_index: indices.name_index,
            file_index: indices.file_index,
            corpus: Vec::new(),
            corpus_lower: Vec::new(),
            name_frequency,
            calls,
            called_by,
            graph_metrics,
            project_root,
            manifest,
            db_path: Some(db_path.to_path_buf()),
            coverage_off_files,
        })
    }

    /// Load index from LZ4+bincode blob (v1.x legacy path).
    fn load_from_blob(index_path: &Path) -> Result<Self, String> {
        // Load manifest
        let manifest_str = fs::read_to_string(index_path.join("manifest.json"))
            .map_err(|e| format!("Failed to read manifest: {e}"))?;
        let manifest: IndexManifest = serde_json::from_str(&manifest_str)
            .map_err(|e| format!("Failed to parse manifest: {e}"))?;

        // R30: the manifest's scale marker is checked by `load()` via
        // `scale_guard::verify_index_scale`, which also discards the stale
        // index. A second comparison here would be a second decision point —
        // exactly the duplication that let `pmat sql` drift.

        // Load and decompress blob
        let compressed = fs::read(index_path.join("functions.lz4"))
            .map_err(|e| format!("Failed to read functions: {e}"))?;
        let decompressed = lz4_flex::decompress_size_prepended(&compressed)
            .map_err(|e| format!("Failed to decompress functions: {e}"))?;

        // Deserialize payload (v1.3.0+ has cached indices)
        let payload: IndexPayload = rmp_serde::from_slice(&decompressed)
            .map_err(|e| format!("Failed to parse payload: {e}"))?;

        let functions = payload.functions;
        let corpus = payload.corpus;
        let calls = payload.calls;
        let called_by = payload.called_by;

        // Check if we have cached indices (v1.3.0+) - avoids expensive PageRank recomputation
        let has_cached_indices = !payload.name_index.is_empty();

        let (name_index, file_index, graph_metrics, corpus_lower, name_frequency) =
            if has_cached_indices {
                let corpus_lower = if payload.corpus_lower.is_empty() {
                    corpus.iter().map(|d| d.to_lowercase()).collect()
                } else {
                    payload.corpus_lower
                };
                (
                    payload.name_index,
                    payload.file_index,
                    payload.graph_metrics,
                    corpus_lower,
                    payload.name_frequency,
                )
            } else {
                // Slow path: rebuild indices for legacy formats (v1.0-v1.2)
                let is_legacy =
                    manifest.version.starts_with("1.0") || manifest.version.starts_with("1.1");
                let indices = build_indices(&functions);

                let (calls_rebuilt, called_by_rebuilt) = if is_legacy && calls.is_empty() {
                    build_call_graph(&functions, &indices.name_index)
                } else {
                    (calls.clone(), called_by.clone())
                };

                let graph_metrics =
                    compute_graph_metrics(functions.len(), &calls_rebuilt, &called_by_rebuilt);
                let name_frequency = compute_name_frequency(&indices.name_index, functions.len());
                let corpus_lower: Vec<String> = corpus.iter().map(|d| d.to_lowercase()).collect();

                (
                    indices.name_index,
                    indices.file_index,
                    graph_metrics,
                    corpus_lower,
                    name_frequency,
                )
            };

        let project_root = PathBuf::from(&manifest.project_root);

        // Detect SQLite FTS5 database alongside blob
        let db_candidate = index_path.with_extension("db");
        let db_path = if db_candidate.exists() {
            Some(db_candidate)
        } else {
            None
        };

        Ok(Self {
            functions,
            name_index,
            file_index,
            corpus,
            corpus_lower,
            name_frequency,
            calls,
            called_by,
            graph_metrics,
            project_root,
            manifest,
            db_path,
            coverage_off_files: HashSet::new(), // Legacy blob path — no cached data
        })
    }
}



#[cfg(test)]
impl AgentContextIndex {
    /// Remove the persisted index so the next build starts clean. Only a lock
    /// holder may call this (the rebuild path); readers never delete.
    pub fn discard_for_rebuild(index_path: &Path) {
        super::scale_guard::discard_stale_index(index_path);
    }
}

#[cfg(test)]
mod benign_db_write_tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn saved_index(root: &Path) -> (AgentContextIndex, PathBuf) {
        let src_dir = root.join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        std::fs::write(src_dir.join("lib.rs"), "pub fn gamma() -> i32 { 3 }\n")
            .expect("write lib.rs");
        let index = AgentContextIndex::build(root).expect("build index");
        let index_path = root.join(".pmat").join("context.idx");
        index.save(&index_path).expect("save index");
        (index, index_path)
    }

    /// Leave the manifest an hour older than the database, as if the database
    /// had been written again after the save finished.
    fn age_manifest(index_path: &Path) {
        let manifest = std::fs::File::options()
            .write(true)
            .open(index_path.join("manifest.json"))
            .expect("open manifest");
        manifest
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .expect("age manifest");
    }

    #[test]
    fn test_benign_db_write_after_manifest_still_loads() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let (index, index_path) = saved_index(dir.path());

        // A write that leaves the saved contents alone (the quality gate adds
        // rows to this same database after the index is saved).
        {
            let conn = rusqlite::Connection::open(index_path.with_extension("db"))
                .expect("open db for benign write");
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS benign_probe (x INTEGER); \
                 INSERT INTO benign_probe VALUES (1);",
            )
            .expect("benign write");
        }
        age_manifest(&index_path);
        // A scratch file left by a killed save must not matter either.
        std::fs::write(index_path.with_extension("db.tmp.4242"), b"partial")
            .expect("write stray scratch");

        let loaded = AgentContextIndex::load(&index_path)
            .expect("a benign write after the manifest must not invalidate the index");
        assert_eq!(loaded.functions.len(), index.functions.len());
        assert!(index_path.with_extension("db").exists(), "db must survive");
    }

    #[test]
    fn test_db_from_a_different_save_is_still_stale() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let (_index, index_path) = saved_index(dir.path());

        // A database from a later save (different built_at) beside the older
        // manifest is the interrupted-save case the check exists for.
        {
            let conn = rusqlite::Connection::open(index_path.with_extension("db"))
                .expect("open db to diverge");
            conn.execute(
                "UPDATE metadata SET value = '2099-01-01T00:00:00Z' WHERE key = 'built_at'",
                [],
            )
            .expect("diverge built_at");
        }
        age_manifest(&index_path);

        let err = AgentContextIndex::load(&index_path)
            .err()
            .expect("a db from a different save must be rejected");
        assert!(err.contains("the index is stale"), "got: {err}");
    }
}

#[cfg(test)]
mod open_db_readonly_preservation_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_open_db_readonly_failure_does_not_delete_context_db() {
        use std::os::unix::fs::PermissionsExt;

        // Root bypasses chmod 0o000 read checks; skip only if running as uid 0.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }

        let dir = tempfile::tempdir().expect("create tempdir");
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        std::fs::write(src_dir.join("lib.rs"), "pub fn alpha() -> i32 { 42 }\n")
            .expect("write lib.rs");

        let index = AgentContextIndex::build(dir.path()).expect("build index");
        let index_path = dir.path().join(".pmat").join("context.idx");
        index.save(&index_path).expect("save index");

        let db_path = index_path.with_extension("db");
        assert!(db_path.exists(), "context.db must exist after save");

        // Make context.db unreadable so open_db_readonly fails, while parent
        // directory remains writable (so remove_file WOULD succeed if called).
        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o000))
            .expect("chmod context.db 0000");

        let load_res = AgentContextIndex::load(&index_path);
        assert!(
            load_res.is_err(),
            "load should fail when context.db is unreadable and no blob exists"
        );
        assert!(
            db_path.exists(),
            "context.db must NOT be deleted when open_db_readonly fails"
        );

        // Restore permissions and verify the preserved DB still loads cleanly
        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o644))
            .expect("chmod context.db 0644");
        let recovered = AgentContextIndex::load(&index_path)
            .expect("preserved context.db must still load cleanly once readable");
        assert_eq!(recovered.functions.len(), index.functions.len());
    }

    #[test]
    fn test_lazy_schema_query_busy_lock_does_not_delete_context_db() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        std::fs::write(src_dir.join("lib.rs"), "pub fn beta() -> i32 { 7 }\n")
            .expect("write lib.rs");

        let index = AgentContextIndex::build(dir.path()).expect("build index");
        let index_path = dir.path().join(".pmat").join("context.idx");
        index.save(&index_path).expect("save index");

        let db_path = index_path.with_extension("db");
        assert!(db_path.exists(), "context.db must exist after save");

        // Hold an EXCLUSIVE lock in rollback journal mode so open_db_readonly
        // succeeds lazily, and the first query inside check_schema_valid hits SQLITE_BUSY.
        let locker = rusqlite::Connection::open(&db_path).expect("open locker conn");
        locker
            .execute_batch("PRAGMA journal_mode=DELETE; BEGIN EXCLUSIVE;")
            .expect("acquire exclusive lock");

        let load_res = AgentContextIndex::load(&index_path);
        assert!(
            load_res.is_err(),
            "load should fail while EXCLUSIVE lock is held and no blob exists"
        );
        assert!(
            db_path.exists(),
            "context.db must NOT be deleted when lazy check_schema_valid hits SQLITE_BUSY"
        );

        drop(locker);
        let recovered = AgentContextIndex::load(&index_path)
            .expect("preserved context.db must load cleanly after lock release");
        assert_eq!(recovered.functions.len(), index.functions.len());
    }
}

#[cfg(test)]
mod manifest_staleness_tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    /// Pin a file's modified time to a fixed offset from the Unix epoch, so the
    /// order of the manifest and database writes never depends on wall-clock speed.
    fn set_mtime(path: &Path, secs: u64) {
        let file = fs::File::options()
            .write(true)
            .open(path)
            .expect("open artifact to set its mtime");
        file.set_modified(UNIX_EPOCH + Duration::from_secs(secs))
            .expect("set artifact mtime");
    }

    /// Lay out `<root>/context.idx/manifest.json` beside `<root>/context.db`
    /// and return the index directory. Both files live under the temp dir.
    fn write_pair(root: &Path, manifest_body: &str, db_body: &str) -> PathBuf {
        let index_path = root.join("context.idx");
        fs::create_dir_all(&index_path).expect("create index dir");
        fs::write(index_path.join("manifest.json"), manifest_body).expect("write manifest");
        fs::write(index_path.with_extension("db"), db_body).expect("write db");
        index_path
    }

    #[test]
    fn test_manifest_newer_than_db_is_accepted() {
        let dir = tempfile::tempdir().expect("tempdir");
        let index_path = write_pair(dir.path(), "not a manifest", "not a database");
        set_mtime(&index_path.with_extension("db"), 1_000);
        set_mtime(&index_path.join("manifest.json"), 2_000);

        assert!(
            check_manifest_not_older_than_db(&index_path).is_ok(),
            "a manifest written after its database is the normal save order and must load"
        );
    }

    #[test]
    fn test_db_newer_than_unparseable_manifest_is_refused_as_stale() {
        let dir = tempfile::tempdir().expect("tempdir");
        let index_path = write_pair(dir.path(), "not a manifest", "not a database");
        set_mtime(&index_path.join("manifest.json"), 1_000);
        set_mtime(&index_path.with_extension("db"), 2_000);

        let err = check_manifest_not_older_than_db(&index_path)
            .expect_err("a newer db whose manifest cannot describe it must be refused");
        assert!(
            err.contains("the index is stale"),
            "refusal must name the stale pair, got: {err}"
        );
    }

    #[test]
    fn test_missing_db_is_not_this_checks_problem() {
        let dir = tempfile::tempdir().expect("tempdir");
        let index_path = dir.path().join("context.idx");
        fs::create_dir_all(&index_path).expect("create index dir");
        fs::write(index_path.join("manifest.json"), "not a manifest").expect("write manifest");

        assert!(
            !index_path.with_extension("db").exists(),
            "fixture must have no database"
        );
        assert!(
            check_manifest_not_older_than_db(&index_path).is_ok(),
            "a missing artifact is reported elsewhere, so this check must pass"
        );
    }
}

#[cfg(test)]
mod manifest_write_tests {
    use super::*;

    /// Build a real index over a one-file crate under `root`, so its manifest is
    /// a genuine one rather than a hand-written fixture.
    fn built_index(root: &Path) -> AgentContextIndex {
        let src_dir = root.join("src");
        fs::create_dir_all(&src_dir).expect("create src dir");
        fs::write(src_dir.join("lib.rs"), "pub fn epsilon() -> i32 { 5 }\n")
            .expect("write lib.rs");
        AgentContextIndex::build(root).expect("build index")
    }

    #[test]
    fn test_manifest_write_leaves_a_parsable_manifest_and_no_temp_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let index = built_index(dir.path());
        let index_path = dir.path().join("context.idx");
        fs::create_dir_all(&index_path).expect("create index dir");

        write_manifest_atomically(&index_path, index.manifest()).expect("atomic manifest write");

        assert!(
            !index_path.join("manifest.json.tmp").exists(),
            "the temp file must be renamed over the manifest, not left beside it"
        );
        let written = fs::read_to_string(index_path.join("manifest.json")).expect("read manifest");
        let parsed: IndexManifest =
            serde_json::from_str(&written).expect("the written manifest must parse");
        assert_eq!(parsed.function_count, index.manifest().function_count);
    }

    #[test]
    fn test_failed_manifest_replace_removes_its_temp_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let index = built_index(dir.path());
        let index_path = dir.path().join("context.idx");
        fs::create_dir_all(index_path.join("manifest.json").join("occupied"))
            .expect("occupy the manifest path with a non-empty directory");

        let err = write_manifest_atomically(&index_path, index.manifest())
            .expect_err("renaming a file over a non-empty directory must fail");
        assert!(
            err.starts_with("Failed to replace manifest"),
            "the refusal must name the replace step, got: {err}"
        );
        assert!(
            !index_path.join("manifest.json.tmp").exists(),
            "a failed replace must remove its temp file"
        );
    }
}
