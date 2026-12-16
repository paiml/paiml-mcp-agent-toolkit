//! A file the index walk stops reading (grown past the size limit, gained a NUL
//! byte, or deleted) must not break `pmat query` on the next run. These tests
//! drive the built binary, the same entry point users run.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// One mebibyte: the largest file the index walk reads.
const ONE_MIB: usize = 1_048_576;

fn write_bytes(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).expect("write fixture");
}

/// `first_line` followed by a line comment padded with `x` to exactly `total` bytes.
fn sized_text(first_line: &str, total: usize) -> Vec<u8> {
    let mut bytes = format!("{first_line}\n// ").into_bytes();
    bytes.resize(total - 1, b'x');
    bytes.push(b'\n');
    bytes
}

/// `first_line` followed by a comment whose byte at `offset` is NUL.
fn with_nul_at(first_line: &str, offset: usize) -> Vec<u8> {
    let mut bytes = format!("{first_line}\n// ").into_bytes();
    bytes.resize(offset, b'x');
    bytes.push(0);
    bytes.extend_from_slice(b"\n");
    bytes
}

/// `a.rs` holds `alpha_fn`, `b.rs` holds `beta_fn`, `c.rs` holds `gamma_fn`.
fn project(root: &Path) -> PathBuf {
    let src = root.join("src");
    fs::create_dir_all(&src).expect("create src");
    write_bytes(&src.join("a.rs"), b"pub fn alpha_fn() -> u32 { 1 }\n");
    write_bytes(&src.join("b.rs"), b"pub fn beta_fn() -> u32 { 2 }\n");
    write_bytes(&src.join("c.rs"), b"pub fn gamma_fn() -> u32 { 3 }\n");
    src
}

fn pmat_query(root: &Path, query: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pmat"))
        .current_dir(root)
        .args(["query", query])
        .env("NO_COLOR", "1")
        .output()
        .expect("run pmat query")
}

/// Run a query that must succeed: no panic, exit 0. Returns stdout.
fn query_ok(root: &Path, query: &str) -> String {
    let out = pmat_query(root, query);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("panicked"),
        "pmat query {query} panicked: {stderr}"
    );
    assert!(out.status.success(), "pmat query {query} failed: {stderr}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// After the drop, `gamma_fn` comes from `src/c.rs`, `alpha_fn` from `src/a.rs`,
/// and `beta_fn` (its file dropped) is not returned. Run twice: each run reads
/// what the previous run left on disk.
fn assert_b_dropped(root: &Path) {
    for _run in 0..2 {
        let gamma = query_ok(root, "gamma_fn");
        assert!(gamma.contains("src/c.rs"), "gamma_fn lost: {gamma}");
        assert!(!gamma.contains("src/b.rs"), "gamma_fn: {gamma}");
        let alpha = query_ok(root, "alpha_fn");
        assert!(alpha.contains("src/a.rs"), "alpha_fn lost: {alpha}");
        let beta = query_ok(root, "beta_fn");
        assert!(
            !beta.contains("src/b.rs"),
            "dropped beta_fn returned: {beta}"
        );
        assert!(!beta.contains("gamma_fn"), "beta_fn returned gamma: {beta}");
    }
}

fn build(root: &Path) {
    query_ok(root, "alpha_fn");
    assert!(
        root.join(".pmat").exists(),
        "the first query must persist an index"
    );
}

#[test]
fn file_grown_past_the_limit_is_dropped_on_query() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = project(dir.path());
    build(dir.path());

    write_bytes(
        &src.join("b.rs"),
        &sized_text("pub fn beta_fn() -> u32 { 2 }", ONE_MIB + 1),
    );
    assert_b_dropped(dir.path());
}

#[test]
fn file_gaining_a_nul_byte_is_dropped_on_query() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = project(dir.path());
    build(dir.path());

    write_bytes(
        &src.join("b.rs"),
        &with_nul_at("pub fn beta_fn() -> u32 { 2 }", 100),
    );
    assert_b_dropped(dir.path());
}

#[test]
fn deleted_file_is_dropped_on_query() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = project(dir.path());
    build(dir.path());

    fs::remove_file(src.join("b.rs")).expect("delete b.rs");
    assert_b_dropped(dir.path());
}

