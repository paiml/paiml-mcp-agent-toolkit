/// Libsql database backend (modern SQLite-compatible)
/// Note: Uses rusqlite for synchronous API (libsql is async-first)
pub struct LibsqlBackend {
    db: Arc<parking_lot::Mutex<rusqlite::Connection>>,
    path: std::path::PathBuf,
}

impl LibsqlBackend {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    /// Create a new instance.
    pub fn new(path: &Path) -> Result<Self> {
        // Create database directory if needed
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        // Open database with rusqlite (libsql-compatible)
        let conn = rusqlite::Connection::open(path)?;

        // Enable WAL mode for concurrent access (#161).
        //
        // ORDER IS LOAD-BEARING. `busy_timeout` must be set BEFORE anything that
        // can block, and `journal_mode = WAL` is precisely such a statement:
        // switching journal mode needs a brief exclusive lock, so it returns
        // SQLITE_BUSY whenever another connection has the file open. This batch
        // used to set `journal_mode` first and `busy_timeout` last, which meant
        // the one statement most likely to contend ran with a timeout of ZERO
        // and failed immediately instead of waiting.
        //
        // That is what broke `ci / coverage`: every `pmat tdg` invocation opens
        // $HOME/.pmat/tdg-{warm,cold}.db (storage_impl_queries.rs:151), so the
        // twelve `sarif_format_fidelity` tests contend on one file despite each
        // having its own TempDir for input. Under llvm-cov the suite runs ~7x
        // slower (2137s vs ~300s), widening every window. One test failed with
        // "Error code 5: The database file is locked" out of 20,394.
        //
        // 30s rather than 5s for the same reason: the timeout has to cover the
        // slowest observed contention window, not the fastest.
        conn.execute_batch(
            "PRAGMA busy_timeout = 30000;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = OFF;",
        )?;

        // Create table for key-value storage
        conn.execute(
            "CREATE TABLE IF NOT EXISTS tdg_storage (
                key BLOB PRIMARY KEY,
                value BLOB NOT NULL
            )",
            [],
        )?;

        Ok(Self {
            db: Arc::new(parking_lot::Mutex::new(conn)),
            path: path.to_path_buf(),
        })
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// New temporary.
    pub fn new_temporary() -> Result<Self> {
        // Use in-memory database for ephemeral storage
        let conn = rusqlite::Connection::open_in_memory()?;

        // Create table for key-value storage
        conn.execute(
            "CREATE TABLE IF NOT EXISTS tdg_storage (
                key BLOB PRIMARY KEY,
                value BLOB NOT NULL
            )",
            [],
        )?;

        Ok(Self {
            db: Arc::new(parking_lot::Mutex::new(conn)),
            path: std::path::PathBuf::from(":memory:"),
        })
    }
}

impl StorageBackend for LibsqlBackend {
    fn put(&self, key: &[u8], value: &[u8]) -> Result<()> {
        let db = self.db.lock();
        db.execute(
            "INSERT OR REPLACE INTO tdg_storage (key, value) VALUES (?, ?)",
            rusqlite::params![key, value],
        )?;
        Ok(())
    }

    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        let db = self.db.lock();
        let mut stmt = db.prepare_cached("SELECT value FROM tdg_storage WHERE key = ?")?;

        let result = stmt.query_row([key], |row| row.get::<_, Vec<u8>>(0));

        match result {
            Ok(value) => Ok(Some(value)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn delete(&self, key: &[u8]) -> Result<()> {
        let db = self.db.lock();
        db.execute("DELETE FROM tdg_storage WHERE key = ?", [key])?;
        Ok(())
    }

    fn contains(&self, key: &[u8]) -> Result<bool> {
        let db = self.db.lock();
        let mut stmt = db.prepare_cached("SELECT 1 FROM tdg_storage WHERE key = ? LIMIT 1")?;
        let result = stmt.query_row([key], |_row| Ok(()));

        match result {
            Ok(()) => Ok(true),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    fn iter(&self) -> Result<StorageIterator<'_>> {
        // For iteration, we need to collect all data first since we can't hold
        // the lock across iterator lifetime
        let db = self.db.lock();
        let mut stmt = db.prepare("SELECT key, value FROM tdg_storage")?;
        let rows = stmt.query_map([], |row| {
            let key: Vec<u8> = row.get(0)?;
            let value: Vec<u8> = row.get(1)?;
            Ok((key, value))
        })?;

        let items: Vec<Result<KeyValuePair>> = rows.map(|r| r.map_err(Into::into)).collect();

        Ok(Box::new(items.into_iter()))
    }

    fn size_on_disk(&self) -> Result<u64> {
        if self.path.to_str() == Some(":memory:") {
            // In-memory database - estimate from row count
            let db = self.db.lock();
            let total_bytes: Option<i64> = db.query_row(
                "SELECT SUM(LENGTH(key) + LENGTH(value)) FROM tdg_storage",
                [],
                |row| row.get(0),
            )?;

            Ok(total_bytes.unwrap_or(0) as u64)
        } else {
            // File-based database. A failed stat is NOT a size of zero: an
            // unreadable or deleted database would otherwise be reported as an
            // empty one, which is indistinguishable from a healthy db holding
            // no rows. Surface the failure instead.
            let metadata = std::fs::metadata(&self.path).map_err(|e| {
                anyhow::anyhow!("cannot measure database {}: {e}", self.path.display())
            })?;
            Ok(metadata.len())
        }
    }

    fn flush(&self) -> Result<()> {
        // SQLite auto-commits by default; for WAL mode we checkpoint so the
        // main database file actually contains the writes.
        //
        // `Connection::execute` rejects statements that return rows, and
        // `PRAGMA wal_checkpoint` returns one (busy, log, checkpointed). The
        // previous `let _ = db.execute(...)` therefore always produced an
        // `ExecuteReturnedResults` error and discarded it — the checkpoint
        // happened only as a side effect of rusqlite stepping the statement
        // before noticing the rows. `execute_batch` accepts row-returning
        // pragmas, so the checkpoint is now intentional rather than incidental,
        // and a genuine failure is reported instead of swallowed.
        let db = self.db.lock();
        db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    fn clear(&self) -> Result<()> {
        let db = self.db.lock();
        db.execute("DELETE FROM tdg_storage", [])?;
        Ok(())
    }

    fn backend_name(&self) -> &'static str {
        "libsql"
    }

    fn get_stats(&self) -> HashMap<String, String> {
        let mut stats = HashMap::new();

        {
            let db = self.db.lock();

            // Get row count
            if let Ok(count) =
                db.query_row::<i64, _, _>("SELECT COUNT(*) FROM tdg_storage", [], |row| row.get(0))
            {
                stats.insert(STAT_KEY_ENTRIES.to_string(), count.to_string());
            }

            // Get page count (SQLite specific)
            if let Ok(pages) = db.query_row::<i64, _, _>("PRAGMA page_count", [], |row| row.get(0)) {
                stats.insert("page_count".to_string(), pages.to_string());
            }
        }

        // Release `self.db` lock before calling `self.size_on_disk()`, which
        // re-acquires `self.db` for `:memory:` backends (CB-1227 self-deadlock).
        if let Ok(size) = self.size_on_disk() {
            stats.insert("size_bytes".to_string(), size.to_string());
        }

        // Add database path
        stats.insert("path".to_string(), self.path.display().to_string());

        stats
    }
}
