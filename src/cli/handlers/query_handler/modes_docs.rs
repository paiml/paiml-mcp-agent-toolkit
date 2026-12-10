// ── Document search helpers ─────────────────────────────────────────────────

/// Handle `--docs-only` mode: search only documents, skip code index.
pub(super) fn handle_docs_search(
    query: &str,
    limit: usize,
    project_path: &PathBuf,
    format: &QueryOutputFormat,
    quiet: bool,
) -> anyhow::Result<()> {
    let doc_results = run_document_query(query, limit, project_path, quiet)?;

    match format {
        QueryOutputFormat::Json => {
            let json = serde_json::to_string_pretty(&doc_results)
                .map_err(|e| anyhow::anyhow!("JSON serialize: {e}"))?;
            println!("{json}");
        }
        _ => {
            print_document_results(&doc_results, false);
        }
    }
    Ok(())
}

/// Emit a document results section appended after code results (for `--docs`).
pub(super) fn emit_docs_section(
    query: &str,
    limit: usize,
    project_path: &PathBuf,
    format: &QueryOutputFormat,
    quiet: bool,
) -> anyhow::Result<()> {
    let doc_results = run_document_query(query, limit, project_path, quiet)?;

    if doc_results.is_empty() {
        return Ok(());
    }

    match format {
        QueryOutputFormat::Json => {
            // Documents go to STDERR, not stdout.
            //
            // `--docs` is on by default, and this used to `println!` a second
            // top-level JSON document after the code-results array. Two
            // concatenated documents are not valid JSON, so the default output
            // of `pmat query --format json` — the search command CLAUDE.md
            // mandates over grep — could not be piped to `jq` at all; only
            // `--no-docs` parsed. stdout now carries exactly one document.
            //
            // stderr is where the sibling `raw_matches` section already goes
            // (`print_raw_results`), so this keeps the two supplementary
            // sections consistent and loses no data. For documents as
            // machine-readable stdout, use `--docs-only`.
            let json = serde_json::json!({ "documents": doc_results });
            eprintln!(
                "{}",
                serde_json::to_string_pretty(&json)
                    .map_err(|e| anyhow::anyhow!("JSON serialize: {e}"))?
            );
        }
        _ => {
            print_document_results(&doc_results, true);
        }
    }
    Ok(())
}

/// Execute the document query: build index if needed, then FTS5 search.
pub(super) fn run_document_query(
    query: &str,
    limit: usize,
    project_path: &PathBuf,
    quiet: bool,
) -> anyhow::Result<Vec<crate::services::agent_context::DocumentResult>> {
    use crate::services::agent_context::function_index::sqlite_backend::open_db;

    if super::indexing::is_linked_worktree(project_path) {
        return run_shared_document_query(query, limit, project_path, quiet);
    }

    // Dedicated document index DB, separate from `.pmat/context.db` (GH-2157).
    // Sharing `context.db` advanced its mtime past `context.idx/manifest.json`
    // on every default `--docs` query, poisoning the code index staleness check
    // and causing every code index save to wipe indexed documents.
    //
    // Legacy `context.db` files created before this split may still contain
    // orphaned `documents` / `documents_fts` tables. We deliberately do NOT
    // mutate `context.db` here (doing so would advance `context.db`'s mtime
    // past `manifest.json`). Those tables stay in `context.db` until its next
    // full rewrite by `save_to_sqlite` (whose `create_schema` omits them), and
    // that happens only when a code-index build saves (files changed above the
    // save threshold, or a rebuild). On an unchanged repo they can remain
    // indefinitely. That is dead weight on disk only: nothing reads document
    // tables from `context.db` any more; `.pmat/documents.db` owns every
    // document row. `test_legacy_context_db_documents_upgrade_to_documents_db`
    // pins both halves.
    let db_path = project_path.join(".pmat").join("documents.db");
    if !db_path.exists() {
        // Need to create DB with schema first. The directory carries its own
        // ignore rule (#1070); `open_db` below reports if it could not be made.
        crate::utils::pmat_cache_dir::ensure_cache_dir(project_path);
    }

    let conn = open_db(&db_path).map_err(|e| anyhow::anyhow!("{e}"))?;
    build_and_query_documents(&conn, query, limit, project_path, quiet)
}

