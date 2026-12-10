//! Regression tests for the `-- Document Results --` gate.
//!
//! Kept in their own file (declared with `#[path]` in `mod.rs` after the
//! `include!`) because `query_execution.rs` is `include!`d — a `#[cfg(test)]`
//! module inside it would put items after a test module.

use super::should_emit_docs_section;

/// `--files-with-matches` is `rg -l`: one path per line, nothing else.
///
/// The document printer used to ignore the flag entirely, so the paths were
/// followed by a `-- Document Results --` heading and numbered markdown-table
/// snippets — 1.6KB of prose fed to a consumer reading filenames.
#[test]
fn files_with_matches_suppresses_the_document_section() {
    assert!(
        !should_emit_docs_section(true, false, true, false),
        "--files-with-matches must print paths and nothing else"
    );
}

/// `--count` is `rg -c`: one `path:count` per line, nothing else.
#[test]
fn count_suppresses_the_document_section() {
    assert!(
        !should_emit_docs_section(true, false, false, true),
        "--count must print path:count lines and nothing else"
    );
}

/// The ordinary case is untouched: documents still follow code results.
#[test]
fn plain_query_still_gets_the_document_section() {
    assert!(should_emit_docs_section(true, false, false, false));
}

/// The pre-existing suppressions still hold.
#[test]
fn no_docs_and_lexical_modes_still_suppress() {
    assert!(
        !should_emit_docs_section(false, false, false, false),
        "--no-docs"
    );
    assert!(
        !should_emit_docs_section(true, true, false, false),
        "--regex/--literal search the raw tree, not the document index"
    );
}

/// Run `git` in `dir`, failing the test on error.
fn git(dir: &std::path::Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?} failed in {dir:?}");
}

/// A default `--docs` query in a linked worktree (`.git` is a file) returns its
/// documents, keeps the store in the repository's shared git dir, and creates
/// no `.pmat` in the worktree.
#[test]
fn linked_worktree_docs_query_returns_results_and_writes_no_pmat() {
    use super::modes::run_document_query;

    let temp = tempfile::TempDir::new().expect("tempdir");
    let main = temp.path().join("main");
    let wt = temp.path().join("wt");
    std::fs::create_dir_all(&main).expect("create main repo");
    git(&main, &["init", "-q"]);
    git(
        &main,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ],
    );
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "docs-wt",
            &wt.to_string_lossy(),
        ],
    );
    std::fs::write(
        wt.join("GUIDE.md"),
        "# Overlay Guide\n\nLinked worktree documents marker.\n",
    )
    .expect("write GUIDE.md");

    let results = run_document_query("marker", 5, &wt, true).expect("docs query");

    assert!(
        !results.is_empty(),
        "documents must come back in a linked worktree"
    );
    assert!(
        !wt.join(".pmat").exists(),
        "a linked worktree must never create .pmat"
    );
    assert!(
        main.join(".git/pmat/worktrees").is_dir(),
        "the document store must live in the shared git dir, per worktree"
    );
}

/// Two linked worktrees with different documents: each one's query returns its
/// own documents, A's rows survive B's build, and A never serves B's rows.
#[test]
fn linked_worktrees_keep_their_own_documents() {
    use super::modes::run_document_query;

    let temp = tempfile::TempDir::new().expect("tempdir");
    let main = temp.path().join("main");
    let wt_a = temp.path().join("wt-a");
    let wt_b = temp.path().join("wt-b");
    std::fs::create_dir_all(&main).expect("create main repo");
    git(&main, &["init", "-q"]);
    git(
        &main,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ],
    );
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "docs-a",
            &wt_a.to_string_lossy(),
        ],
    );
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "docs-b",
            &wt_b.to_string_lossy(),
        ],
    );
    // Same relative path in both worktrees: the store is keyed by it.
    std::fs::write(wt_a.join("GUIDE.md"), "# Alpha Guide\n\nalphadoc marker.\n")
        .expect("write A GUIDE.md");
    std::fs::write(wt_b.join("GUIDE.md"), "# Beta Guide\n\nbetadoc marker.\n")
        .expect("write B GUIDE.md");

    let a_own = run_document_query("alphadoc", 5, &wt_a, true).expect("A docs query");
    assert!(!a_own.is_empty(), "A must return its own documents");
    let b_own = run_document_query("betadoc", 5, &wt_b, true).expect("B docs query");
    assert!(!b_own.is_empty(), "B must return its own documents");

    // Hold the writer lock on the path the production code derives for A's
    // store, so A's query takes the read-only branch. That branch must serve
    // A's own rows only, never B's.
    let lock_dir = super::modes::worktree_docs_store_dir(&wt_a).expect("A store dir");
    std::fs::create_dir_all(&lock_dir).expect("create A store dir");
    let held = std::fs::File::create(lock_dir.join("index.lock")).expect("create lock");
    fs2::FileExt::try_lock_exclusive(&held).expect("hold the writer lock");

    let a_own_locked = run_document_query("alphadoc", 5, &wt_a, true).expect("A locked query");
    assert!(
        !a_own_locked.is_empty(),
        "A must return its own documents while its store is busy"
    );
    let a_sees_b = run_document_query("betadoc", 5, &wt_a, true).expect("A cross query");
    assert!(
        a_sees_b.is_empty(),
        "A must never serve B's documents: {a_sees_b:?}"
    );
    drop(held);
    let a_after = run_document_query("alphadoc", 5, &wt_a, true).expect("A query after B");
    assert!(!a_after.is_empty(), "A's rows must survive B's build");
}

