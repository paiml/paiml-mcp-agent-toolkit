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

    super::emit_docs_section("alpha", 5, &project, &QueryOutputFormat::Text, true, &[])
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
