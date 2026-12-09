#![cfg_attr(coverage_nightly, coverage(off))]

//! Document index builder — lazy indexing on first `--docs` query.
//!
//! Walks the project directory for document files (PDF, SVG, images, markdown, plaintext),
//! extracts text content, and inserts into SQLite for FTS5 search.
//! Uses SHA256 checksums for incremental updates.

use super::extractors::{extract_document, is_document_file};
use super::sqlite_docs::{
    file_is_current, insert_document_chunks, load_doc_file_stats, next_doc_run_counter,
    remove_file_documents, upsert_doc_file_stat, DocFileStat,
};
use ignore::WalkBuilder;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Result of building the document index.
pub(crate) struct DocumentBuildResult {
    /// Number of files scanned
    pub files_scanned: usize,
    /// Number of new/updated files indexed
    pub files_indexed: usize,
    /// Number of files skipped (unchanged)
    pub files_skipped: usize,
    /// Number of files whose contents were read and SHA-256 hashed
    pub files_hashed: usize,
    /// Total chunks inserted
    pub chunks_inserted: usize,
    /// Errors encountered (non-fatal)
    pub errors: Vec<String>,
}

/// Build the document index for a project.
///
/// Walks the project directory, finds document files, extracts text,
/// and inserts into the SQLite database. Uses checksums for incremental updates.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn build_document_index(
    conn: &Connection,
    project_path: &Path,
) -> Result<DocumentBuildResult, String> {
    let project_root = project_path
        .canonicalize()
        .map_err(|e| format!("Invalid project path: {e}"))?;

    let mut result = DocumentBuildResult {
        files_scanned: 0,
        files_indexed: 0,
        files_skipped: 0,
        files_hashed: 0,
        chunks_inserted: 0,
        errors: Vec::new(),
    };

    // Load cached (mtime_ns, ctime_ns, file_size) stats in one query for O(1) skip detection
    let doc_stats = load_doc_file_stats(conn);
    let run_counter = next_doc_run_counter(conn);

    // Collect all document files currently in the index for stale detection
    let mut indexed_files: HashSet<String> = doc_stats.keys().cloned().collect();
    if let Ok(mut stmt) = conn.prepare("SELECT DISTINCT file_path FROM documents") {
        if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
            for row in rows.flatten() {
                indexed_files.insert(row);
            }
        }
    }

    let mut seen_files: HashSet<String> = HashSet::new();

    // Walk the project directory respecting .gitignore
    for entry in WalkBuilder::new(&project_root)
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .filter_entry(|e| !is_ignored_dir(e.path()))
        .build()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() || !is_document_file(path) {
            continue;
        }
        index_one_document(
            conn,
            path,
            &project_root,
            &doc_stats,
            run_counter,
            &mut result,
            &mut seen_files,
        );
    }

    // Remove stale entries (files that no longer exist on disk)
    for stale_file in indexed_files.difference(&seen_files) {
        let _ = remove_file_documents(conn, stale_file);
    }

    Ok(result)
}

/// Rotating verification slice divisor (CRUX-07): each run re-hashes 1/64 of
/// stat-unchanged documents so same-size same-mtime edits are caught and healed.
const DOC_VERIFY_SLICE_DIVISOR: u64 = 64;