/// A busy docs writer must never fail a reader's query. The writer holds the
/// lock while its store is still schema-less (mid-create), so the read-only path
/// must skip the docs section and return `Ok`: code results still print and the
/// command exits 0.
#[test]
fn busy_docs_writer_never_fails_the_query() {
    use super::modes::{run_document_query, worktree_docs_store_dir};

    let temp = tempfile::TempDir::new().expect("tempdir");
    let main = temp.path().join("main");
    let wt = temp.path().join("wt");
    std::fs::create_dir_all(&main).expect("create main repo");
    git(&main, &["init", "-q"]);
    git(
        &main,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ],
    );
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "busy-wt",
            &wt.to_string_lossy(),
        ],
    );
    std::fs::write(
        wt.join("GUIDE.md"),
        "# Overlay Guide\n\nBusy writer marker.\n",
    )
    .expect("write GUIDE.md");
    run_document_query("marker", 5, &wt, true).expect("first docs query builds the store");

    // The writer is mid-create: the store file exists but has no schema yet.
    let dir = worktree_docs_store_dir(&wt).expect("worktree store dir");
    for name in ["documents.db", "documents.db-wal", "documents.db-shm"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    std::fs::write(dir.join("documents.db"), b"").expect("write half-created store");
    let held = std::fs::File::create(dir.join("index.lock")).expect("create lock");
    fs2::FileExt::try_lock_exclusive(&held).expect("hold the writer lock");

    let results = run_document_query("marker", 5, &wt, true);
    assert!(
        results.is_ok(),
        "a busy docs writer must not fail the query: {:?}",
        results.err()
    );
}

/// Sweep: a plain `pmat query` (default flags, `--docs` on) in a linked worktree
/// leaves no `.pmat` behind, whichever writer it reaches (code index, document
/// store, or anything else on the path).
#[tokio::test]
async fn linked_worktree_plain_query_writes_no_pmat() {
    use crate::cli::QueryOutputFormat;

    let temp = tempfile::TempDir::new().expect("tempdir");
    let main = temp.path().join("main");
    let wt = temp.path().join("wt");
    std::fs::create_dir_all(&main).expect("create main repo");
    git(&main, &["init", "-q"]);
    git(
        &main,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ],
    );
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "plain-wt",
            &wt.to_string_lossy(),
        ],
    );
    std::fs::create_dir_all(wt.join("src")).expect("create src");
    std::fs::write(wt.join("src/lib.rs"), "pub fn alpha() -> u32 { 1 }\n").expect("write lib.rs");
    std::fs::write(
        wt.join("GUIDE.md"),
        "# Overlay Guide\n\nLinked worktree documents marker.\n",
    )
    .expect("write GUIDE.md");

    // `handle_query` with default flags; `docs` on.
    let result = super::handle_query(
        "alpha".to_string(), // query
        5,                   // limit
        None,                // min_grade
        None,                // max_complexity
        None,                // language
        None,                // path_pattern
        wt.clone(),          // project_path
        QueryOutputFormat::Text,
        false,      // include_source
        false,      // rebuild_index
        false,      // exclude_tests
        None,       // rank_by
        None,       // min_pagerank
        Vec::new(), // include_project
        false,      // churn
        false,      // duplicates
        false,      // entropy
        false,      // faults
        false,      // coverage
        false,      // uncovered_only
        None,       // coverage_diff
        None,       // coverage_file
        false,      // coverage_gaps
        false,      // include_excluded
        None,       // definition_type
        false,      // code
        false,      // git_history
        false,      // regex
        false,      // literal
        None,       // search_mode
        false,      // raw
        false,      // case_sensitive
        false,      // ignore_case
        Vec::new(), // exclude
        Vec::new(), // exclude_file
        false,      // files_with_matches
        false,      // count
        None,       // after_context
        None,       // before_context
        None,       // context_lines
        false,      // ptx_flow
        false,      // ptx_diagnostics
        false,      // suggest_rename
        false,      // apply
        true,       // docs
        false,      // docs_only
        false,      // extract_candidates
        0,          // max_module_lines
        0,          // max_files
    )
    .await;

    result.expect("plain query in a linked worktree");
    assert!(
        !wt.join(".pmat").exists(),
        "a plain query in a linked worktree must never create .pmat"
    );
}