/// Linked worktree (`.git` is a file): the document store lives in the
/// repository's shared git dir, one store per worktree at
/// `<git-common-dir>/pmat/worktrees/<key>/documents.db`, so no `.pmat` is created
/// in the worktree and no checkout reads or replaces another's rows. The writer
/// takes a non-blocking lock; when it is busy the worktree's own store is served
/// read-only, and with no store the docs section is skipped. Nothing blocks.
fn run_shared_document_query(
    query: &str,
    limit: usize,
    project_path: &PathBuf,
    quiet: bool,
) -> anyhow::Result<Vec<crate::services::agent_context::DocumentResult>> {
    use crate::services::agent_context::function_index::sqlite_backend::open_db;

    let Some(dir) = worktree_docs_store_dir(project_path) else {
        return Ok(Vec::new());
    };
    let db_path = dir.join("documents.db");
    let Some(_lock) = try_store_writer_lock(&dir) else {
        return query_existing_store_readonly(&db_path, query, limit, quiet);
    };
    let conn = open_db(&db_path).map_err(|e| anyhow::anyhow!("{e}"))?;
    build_and_query_documents(&conn, query, limit, project_path, quiet)
}

/// The document store directory of the linked worktree at `project_path`, derived
/// the same way the query path derives it. `None` when git cannot answer.
pub(super) fn worktree_docs_store_dir(project_path: &PathBuf) -> Option<PathBuf> {
    let common = git_common_dir(project_path)?;
    let root = crate::utils::pmat_cache_dir::linked_worktree_root(project_path)
        .unwrap_or_else(|| project_path.clone());
    Some(worktree_store_dir(&common, &root))
}

/// The repository's common git dir (`.git` for a checkout, the shared dir for a
/// linked worktree), absolute. `None` when git cannot answer.
fn git_common_dir(project_path: &std::path::Path) -> Option<PathBuf> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(project_path)
        .args(["rev-parse", "--git-common-dir"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    Some(if raw.is_absolute() {
        raw
    } else {
        project_path.join(raw)
    })
}

/// The document store directory of one linked worktree, keyed by its canonical
/// root so that two checkouts never share rows.
fn worktree_store_dir(common: &std::path::Path, root: &std::path::Path) -> PathBuf {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    root.hash(&mut hasher);
    common
        .join("pmat")
        .join("worktrees")
        .join(format!("{:016x}", hasher.finish()))
}

/// Non-blocking exclusive lock on `<dir>/index.lock`, the writer lock the code
/// index also uses. `None` when it is busy or cannot be taken.
fn try_store_writer_lock(dir: &std::path::Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(dir).ok()?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("index.lock"))
        .ok()?;
    fs2::FileExt::try_lock_exclusive(&file).ok()?;
    Some(file)
}

/// Serve an existing document store read-only; no store means no results. A
/// store a busy writer is still creating (or cannot be read) is skipped with a
/// one-line notice: a reader never fails the query over a docs writer.
fn query_existing_store_readonly(
    db_path: &std::path::Path,
    query: &str,
    limit: usize,
    quiet: bool,
) -> anyhow::Result<Vec<crate::services::agent_context::DocumentResult>> {
    use crate::services::agent_context::document_index::query_documents;
    use crate::services::agent_context::function_index::sqlite_backend::open_db_readonly;

    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let served = open_db_readonly(db_path)
        .map_err(|e| e.to_string())
        .and_then(|conn| query_documents(&conn, query, limit).map_err(|e| e.to_string()));
    match served {
        Ok(results) => Ok(results),
        Err(e) => {
            if !quiet {
                eprintln!("{DIM}Documents skipped: docs store busy and unreadable ({e}).{RESET}");
            }
            Ok(Vec::new())
        }
    }
}