/// Filesystem mtimes are whole seconds on some hosts; the walk skips a file
/// whose mtime did not move, so a change made within the same second is missed.
const MTIME_TICK: std::time::Duration = std::time::Duration::from_millis(1100);

/// `src/fNNN.rs` for NNN in 0..100, each holding one function `qxNNNzz`.
fn hundred_files(root: &Path) -> PathBuf {
    let src = root.join("src");
    fs::create_dir_all(&src).expect("create src");
    for i in 0..100 {
        let text = format!("pub fn qx{i:03}zz() -> u32 {{ {i} }}\n");
        write_bytes(&src.join(format!("f{i:03}.rs")), text.as_bytes());
    }
    src
}

/// A NUL byte appended to `path`: the walk stops reading the file.
fn append_nul(path: &Path) {
    let mut bytes = fs::read(path).expect("read fixture");
    bytes.extend_from_slice(b"// \0\n");
    write_bytes(path, &bytes);
}

/// `pmat query <name> --limit 1 --format json`; returns stdout. The answer is
/// what each test asserts. Exit status is not asserted: a read-only `.pmat`
/// makes the binary exit 1 after printing its answer, on the base revision too.
fn query_json(root: &Path, name: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_pmat"))
        .current_dir(root)
        .args(["query", name, "--limit", "1", "--format", "json"])
        .env("NO_COLOR", "1")
        .output()
        .expect("run pmat query");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("panicked"),
        "pmat query {name} panicked: {stderr}"
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The top hit for `name` is `file`, and it is the function `name`.
fn assert_top_hit(root: &Path, name: &str, file: &str) {
    let out = query_json(root, name);
    assert!(
        out.contains(&format!("\"{file}\"")) && out.contains(&format!("\"{name}\"")),
        "pmat query {name}: expected {file} holding {name}, got: {out}"
    );
}

/// The file `file` is not a hit for `name`: the file was dropped from the index.
fn assert_not_hit(root: &Path, name: &str, file: &str) {
    let out = query_json(root, name);
    assert!(
        !out.contains(&format!("\"{file}\"")),
        "pmat query {name}: dropped file {file} returned: {out}"
    );
}

fn build_index(root: &Path) {
    query_ok(root, "qx000zz");
    assert!(
        root.join(".pmat").join("context.idx").exists(),
        "the first query must persist an index"
    );
}

/// A drop and an add in one run, with the same function count before and after
/// (f005 loses its function, zz.rs gains one). The count check alone never
/// saves this, so the stored rows still hold f005 at its old position.
#[test]
fn equal_count_drop_and_add_finds_the_right_functions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = hundred_files(dir.path());
    build_index(dir.path());

    std::thread::sleep(MTIME_TICK);
    append_nul(&src.join("f005.rs"));
    write_bytes(&src.join("zz.rs"), b"pub fn qxnewzz() -> u32 { 7 }\n");

    for _run in 0..2 {
        assert_top_hit(dir.path(), "qx050zz", "src/f050.rs");
        assert_top_hit(dir.path(), "qx099zz", "src/f099.rs");
        assert_top_hit(dir.path(), "qxnewzz", "src/zz.rs");
        assert_not_hit(dir.path(), "qx005zz", "src/f005.rs");
    }
}

/// The same drop, but another process holds the writer lock, so the save is
/// skipped. Search must not read the stale rows by position.
#[test]
fn drop_while_the_index_lock_is_held_finds_the_right_functions() {
    use fs2::FileExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let src = hundred_files(dir.path());
    build_index(dir.path());

    std::thread::sleep(MTIME_TICK);
    append_nul(&src.join("f005.rs"));

    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.path().join(".pmat").join("index.lock"))
        .expect("open index.lock");
    lock.try_lock_exclusive().expect("hold the writer lock");

    for _run in 0..2 {
        assert_top_hit(dir.path(), "qx050zz", "src/f050.rs");
        assert_top_hit(dir.path(), "qx099zz", "src/f099.rs");
        assert_not_hit(dir.path(), "qx005zz", "src/f005.rs");
    }
    drop(lock);
}

/// Puts the original mode back on the `.pmat` directory when dropped, so the
/// temp directory can be removed.
#[cfg(unix)]
struct RestoreMode(PathBuf, u32);

#[cfg(unix)]
impl Drop for RestoreMode {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(self.1));
    }
}

