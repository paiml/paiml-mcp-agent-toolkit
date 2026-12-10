#![cfg_attr(coverage_nightly, coverage(off))]
//! File filters shared by the full index build and the incremental update.

use super::helpers::is_ignored_dir;
use std::io::Read;
use std::path::Path;

/// Largest file the index reads; bigger files are skipped whole.
pub(super) const MAX_INDEXED_FILE_BYTES: u64 = 1024 * 1024;

/// Bytes sniffed from the start of a file to decide whether it is binary.
const BINARY_SNIFF_BYTES: usize = 8192;

/// Walk builder for both index walks: hidden entries (`.git`, `.pmat`) are
/// skipped, `.gitignore` is honoured even outside a git checkout, ignored
/// directories are pruned, and only indexable files are yielded.
pub(super) fn index_walk_builder(root: &Path) -> ignore::WalkBuilder {
    let mut builder = ignore::WalkBuilder::new(root);
    builder
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .filter_entry(|e| {
            if e.file_type().is_some_and(|t| t.is_dir()) {
                !is_ignored_dir(e.path())
            } else {
                is_indexable_file(e.path())
            }
        })
        .sort_by_file_path(Path::cmp);
    builder
}

/// True for a regular file of at most [`MAX_INDEXED_FILE_BYTES`] whose first
/// bytes hold no NUL (a binary, not source).
pub(super) fn is_indexable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    meta.is_file() && meta.len() <= MAX_INDEXED_FILE_BYTES && !looks_binary(path)
}

fn looks_binary(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return true;
    };
    let mut sniff = [0u8; BINARY_SNIFF_BYTES];
    let read = file.read(&mut sniff).unwrap_or(0);
    sniff[..read].contains(&0)
}

#[cfg(test)]
mod tests {
    use super::super::AgentContextIndex;
    use std::path::Path;

    fn write(root: &Path, rel: &str, bytes: &[u8]) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("test step")).expect("test step");
        std::fs::write(path, bytes).expect("test step");
    }

    /// The walk obeys `.gitignore` even outside a git checkout, skips
    /// `target/`, `.git/` and `.pmat/`, and skips binary and >1 MiB files.
    #[test]
    fn walker_skips_ignored_dirs_binaries_and_oversized_files() {
        let tmp = tempfile::TempDir::new().expect("test step");
        let root = tmp.path();
        write(root, ".gitignore", b"generated/\n");
        write(root, "src/a.rs", b"fn alpha() { let a = 1; }\n");
        write(root, "generated/g.rs", b"fn generated_fn() {}\n");
        write(root, "target/t.rs", b"fn target_fn() {}\n");
        write(root, ".pmat/p.rs", b"fn pmat_fn() {}\n");

        let mut binary = b"fn binary_fn() {}\n".to_vec();
        binary.extend_from_slice(&[0u8; 16]);
        write(root, "src/bin.rs", &binary);

        let mut big = b"fn big_fn() {}\n".to_vec();
        big.resize(1024 * 1024 + 1, b' ');
        write(root, "src/big.rs", &big);

        let index = AgentContextIndex::build(root).expect("test step");
        let files = &index.manifest().file_checksums;
        assert!(
            files.contains_key("src/a.rs"),
            "plain source must be indexed"
        );
        for skipped in [
            "generated/g.rs",
            "target/t.rs",
            ".pmat/p.rs",
            "src/bin.rs",
            "src/big.rs",
        ] {
            assert!(
                !files.contains_key(skipped),
                "{skipped} must not be indexed"
            );
        }
        assert!(index.get_function("src/a.rs", "alpha").is_some());
        for name in [
            "generated_fn",
            "target_fn",
            "pmat_fn",
            "binary_fn",
            "big_fn",
        ] {
            assert!(
                index
                    .all_functions()
                    .iter()
                    .all(|f| f.function_name != name),
                "{name} leaked into the index"
            );
        }
    }
}