/// GH-2157: Document indexing must write to `.pmat/documents.db`, never
/// `.pmat/context.db`, so `--docs` does not advance `context.db` mtime past
/// `context.idx/manifest.json` or trigger `check_manifest_not_older_than_db`.
#[test]
fn docs_index_write_does_not_poison_context_db_mtime() {
    use crate::cli::QueryOutputFormat;
    use crate::services::agent_context::AgentContextIndex;

    let temp = tempfile::TempDir::new().expect("tempdir");
    let project = temp.path().to_path_buf();
    std::fs::create_dir_all(project.join("src")).expect("create src");
    std::fs::write(project.join("src/lib.rs"), "pub fn alpha() -> u32 { 1 }\n")
        .expect("write src/lib.rs");
    std::fs::write(
        project.join("README.md"),
        "# Alpha Guide\n\nArchitecture notes for alpha.\n",
    )
    .expect("write README.md");

    let index_path = project.join(".pmat/context.idx");
    let built = AgentContextIndex::build(&project).expect("build index");
    built.save(&index_path).expect("save index");

    let context_db = project.join(".pmat/context.db");
    let original_mtime = std::fs::metadata(&context_db)
        .expect("context.db metadata")
        .modified()
        .expect("context.db mtime");

    // Pin context.db's mtime to a fixed past value instead of sleeping, so any
    // accidental write moves it whatever the filesystem's timestamp
    // granularity. The original mtime is restored before the reload below so
    // the staleness check sees the index exactly as saved.
    let set_mtime = |t: std::time::SystemTime| {
        std::fs::File::options()
            .write(true)
            .open(&context_db)
            .expect("open context.db to set mtime")
            .set_modified(t)
            .expect("set context.db mtime");
    };
    let pinned_mtime = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    set_mtime(pinned_mtime);
    let bytes_before = std::fs::read(&context_db).expect("read context.db");
    let mtime_before = std::fs::metadata(&context_db)
        .expect("context.db metadata")
        .modified()
        .expect("context.db mtime");
    assert_eq!(mtime_before, pinned_mtime, "mtime pin took effect");

    super::emit_docs_section("alpha", 5, &project, &QueryOutputFormat::Text, true)
        .expect("emit_docs_section should succeed");

    assert!(
        project.join(".pmat/documents.db").exists(),
        "documents must be stored in .pmat/documents.db"
    );
    let mtime_after = std::fs::metadata(&context_db)
        .expect("context.db metadata after")
        .modified()
        .expect("context.db mtime after");
    assert_eq!(
        mtime_before, mtime_after,
        "document indexing must not modify context.db mtime"
    );
    assert_eq!(
        std::fs::read(&context_db).expect("read context.db after"),
        bytes_before,
        "document indexing must not write context.db"
    );
    set_mtime(original_mtime);

    // Loading the function index must succeed without staleness discard.
    let reloaded = AgentContextIndex::load(&index_path)
        .expect("context.db must remain fresh after document indexing");
    assert_eq!(reloaded.all_functions().len(), built.all_functions().len());
}