/// The same drop, with `.pmat` read-only, so the save fails.
#[cfg(unix)]
#[test]
fn drop_with_a_read_only_index_directory_finds_the_right_functions() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let src = hundred_files(dir.path());
    build_index(dir.path());

    std::thread::sleep(MTIME_TICK);
    append_nul(&src.join("f005.rs"));

    let pmat_dir = dir.path().join(".pmat");
    let original = fs::metadata(&pmat_dir)
        .expect("stat .pmat")
        .permissions()
        .mode();
    let _restore = RestoreMode(pmat_dir.clone(), original);
    fs::set_permissions(&pmat_dir, fs::Permissions::from_mode(original & !0o222))
        .expect("make .pmat read-only");

    assert!(
        fs::write(pmat_dir.join("probe"), b"x").is_err(),
        "precondition: a write into a read-only .pmat must fail (running as root?)"
    );

    for _run in 0..2 {
        assert_top_hit(dir.path(), "qx050zz", "src/f050.rs");
        assert_top_hit(dir.path(), "qx099zz", "src/f099.rs");
        assert_not_hit(dir.path(), "qx005zz", "src/f005.rs");
    }
}

/// The names of the functions the persisted database holds, read-only.
fn persisted_names(db: &Path) -> Vec<String> {
    use rusqlite::{Connection, OpenFlags};
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .expect("open context.db read-only");
    let mut stmt = conn
        .prepare("SELECT function_name FROM functions")
        .expect("prepare");
    stmt.query_map([], |row| row.get::<_, String>(0))
        .expect("query")
        .map(|r| r.expect("row"))
        .collect()
}

/// The identity and bytes of the database file. A save replaces the file, so a
/// rewrite changes the inode or the mtime even when the bytes come out the same.
#[cfg(unix)]
fn db_snapshot(db: &Path) -> (u64, i64, i64, Vec<u8>) {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(db).expect("stat context.db");
    (
        meta.ino(),
        meta.mtime(),
        meta.mtime_nsec(),
        fs::read(db).expect("read context.db"),
    )
}

/// One rename in one file, below the save threshold, over 100 functions. Search
/// must still answer for an untouched file through FTS (the doc says
/// `connections`, the query says `connecting`), the persisted database must hold
/// the new name, and a second query must not rewrite the database.
#[cfg(unix)]
#[test]
fn rename_below_threshold_is_saved_and_fts_still_answers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = hundred_files(dir.path());
    write_bytes(
        &src.join("f099.rs"),
        b"/// Handles connections gracefully.\npub fn qx099zz() -> u32 { 99 }\n",
    );
    build_index(dir.path());

    std::thread::sleep(MTIME_TICK);
    write_bytes(&src.join("f005.rs"), b"pub fn qx005yy() -> u32 { 1005 }\n");

    let db = dir.path().join(".pmat").join("context.db");
    assert_top_hit(dir.path(), "qx005yy", "src/f005.rs");

    let untouched = query_json(dir.path(), "connecting");
    assert!(
        untouched.contains("\"src/f099.rs\""),
        "FTS must find the untouched src/f099.rs for `connecting`: {untouched}"
    );

    assert!(
        db.exists(),
        "precondition: the persisted database is {}",
        db.display()
    );
    let names = persisted_names(&db);
    assert!(
        names.iter().any(|n| n == "qx005yy"),
        "the persisted database lacks the renamed function: {names:?}"
    );
    assert!(
        !names.iter().any(|n| n == "qx005zz"),
        "the persisted database still holds the old name: {names:?}"
    );

    let before = db_snapshot(&db);
    query_ok(dir.path(), "qx005yy");
    assert_eq!(
        db_snapshot(&db),
        before,
        "a second query rewrote context.db"
    );
}

/// One drop and nothing else, over 40+ functions: the 5% threshold does not
/// decide the save here.
#[test]
fn single_drop_over_many_functions_finds_the_right_functions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = hundred_files(dir.path());
    build_index(dir.path());

    std::thread::sleep(MTIME_TICK);
    append_nul(&src.join("f005.rs"));

    for _run in 0..2 {
        assert_top_hit(dir.path(), "qx050zz", "src/f050.rs");
        assert_top_hit(dir.path(), "qx099zz", "src/f099.rs");
        assert_not_hit(dir.path(), "qx005zz", "src/f005.rs");
    }
}