/// Create the documents schema, index the project's documents, then search.
fn build_and_query_documents(
    conn: &rusqlite::Connection,
    query: &str,
    limit: usize,
    project_path: &PathBuf,
    quiet: bool,
) -> anyhow::Result<Vec<crate::services::agent_context::DocumentResult>> {
    use crate::services::agent_context::document_index::{build_document_index, query_documents};

    // Ensure documents schema exists (may be missing on pre-existing DBs)
    crate::services::agent_context::document_index::create_documents_schema(conn)
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    // Lazy-build document index
    if !quiet {
        eprint!("{DIM}Building document index...{RESET}");
    }
    let build_result =
        build_document_index(conn, project_path).map_err(|e| anyhow::anyhow!("{e}"))?;
    if !quiet {
        eprintln!(
            "\r{DIM}Documents: {} scanned, {} indexed, {} cached{RESET}",
            build_result.files_scanned, build_result.files_indexed, build_result.files_skipped
        );
        for err in &build_result.errors {
            eprintln!("{DIM}{YELLOW}  warn: {err}{RESET}");
        }
    }

    query_documents(conn, query, limit).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Print document results to terminal with colors.
pub(super) fn print_document_results(
    results: &[crate::services::agent_context::DocumentResult],
    show_separator: bool,
) {
    // Every sequence below goes through `colors::seq`, the one place that
    // decides whether this binary emits colour. These were the raw constants
    // interpolated directly, so this printer coloured unconditionally:
    // `--color never` did not silence it, and redirecting the output wrote
    // escapes into the file. That is the same defect `tint` had, in a third
    // place — the constants stay importable, so the guard belongs at the use
    // site, and pointing at the shared rule keeps a fourth copy from appearing.
    use crate::cli::colors::seq;
    let (bold, dim, reset) = (seq(BOLD), seq(DIM), seq(RESET));
    let (red, green, yellow, cyan) = (seq(RED), seq(GREEN), seq(YELLOW), seq(CYAN));
    if results.is_empty() {
        eprintln!("{dim}No document matches found.{reset}");
        return;
    }

    if show_separator {
        println!("\n{bold}-- Document Results --{reset}\n");
    }

    for (i, r) in results.iter().enumerate() {
        let doc_type_badge = match r.doc_type.as_str() {
            "pdf" => format!("{red}PDF{reset}"),
            "svg" => format!("{green}SVG{reset}"),
            "image" => format!("{yellow}IMG{reset}"),
            "markdown" => format!("{cyan}MD{reset}"),
            "plaintext" => format!("{dim}TXT{reset}"),
            other => other.to_string(),
        };

        let location = if let Some(page) = r.page_number {
            format!(" p.{page}")
        } else if let Some(ref heading) = r.section_heading {
            format!(" \u{00a7} {heading}")
        } else {
            String::new()
        };

        let quality_bar = if r.extraction_quality >= 0.8 {
            format!("{green}\u{25cf}{reset}")
        } else if r.extraction_quality >= 0.5 {
            format!("{yellow}\u{25cf}{reset}")
        } else {
            format!("{red}\u{25cb}{reset}")
        };

        println!(
            "{dim}{:>3}.{reset} [{doc_type_badge}] {quality_bar} {bold}{}{reset}{dim}{location}{reset}",
            i + 1,
            r.file_path,
        );

        // Print snippet (first 200 chars)
        let snippet = if r.snippet.len() > 200 {
            format!("{}...", &r.snippet[..200])
        } else {
            r.snippet.clone()
        };
        println!("     {dim}{snippet}{reset}");
    }

    println!(
        "\n{dim}Found {} document match{}{reset}",
        results.len(),
        if results.len() == 1 { "" } else { "es" }
    );
}

/// Apply coverage diff enrichment from a baseline file
pub(super) fn apply_coverage_diff(
    results: &mut [QueryResult],
    project_path: &std::path::Path,
    diff_path: &std::path::Path,
    quiet: bool,
) {
    match std::fs::read_to_string(diff_path) {
        Ok(json) => match build_coverage_map(&json, project_path) {
            Ok(baseline) => {
                enrich_with_coverage_diff(results, &baseline);
            }
            Err(e) => {
                if !quiet {
                    eprintln!("Warning: Could not parse coverage baseline: {}", e);
                }
            }
        },
        Err(e) => {
            if !quiet {
                eprintln!(
                    "Warning: Could not read coverage baseline {}: {}",
                    diff_path.display(),
                    e
                );
            }
        }
    }
}

#[cfg(test)]
mod modes_docs_upgrade_tests {
    use super::run_document_query;
    use crate::services::agent_context::document_index::create_documents_schema;
    use crate::services::agent_context::function_index::sqlite_backend::{
        open_db, open_db_readonly, save_to_sqlite,
    };
    use crate::services::agent_context::{GraphMetrics, IndexManifest};
    use std::collections::{HashMap, HashSet};

    #[test]
    fn test_legacy_context_db_documents_upgrade_to_documents_db() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let project_path = dir.path().to_path_buf();
        std::fs::write(
            project_path.join("GUIDE.md"),
            "# Quantum Architecture\n\nUnique upgrade marker phrase for migration test.\n",
        )
        .expect("write GUIDE.md");

        let pmat_dir = project_path.join(".pmat");
        std::fs::create_dir_all(&pmat_dir).expect("create .pmat dir");
        let legacy_context_db = pmat_dir.join("context.db");

        // Simulate a legacy context.db that still has documents + documents_fts rows
        let conn = open_db(&legacy_context_db).expect("open legacy context.db");
        create_documents_schema(&conn).expect("create legacy documents schema");
        conn.execute(
            "INSERT INTO documents (file_path, doc_type, chunk_index, text_content, file_checksum)
             VALUES ('GUIDE.md', 'markdown', 0, 'Unique upgrade marker phrase for migration test.', 'legacy')",
            [],
        )
        .expect("insert legacy document row");
        drop(conn);

        // Pin context.db's mtime to a fixed past value so an unwanted write
        // during the query is detected regardless of filesystem timestamp
        // granularity, without sleeping.
        let pinned_mtime = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options()
            .write(true)
            .open(&legacy_context_db)
            .expect("open legacy context.db for mtime pin")
            .set_modified(pinned_mtime)
            .expect("pin legacy context.db mtime");
        let context_bytes_before =
            std::fs::read(&legacy_context_db).expect("read legacy context.db before query");
        let context_mtime_before = std::fs::metadata(&legacy_context_db)
            .expect("stat legacy context.db before query")
            .modified()
            .expect("read legacy context.db mtime before query");
        assert_eq!(context_mtime_before, pinned_mtime);

        // Run document query: must create `.pmat/documents.db`, return non-duplicated
        // results, and NOT mutate `context.db` (preserving its mtime).
        let results = run_document_query("Quantum Architecture", 10, &project_path, true)
            .expect("run initial document query");
        assert_eq!(
            results.len(),
            1,
            "upgrade must return exactly 1 result without duplicates: {results:?}"
        );
        assert_eq!(results[0].file_path, "GUIDE.md");
        assert!(
            pmat_dir.join("documents.db").exists(),
            "documents.db must be created"
        );
        let context_mtime_after = std::fs::metadata(&legacy_context_db)
            .expect("stat legacy context.db after query")
            .modified()
            .expect("read legacy context.db mtime after query");
        assert_eq!(
            context_mtime_before, context_mtime_after,
            "document query must not advance context.db mtime"
        );
        assert_eq!(
            std::fs::read(&legacy_context_db).expect("read legacy context.db after query"),
            context_bytes_before,
            "document query must not write context.db"
        );

        // Until the next code-index save the legacy tables stay in context.db:
        // the byte-equality check above proves the query path left the file
        // (and so its `documents` / `documents_fts` tables) exactly as created.
        // They are not read: the single result came from documents.db.
        let docs_conn =
            rusqlite::Connection::open(pmat_dir.join("documents.db")).expect("open documents.db");
        let docs_rows: i64 = docs_conn
            .query_row(
                "SELECT COUNT(*) FROM documents WHERE file_path = 'GUIDE.md'",
                [],
                |r| r.get(0),
            )
            .expect("count GUIDE.md rows in documents.db");
        assert!(docs_rows >= 1, "documents.db owns the GUIDE.md rows");
        drop(docs_conn);

        // Next code-index save cleanly replaces context.db without legacy document tables
        let manifest = IndexManifest {
            version: "2.0.0".to_string(),
            built_at: "2026-12-07T00:00:00Z".to_string(),
            project_root: project_path.to_string_lossy().to_string(),
            function_count: 0,
            file_count: 0,
            languages: vec![],
            avg_tdg_score: 0.0,
            tdg_scale: crate::services::agent_context::TDG_SCALE.to_string(),
            file_checksums: HashMap::new(),
            last_incremental_changes: 0,
            run_counter: 0,
        };
        save_to_sqlite(
            &legacy_context_db,
            &[],
            &HashMap::new(),
            &Vec::<GraphMetrics>::new(),
            &manifest,
            &HashSet::new(),
        )
        .expect("save replacement context.db");

        let ro_conn = open_db_readonly(&legacy_context_db).expect("reopen context.db read-only");
        let legacy_tables: i64 = ro_conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('documents', 'documents_fts', 'doc_files')",
                [],
                |r| r.get(0),
            )
            .expect("count legacy tables in context.db");
        assert_eq!(
            legacy_tables, 0,
            "save_to_sqlite must produce context.db without orphaned legacy document tables"
        );

        // Document queries continue to work seamlessly from documents.db
        let results_after = run_document_query("Quantum Architecture", 10, &project_path, true)
            .expect("run post-save document query");
        assert_eq!(results_after.len(), 1);
    }
}