/// Stable FNV-1a (64-bit) hash of a relative path for rotating slice selection.
fn doc_path_slice_hash(relative_path: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in relative_path.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Whether `relative_path` falls in the rotating 1/64 verification slice for `run_counter`.
fn in_doc_verify_slice(relative_path: &str, run_counter: u64) -> bool {
    doc_path_slice_hash(relative_path) % DOC_VERIFY_SLICE_DIVISOR
        == run_counter % DOC_VERIFY_SLICE_DIVISOR
}

/// Read `(mtime_ns, ctime_ns, file_size)` for a document file (CRUX-07).
fn file_stat(path: &Path) -> Option<DocFileStat> {
    let md = std::fs::metadata(path).ok()?;
    let mtime_ns = md
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let mtime_ns = i64::try_from(mtime_ns).ok()?;
    #[cfg(unix)]
    let ctime_ns = {
        use std::os::unix::fs::MetadataExt;
        md.ctime()
            .checked_mul(1_000_000_000)?
            .checked_add(md.ctime_nsec())?
    };
    #[cfg(not(unix))]
    let ctime_ns = 0i64;
    Some(DocFileStat {
        mtime_ns,
        ctime_ns,
        file_size: md.len(),
    })
}

/// Persist `(mtime_ns, ctime_ns, file_size, checksum)` if stat metadata was readable.
fn record_doc_stat(
    conn: &Connection,
    relative_path: &str,
    stat: Option<DocFileStat>,
    checksum: &str,
) {
    if let Some(stat) = stat {
        let _ = upsert_doc_file_stat(conn, relative_path, stat, checksum);
    }
}

/// Remove old chunks, extract text, insert into SQLite, and record file stats.
///
/// A `doc_files` row is written ONLY after a successful extraction: either the
/// chunks were inserted, or the extractor returned zero chunks (an empty
/// document). An extraction or insert failure leaves no row, because
/// `remove_file_documents` dropped the old one, so the stat fast path and
/// `file_is_current` both miss and the file is retried (and its error reported)
/// on every build until it indexes. A failure may be transient (I/O error,
/// lock, partial write); recording it would drop the document for good.
fn extract_and_insert_document(
    conn: &Connection,
    path: &Path,
    relative_path: &str,
    checksum: &str,
    stat: Option<DocFileStat>,
    result: &mut DocumentBuildResult,
) {
    let _ = remove_file_documents(conn, relative_path);

    let chunks = match extract_document(path, relative_path, checksum) {
        Ok(chunks) => chunks,
        Err(e) => {
            // No `doc_files` row: the file is retried on the next build.
            result
                .errors
                .push(format!("{relative_path}: extraction failed: {e}"));
            return;
        }
    };
    if chunks.is_empty() {
        // Record stat for zero-chunk/empty documents so subsequent builds hit
        // the fast path instead of re-reading and re-hashing every run.
        record_doc_stat(conn, relative_path, stat, checksum);
        return;
    }

    match insert_document_chunks(conn, &chunks) {
        Ok(count) => {
            record_doc_stat(conn, relative_path, stat, checksum);
            result.chunks_inserted += count;
            result.files_indexed += 1;
        }
        Err(e) => {
            result
                .errors
                .push(format!("{relative_path}: insert failed: {e}"));
        }
    }
}

/// Index a single document file: stat fast-path (CRUX-07), checksum, extract, insert.
///
/// Extracted from `build_document_index`'s walk loop so the per-file logic uses
/// early returns instead of deep match/if nesting (keeps cognitive complexity low).
fn index_one_document(
    conn: &Connection,
    path: &Path,
    project_root: &Path,
    doc_stats: &HashMap<String, DocFileStat>,
    run_counter: u64,
    result: &mut DocumentBuildResult,
    seen_files: &mut HashSet<String>,
) {
    result.files_scanned += 1;

    let relative_path = match path.strip_prefix(project_root) {
        Ok(rel) => rel.to_string_lossy().to_string(),
        Err(_) => return,
    };
    seen_files.insert(relative_path.clone());

    // Fast path (CRUX-07): skip reading and SHA-256 hashing when (mtime, ctime, size)
    // all match AND this file is not in the rotating 1/64 verification slice.
    let stat = file_stat(path);
    if let (Some(cur), Some(cached)) = (stat, doc_stats.get(&relative_path).copied()) {
        if cur == cached && !in_doc_verify_slice(&relative_path, run_counter) {
            result.files_skipped += 1;
            return;
        }
    }

    // Compute checksum for incremental update detection
    result.files_hashed += 1;
    let checksum = match compute_document_checksum(path) {
        Ok(cs) => cs,
        Err(e) => {
            result.errors.push(format!("{relative_path}: {e}"));
            return;
        }
    };

    // Skip if file content hasn't changed (e.g. mtime touched or legacy DB)
    if file_is_current(conn, &relative_path, &checksum) {
        record_doc_stat(conn, &relative_path, stat, &checksum);
        result.files_skipped += 1;
        return;
    }

    extract_and_insert_document(conn, path, &relative_path, &checksum, stat, result);
}

/// Check if a directory should be skipped during document indexing.
///
/// Mirrors the skip list from `function_index/helpers.rs:is_ignored_dir()`.
fn is_ignored_dir(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    matches!(
        name,
        "target"
            | "node_modules"
            | ".git"
            | ".pmat"
            | "__pycache__"
            | "venv"
            | ".venv"
            | "dist"
            | "build"
            | ".next"
            | ".cache"
            | "vendor"
            | "third_party"
            | "third-party"
            | "external"
            | "deps"
            | "book"
            | "theme"
            | "fixtures"
            | ".cargo"
    )
}

/// Compute SHA256 checksum of a file's contents.
fn compute_document_checksum(path: &Path) -> Result<String, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::super::sqlite_docs::{create_documents_schema, document_count};
    use super::*;

    fn setup_test_project() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open_in_memory().unwrap();
        create_documents_schema(&conn).unwrap();

        // Create some document files
        std::fs::write(
            dir.path().join("README.md"),
            "# Project\n\nThis is a test project.\n\n## Usage\n\nRun the thing.\n",
        )
        .unwrap();

        std::fs::write(
            dir.path().join("notes.txt"),
            "Important notes about the architecture.\n",
        )
        .unwrap();

        std::fs::write(
            dir.path().join("diagram.svg"),
            r#"<svg><text x="10" y="20">System Architecture</text></svg>"#,
        )
        .unwrap();

        // Create a subdirectory with more docs
        std::fs::create_dir_all(dir.path().join("docs")).unwrap();
        std::fs::write(
            dir.path().join("docs/design.md"),
            "# Design Doc\n\nDetailed design.\n",
        )
        .unwrap();

        // Also create a code file (should be ignored)
        std::fs::write(dir.path().join("main.rs"), "fn main() {}").unwrap();

        (dir, conn)
    }

    #[test]
    fn test_build_document_index() {
        let (dir, conn) = setup_test_project();

        let result = build_document_index(&conn, dir.path()).unwrap();
        assert!(result.files_scanned >= 4); // README.md, notes.txt, diagram.svg, docs/design.md
        assert!(result.files_indexed >= 4);
        assert_eq!(result.files_skipped, 0);
        assert!(result.chunks_inserted >= 4);
        assert!(result.errors.is_empty());
    }

    #[test]
    fn test_incremental_build() {
        let (dir, conn) = setup_test_project();

        // First build
        let r1 = build_document_index(&conn, dir.path()).unwrap();
        assert!(r1.files_indexed >= 4);

        // Second build (no changes)
        let r2 = build_document_index(&conn, dir.path()).unwrap();
        assert_eq!(r2.files_indexed, 0);
        assert!(r2.files_skipped >= 4);

        // Modify a file
        std::fs::write(
            dir.path().join("notes.txt"),
            "Updated notes about the system.\n",
        )
        .unwrap();

        // Third build (one file changed)
        let r3 = build_document_index(&conn, dir.path()).unwrap();
        assert_eq!(r3.files_indexed, 1);
        assert!(r3.files_skipped >= 3);
    }

    /// Relative paths of the documents `setup_test_project` writes.
    const FIXTURE_DOCS: [&str; 4] = ["README.md", "notes.txt", "diagram.svg", "docs/design.md"];

    /// Pin the stored `run_counter` so the SECOND build after this call uses a
    /// verify slice that none of `paths` hashes into. `next_doc_run_counter`
    /// returns stored+1, so build 1 runs at `s + 1` and build 2 at `s + 2`.
    fn pin_second_build_off_verify_slices(conn: &Connection, paths: &[&str]) {
        let slices: HashSet<u64> = paths
            .iter()
            .map(|p| doc_path_slice_hash(p) % DOC_VERIFY_SLICE_DIVISOR)
            .collect();
        let stored = (0..DOC_VERIFY_SLICE_DIVISOR)
            .find(|s| !slices.contains(&((s + 2) % DOC_VERIFY_SLICE_DIVISOR)))
            .expect("fewer paths than slices, so a free slice exists");
        conn.execute(
            "INSERT OR REPLACE INTO doc_meta (key, value) VALUES ('run_counter', ?1)",
            rusqlite::params![stored.to_string()],
        )
        .expect("store run_counter in doc_meta");
        let second = (stored + 2) % DOC_VERIFY_SLICE_DIVISOR;
        for p in paths {
            assert!(!in_doc_verify_slice(p, stored + 2), "{p} in slice {second}");
        }
    }

    #[test]
    fn test_mtime_size_fast_path_skips_hashing_unchanged_files() {
        let (dir, conn) = setup_test_project();
        // Without this, a fixture whose FNV hash lands in build 2's verify
        // slice would be re-hashed and `files_hashed == 0` would depend on the
        // file names rather than on the fast path.
        pin_second_build_off_verify_slices(&conn, &FIXTURE_DOCS);

        let r1 = build_document_index(&conn, dir.path()).expect("initial document index build");
        assert_eq!(
            r1.files_scanned,
            FIXTURE_DOCS.len(),
            "FIXTURE_DOCS must list every document the fixture writes"
        );
        assert!(r1.files_indexed >= 4);
        assert_eq!(r1.files_hashed, r1.files_scanned);
        let count_after_first = document_count(&conn);
        assert!(count_after_first >= 4);

        // Second build with unchanged files: 0 files read/hashed, 0 re-inserted
        let r2 = build_document_index(&conn, dir.path()).expect("second document index build");
        assert_eq!(r2.files_hashed, 0, "unchanged files must skip SHA-256");
        assert_eq!(
            r2.files_indexed, 0,
            "unchanged files must not be re-indexed"
        );
        assert_eq!(
            r2.chunks_inserted, 0,
            "unchanged files must insert 0 chunks"
        );
        assert_eq!(r2.files_skipped, r1.files_scanned);
        assert_eq!(document_count(&conn), count_after_first);
    }

    #[test]
    fn test_stale_file_removal() {
        let (dir, conn) = setup_test_project();

        // Build index
        build_document_index(&conn, dir.path()).unwrap();
        let count_before = document_count(&conn);
        assert!(count_before >= 4);

        // Delete a file
        std::fs::remove_file(dir.path().join("notes.txt")).unwrap();

        // Rebuild — should remove stale entries
        build_document_index(&conn, dir.path()).unwrap();
        let count_after = document_count(&conn);
        assert!(count_after < count_before);
    }

    #[test]
    fn test_is_ignored_dir() {
        assert!(is_ignored_dir(Path::new("/project/target")));
        assert!(is_ignored_dir(Path::new("/project/node_modules")));
        assert!(is_ignored_dir(Path::new("/project/.git")));
        assert!(is_ignored_dir(Path::new("/project/.pmat")));
        assert!(!is_ignored_dir(Path::new("/project/src")));
        assert!(!is_ignored_dir(Path::new("/project/docs")));
    }

    #[test]
    fn test_compute_document_checksum() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.txt");
        std::fs::write(&path, "hello world").unwrap();

        let checksum1 = compute_document_checksum(&path).unwrap();
        let checksum2 = compute_document_checksum(&path).unwrap();
        assert_eq!(checksum1, checksum2);
        assert_eq!(checksum1.len(), 64); // SHA256 hex

        std::fs::write(&path, "different content").unwrap();
        let checksum3 = compute_document_checksum(&path).unwrap();
        assert_ne!(checksum1, checksum3);
    }

    #[test]
    fn test_same_mtime_size_edit_caught_by_verify_slice_and_ctime() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let conn = Connection::open_in_memory().expect("open in-memory db");
        create_documents_schema(&conn).expect("create documents schema");

        let doc_path = dir.path().join("notes.txt");
        std::fs::write(&doc_path, "aaaa original content!").expect("write original notes.txt");

        let r1 = build_document_index(&conn, dir.path()).expect("build initial doc index");
        assert_eq!(r1.files_indexed, 1);

        // Overwrite with SAME length, different content
        std::fs::write(&doc_path, "zzzz modified content!").expect("write modified notes.txt");
        let new_stat = file_stat(&doc_path).expect("stat modified notes.txt");

        // 1) Simulate ctime change with identical mtime & size:
        //    overwrite cached doc_files row so mtime_ns and file_size match,
        //    but ctime_ns differs -> must be caught immediately on next build!
        conn.execute(
            "UPDATE doc_files SET mtime_ns = ?1, ctime_ns = ?2, file_size = ?3 WHERE file_path = 'notes.txt'",
            rusqlite::params![new_stat.mtime_ns, new_stat.ctime_ns.wrapping_sub(1), new_stat.file_size as i64],
        )
        .expect("update doc_files ctime");
        let r_ctime = build_document_index(&conn, dir.path()).expect("rebuild after ctime change");
        assert_eq!(
            r_ctime.files_indexed, 1,
            "ctime mismatch with same mtime+size must trigger re-index"
        );

        // 2) Now overwrite again with SAME length and force ALL cached stat fields
        //    (mtime_ns, ctime_ns, file_size) to match the new file (laundered stat).
        //    When the rotating 1/64 verify slice reaches 'notes.txt', it must heal!
        std::fs::write(&doc_path, "yyyy healed by slice!!").expect("write laundered notes.txt");
        let laundered_stat = file_stat(&doc_path).expect("stat laundered notes.txt");
        conn.execute(
            "UPDATE doc_files SET mtime_ns = ?1, ctime_ns = ?2, file_size = ?3 WHERE file_path = 'notes.txt'",
            rusqlite::params![
                laundered_stat.mtime_ns,
                laundered_stat.ctime_ns,
                laundered_stat.file_size as i64
            ],
        )
        .expect("update doc_files laundered stat");

        // Advance run_counter to the exact slice before 'notes.txt's slice
        let target_slice = doc_path_slice_hash("notes.txt") % DOC_VERIFY_SLICE_DIVISOR;
        let prev_counter = (target_slice + DOC_VERIFY_SLICE_DIVISOR - 1) % DOC_VERIFY_SLICE_DIVISOR;
        conn.execute(
            "INSERT OR REPLACE INTO doc_meta (key, value) VALUES ('run_counter', ?1)",
            rusqlite::params![prev_counter.to_string()],
        )
        .expect("set run_counter for verify slice");

        let r_slice = build_document_index(&conn, dir.path()).expect("rebuild on verify slice");
        assert_eq!(
            r_slice.files_hashed, 1,
            "rotating 1/64 slice must re-hash even when (mtime, ctime, size) all match"
        );
        assert_eq!(
            r_slice.files_indexed, 1,
            "rotating 1/64 slice must detect and heal same-size same-mtime edit"
        );
    }

    #[test]
    fn test_empty_document_recorded_in_doc_files_and_skipped() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let conn = Connection::open_in_memory().expect("open in-memory db");
        create_documents_schema(&conn).expect("create documents schema");

        // Empty markdown file produces 0 chunks
        std::fs::write(dir.path().join("empty.md"), "").expect("write empty.md");

        // Set run_counter so the 2nd build doesn't land on empty.md's verify slice
        let empty_slice = doc_path_slice_hash("empty.md") % DOC_VERIFY_SLICE_DIVISOR;
        let safe_start = (empty_slice + 1) % DOC_VERIFY_SLICE_DIVISOR;
        conn.execute(
            "INSERT OR REPLACE INTO doc_meta (key, value) VALUES ('run_counter', ?1)",
            rusqlite::params![safe_start.to_string()],
        )
        .expect("set run_counter off empty.md slice");

        let r1 = build_document_index(&conn, dir.path()).expect("first build on empty.md");
        assert_eq!(r1.files_scanned, 1);
        assert_eq!(r1.files_hashed, 1);
        assert_eq!(r1.files_indexed, 0);

        // Verify empty.md was recorded in doc_files despite 0 chunks
        let stats = load_doc_file_stats(&conn);
        assert!(
            stats.contains_key("empty.md"),
            "empty/zero-chunk document must be recorded in doc_files"
        );

        // Second build must hit the fast path with 0 re-hashes
        let r2 = build_document_index(&conn, dir.path()).expect("second build on empty.md");
        assert_eq!(r2.files_scanned, 1);
        assert_eq!(
            r2.files_hashed, 0,
            "empty document must be skipped on subsequent builds without re-hashing"
        );
        assert_eq!(r2.files_skipped, 1);
    }

    /// An extraction failure must not be cached: no `doc_files` row, the file
    /// is re-hashed and retried (and its error reported) on every build, and it
    /// is indexed as soon as extraction succeeds, even with the same contents
    /// it had before the failure.
    #[test]
    fn test_extraction_failure_is_retried_not_cached() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let conn = Connection::open_in_memory().expect("open in-memory db");
        create_documents_schema(&conn).expect("create documents schema");
        let doc_path = dir.path().join("guide.md");
        let good = "# Guide\n\nRetry marker body.\n";
        // Invalid UTF-8: `extract_markdown`'s `read_to_string` fails.
        let bad: &[u8] = b"# Guide\n\n\xff\xfe\xfd not utf-8 at all\n";

        std::fs::write(&doc_path, good).expect("write good guide.md");
        let r0 = build_document_index(&conn, dir.path()).expect("build initial good guide.md");
        assert_eq!(r0.files_indexed, 1);
        assert!(load_doc_file_stats(&conn).contains_key("guide.md"));

        // The file goes bad: the error is reported and its row is dropped.
        std::fs::write(&doc_path, bad).expect("write invalid utf-8 guide.md");
        let r1 = build_document_index(&conn, dir.path()).expect("build bad guide.md");
        assert_eq!(
            r1.errors.len(),
            1,
            "extraction error reported: {:?}",
            r1.errors
        );
        assert_eq!(r1.files_indexed, 0);
        assert!(
            !load_doc_file_stats(&conn).contains_key("guide.md"),
            "a failed extraction must not record a doc_files row"
        );
        let bad_checksum = compute_document_checksum(&doc_path).expect("hash bad guide.md");
        assert!(
            !file_is_current(&conn, "guide.md", &bad_checksum),
            "a failed extraction must not make the file look current"
        );

        // Unchanged bad file: retried (re-hashed), error reported again.
        let r2 = build_document_index(&conn, dir.path()).expect("retry bad guide.md");
        assert_eq!(r2.files_hashed, 1, "failed file must be re-hashed");
        assert_eq!(r2.files_skipped, 0, "failed file must not be skipped");
        assert_eq!(r2.errors.len(), 1, "error must be reported on every build");

        // Extraction succeeds again with the original contents: indexed.
        std::fs::write(&doc_path, good).expect("restore good guide.md");
        let r3 = build_document_index(&conn, dir.path()).expect("build recovered guide.md");
        assert!(r3.errors.is_empty(), "{:?}", r3.errors);
        assert_eq!(r3.files_indexed, 1, "recovered file must be re-indexed");
        assert!(document_count(&conn) >= 1);
    }
}
