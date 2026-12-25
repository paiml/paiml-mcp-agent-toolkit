#![cfg_attr(coverage_nightly, coverage(off))]
// Git History Index (GH-RAG-003)
// Toyota Way: Poka-Yoke - Error-proof schema constraints
// Spec: docs/specifications/git-history-rag-integration.md

use rusqlite::{params, Connection};

// Type definitions: ChangeType, FileChange, CommitInfo, SyncResult, GitHistoryError, GitHistoryIndex
include!("git_history_types.rs");

// Schema initialization: open, in_memory, init_schema
include!("git_history_schema.rs");

// Write operations: insert_commit, insert_commits, update_embedding, sync_incremental
include!("git_history_mutations.rs");

// Read operations: queries, metadata, checksum

// Tests
include!("git_history_tests.rs");

/// Only tests need these.
#[cfg(test)]
impl GitHistoryIndex {
    /// Whether the commit is in the index.
    pub fn commit_exists(&self, commit_hash: &str) -> Result<bool, GitHistoryError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM git_commits WHERE commit_hash = ?1",
            [commit_hash],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    /// The commit the index was last brought up to.
    pub fn get_last_indexed_commit(&self) -> Result<Option<String>, GitHistoryError> {
        use rusqlite::OptionalExtension;
        let result: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM git_metadata WHERE key = 'last_indexed_commit'",
                [],
                |row| row.get(0),
            )
            .optional()?;

        Ok(result)
    }

    /// Record the commit the index was brought up to.
    pub fn set_last_indexed_commit(&self, commit_hash: &str) -> Result<(), GitHistoryError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO git_metadata (key, value) VALUES ('last_indexed_commit', ?1)",
            [commit_hash],
        )?;
        Ok(())
    }

    /// The number of commits in the index.
    pub fn commit_count(&self) -> Result<usize, GitHistoryError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM git_commits", [], |row| row.get(0))?;
        Ok(count as usize)
    }
}
