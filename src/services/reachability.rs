//! Which tracked `.rs` files does the build actually compile?
//!
//! pmat's unit of analysis has always been the FILE — discovery is
//! `git ls-files` filtered by extension, and every analyzer inherits that
//! universe. Rust's unit of compilation is the TARGET, reached through a module
//! graph. Nothing reconciled the two, and rustc emits no diagnostic for a `.rs`
//! file that no `mod`, `#[path]` or `include!` reaches.
//!
//! The gap is not theoretical. A stack-wide audit found ~475 tracked files,
//! over 320,000 lines and ~8,900 `#[test]` functions that no compilation unit
//! reaches (depyler 109 files, bashrs 239, aprender 105, whisper.apr 121).
//! pmat had its own: `src/transport/`, 1434 lines and 26 tests, where
//! `cargo test <name>` printed "0 passed" and exited 0.
//!
//! Worse than missing them, pmat **graded** them: 79 of aprender's orphans
//! appear as scored keys in its baseline, and pepita's orphaned
//! `verification_specs.rs` is recorded AMinus / 97.27 / confidence 1.0.
//!
//! This module answers the question directly — walk the module graph from every
//! target root `cargo metadata` declares, and report the tracked files it never
//! arrives at.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use syn::buffer::{Cursor, TokenBuffer};

/// A tracked `.rs` file no compilation unit reaches.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Orphan {
    /// Path relative to the project root.
    pub path: String,
    /// Lines in the file — orphaned volume is the headline number.
    pub lines: usize,
    /// `#[test]` functions that therefore never run.
    pub tests: usize,
}

/// What the walk found, including what it could not do.
///
/// `unresolved` is not cosmetic. A `mod` whose file cannot be located means the
/// graph is incomplete, so an "orphan" may simply be something this walker
/// failed to follow. Reporting a count of orphans without it would be the same
/// defect this module exists to fix — a number with no denominator.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Tracked `.rs` files reached from some target root.
    pub reachable: usize,
    /// Tracked `.rs` files reached from nothing.
    pub orphans: Vec<Orphan>,
    /// Target roots enumerated from the manifest.
    pub roots: usize,
    /// `mod` declarations whose file could not be found on disk.
    pub unresolved: Vec<String>,
}

impl Report {
    #[must_use]
    pub fn orphan_lines(&self) -> usize {
        self.orphans.iter().map(|o| o.lines).sum()
    }

    #[must_use]
    pub fn orphan_tests(&self) -> usize {
        self.orphans.iter().map(|o| o.tests).sum()
    }

    /// A one-line verdict that always states the scope it was measured over.
    #[must_use]
    pub fn summary(&self) -> String {
        let scanned = self.reachable + self.orphans.len();
        let mut s = if self.orphans.is_empty() {
            format!(
                "all {scanned} tracked .rs file(s) are reachable from {} target root(s)",
                self.roots
            )
        } else {
            format!(
                "{} of {scanned} tracked .rs file(s) are reachable from {} target root(s); \
                 {} unreachable ({} lines, {} #[test] fns that never run)",
                self.reachable,
                self.roots,
                self.orphans.len(),
                self.orphan_lines(),
                self.orphan_tests()
            )
        };
        if !self.unresolved.is_empty() {
            s.push_str(&format!(
                " — {} `mod` declaration(s) could not be resolved, so this is a FLOOR, not a total",
                self.unresolved.len()
            ));
        }
        s
    }
}

enum Declared<'a> {
    /// `mod x;`
    File(&'a str),
    /// `mod x {` needs no file.
    Inline,
}

/// `mod x;` / `pub mod x;` / `pub(crate) mod x;`, or the inline `mod x {`.
fn module_declaration(line: &str) -> Option<Declared<'_>> {
    let after_vis = line
        .strip_prefix("pub(crate) ")
        .or_else(|| line.strip_prefix("pub(super) "))
        .or_else(|| line.strip_prefix("pub "))
        .unwrap_or(line);
    let Some(name) = after_vis.strip_prefix("mod ")?.strip_suffix(';') else {
        return Some(Declared::Inline);
    };
    let name = name.trim();
    let is_name = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    is_name.then_some(Declared::File(name))
}

/// The text between the first two quotes.
fn quoted(text: &str) -> Option<String> {
    text.split('"').nth(1).map(str::to_string)
}

/// The Rust files `src` includes as TEXT, with `include_str!` or `include_bytes!`.
///
/// The build needs such a file, so it is no orphan. Its own `mod` lines are only
/// text there and lead nowhere.
///
/// Read as tokens: a call in a comment or in a string is none, and a call may
/// span several lines or stand next to another one.
fn text_includes(src: &str) -> Vec<String> {
    let mut files = Vec::new();
    if src.contains("include_str!") || src.contains("include_bytes!") {
        if let Ok(tokens) = src.parse() {
            collect_text_includes(TokenBuffer::new2(tokens).begin(), &mut files);
        }
    }
    files.retain(|file| file.ends_with(".rs"));
    files
}

fn collect_text_includes(mut at: Cursor<'_>, files: &mut Vec<String>) {
    while let Some((_, next)) = at.token_tree() {
        if let Some((inside, ..)) = at.any_group() {
            collect_text_includes(inside, files);
        }
        let call = at
            .ident()
            .filter(|(name, _)| name == "include_str" || name == "include_bytes");
        let bang = call
            .and_then(|(_, rest)| rest.punct())
            .filter(|(sign, _)| sign.as_char() == '!');
        let path = bang.and_then(|(_, rest)| rest.any_group()?.0.literal());
        files.extend(path.and_then(|(file, _)| quoted(&file.to_string())));
        at = next;
    }
}

/// Module declarations in one file: `mod x;`, `#[path = "y.rs"] mod x;`,
/// `include!("z.rs")`.
///
/// Deliberately a scanner rather than a full parser. It must not follow a `mod`
/// that appears inside a string literal or a comment, because over-reporting
/// reachability is the dangerous direction: it would mark an orphan as live and
/// hide exactly what this module looks for.
fn declarations(src: &str) -> (Vec<String>, Vec<String>) {
    let mut mods = Vec::new();
    let mut paths = Vec::new();
    let mut pending_path: Option<String> = None;

    for raw in src.lines() {
        // Strip a trailing line comment BEFORE parsing. `pub mod agent; // …`
        // is extremely common, and matching on a bare `;` suffix silently
        // dropped every such declaration — which orphaned the whole subtree
        // beneath it and produced 2421 false positives on this repo alone.
        let line = raw.split("//").next().unwrap_or(raw).trim();
        if line.is_empty() {
            continue;
        }
        // `#[path = "…"]` applies to the NEXT mod declaration.
        if let Some(rest) = line.strip_prefix("#[path") {
            pending_path = quoted(rest).or(pending_path);
            continue;
        }
        if let Some(rest) = line.strip_prefix("include!") {
            paths.extend(quoted(rest));
            continue;
        }
        // Every `mod` spends the `#[path]` before it.
        match module_declaration(line).map(|module| (module, pending_path.take())) {
            Some((Declared::File(_), Some(path))) => paths.push(path),
            Some((Declared::File(name), None)) => mods.push(name.to_string()),
            Some((Declared::Inline, _)) | None => {}
        }
    }
    (mods, paths)
}

/// Where `mod name;` inside `owner` resolves to: `dir/name.rs` or
/// `dir/name/mod.rs`.
///
/// `is_root` is load-bearing. A CRATE ROOT — lib.rs, main.rs, and equally every
/// bin, test, example and bench entry point — resolves its modules from its own
/// directory, exactly like `mod.rs`. Only a non-root `foo.rs` owns a `foo/`
/// subdirectory. Treating `tests/all.rs` as a non-root looked for
/// `tests/all/modules/` instead of `tests/modules/`, failed, and orphaned all
/// 233 files under `tests/` in one go.
fn resolve_mod(owner: &Path, name: &str, is_root: bool) -> Option<PathBuf> {
    let dir = if is_root
        || owner.file_name().and_then(|s| s.to_str()) == Some("mod.rs")
        || owner.file_stem().and_then(|s| s.to_str()) == Some("lib")
        || owner.file_stem().and_then(|s| s.to_str()) == Some("main")
    {
        owner.parent()?.to_path_buf()
    } else {
        owner.parent()?.join(owner.file_stem()?)
    };
    [
        dir.join(format!("{name}.rs")),
        dir.join(name).join("mod.rs"),
    ]
    .into_iter()
    .find(|c| c.is_file())
}

fn count_tests(src: &str) -> usize {
    src.lines()
        .filter(|l| {
            let t = l.trim();
            t.starts_with("#[test]") || t.starts_with("#[tokio::test")
        })
        .count()
}

/// Walk every target root and report tracked files nothing reaches.
///
/// `roots` are the target source paths (lib.rs, main.rs, each bin/example/bench)
/// and `tracked` the repository's tracked `.rs` files, both supplied by the
/// caller so this stays pure and testable — no cargo invocation, no git.
/// One breadth-first walk from the target roots.
fn walk(project_root: &Path, roots: &[PathBuf]) -> (BTreeSet<PathBuf>, Vec<String>) {
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    let mut unresolved = Vec::new();
    // Kept apart from `seen`: a file that is also a module must still be walked.
    let mut texts: BTreeSet<PathBuf> = BTreeSet::new();
    let root_set: BTreeSet<PathBuf> = roots.iter().filter_map(|p| p.canonicalize().ok()).collect();
    let mut queue: VecDeque<PathBuf> = roots.iter().filter(|p| p.is_file()).cloned().collect();

    while let Some(file) = queue.pop_front() {
        let canonical = file.canonicalize().unwrap_or_else(|_| file.clone());
        if !seen.insert(canonical) {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(&file) else {
            continue;
        };
        let is_root = file
            .canonicalize()
            .map(|c| root_set.contains(&c))
            .unwrap_or(false);
        let (mods, paths) = declarations(&src);
        for name in &mods {
            match resolve_mod(&file, name, is_root) {
                Some(p) => queue.push_back(p),
                None => unresolved.push(format!(
                    "{}: mod {name};",
                    file.strip_prefix(project_root).unwrap_or(&file).display()
                )),
            }
        }
        let Some(folder) = file.parent() else {
            continue;
        };
        let included = paths.iter().map(|rel| folder.join(rel));
        queue.extend(included.filter(|p| p.is_file()));
        let included = text_includes(&src).into_iter();
        texts.extend(included.filter_map(|rel| folder.join(rel).canonicalize().ok()));
    }
    seen.extend(texts);
    (seen, unresolved)
}

#[must_use]
pub fn analyze(project_root: &Path, roots: &[PathBuf], tracked: &[PathBuf]) -> Report {
    let (seen, unresolved) = walk(project_root, roots);

    let mut orphans = Vec::new();
    let mut reachable = 0usize;
    for t in tracked {
        let abs = if t.is_absolute() {
            t.clone()
        } else {
            project_root.join(t)
        };
        let canonical = abs.canonicalize().unwrap_or_else(|_| abs.clone());
        if seen.contains(&canonical) {
            reachable += 1;
            continue;
        }
        let src = std::fs::read_to_string(&abs).unwrap_or_default();
        orphans.push(Orphan {
            path: t.display().to_string(),
            lines: src.lines().count(),
            tests: count_tests(&src),
        });
    }
    orphans.sort();

    Report {
        reachable,
        orphans,
        roots: roots.len(),
        unresolved,
    }
}

/// Target roots and tracked files for a cargo project, for CLI use.
///
/// Split from [`analyze`] so the walk itself stays pure: this is the only part
/// that shells out, and it is the part that cannot be unit-tested without a
/// real repository.
pub fn discover(project_root: &Path) -> std::io::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    use std::process::Command;

    let meta = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(project_root)
        .output()?;
    let failed = |command: &str, output: &std::process::Output| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr.trim();
        std::io::Error::other(format!(
            "`{command}` failed, so reachability could not be measured \
             (this is not a clean result): {reason}"
        ))
    };
    if !meta.status.success() {
        return Err(failed("cargo metadata", &meta));
    }
    let json: serde_json::Value = serde_json::from_slice(&meta.stdout).unwrap_or_default();
    let mut roots = Vec::new();
    if let Some(pkgs) = json.get("packages").and_then(|p| p.as_array()) {
        for p in pkgs {
            for t in p
                .get("targets")
                .and_then(|t| t.as_array())
                .into_iter()
                .flatten()
            {
                if let Some(src) = t.get("src_path").and_then(|s| s.as_str()) {
                    roots.push(PathBuf::from(src));
                }
            }
        }
    }

    let ls = Command::new("git")
        .args(["ls-files", "-z", "--", "*.rs"])
        .current_dir(project_root)
        .output()?;
    // Without a repository the list was empty: "all 0 tracked .rs file(s) are reachable".
    if !ls.status.success() {
        return Err(failed("git ls-files", &ls));
    }
    let tracked = String::from_utf8_lossy(&ls.stdout)
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();

    Ok((roots, tracked))
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_outside_a_repository_is_not_measured() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(discover(dir.path()).is_err(), "there is no Cargo.toml");
        let manifest =
            "[package]\nname = \"a\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n";
        write(dir.path(), "Cargo.toml", manifest);
        write(dir.path(), "src/lib.rs", "");
        // A file in the place of the repository: no parent directory can stand in for it.
        write(dir.path(), ".git", "gitdir: /nonexistent\n");
        let error = discover(dir.path()).expect_err("git cannot list the files");
        assert!(error.to_string().contains("git ls-files"), "{error}");
    }

    fn write(root: &Path, rel: &str, body: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }

    /// The shape that cost pmat 1434 lines and 26 tests: a directory on disk
    /// that no `mod` declaration reaches. `cargo test <name>` printed
    /// "0 passed" and exited 0 for three years.
    #[test]
    fn an_undeclared_module_is_reported_as_unreachable() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, "src/lib.rs", "pub mod live;\n");
        write(root, "src/live.rs", "pub fn f() {}\n");
        write(
            root,
            "src/orphan/mod.rs",
            "pub fn g() {}\n#[test]\nfn t1() {}\n#[test]\nfn t2() {}\n",
        );

        let report = analyze(
            root,
            &[root.join("src/lib.rs")],
            &[
                PathBuf::from("src/lib.rs"),
                PathBuf::from("src/live.rs"),
                PathBuf::from("src/orphan/mod.rs"),
            ],
        );

        assert_eq!(report.reachable, 2, "lib.rs and live.rs are reachable");
        assert_eq!(report.orphans.len(), 1, "{:?}", report.orphans);
        assert_eq!(report.orphans[0].path, "src/orphan/mod.rs");
        assert_eq!(
            report.orphans[0].tests, 2,
            "the tests in an unreachable file never run, and that is the number that matters"
        );
        assert!(
            report.summary().contains("never run"),
            "{}",
            report.summary()
        );
    }

    /// `#[path]` and `include!` are how this repo actually wires several
    /// modules, so a walker that only understands `mod x;` would report live
    /// files as orphans — the dangerous direction, since it manufactures work.
    #[test]
    fn path_attribute_and_include_are_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(
            root,
            "src/lib.rs",
            "#[path = \"elsewhere/thing.rs\"]\nmod thing;\ninclude!(\"inlined.rs\");\n",
        );
        write(root, "src/elsewhere/thing.rs", "pub fn a() {}\n");
        write(root, "src/inlined.rs", "pub fn b() {}\n");

        let report = analyze(
            root,
            &[root.join("src/lib.rs")],
            &[
                PathBuf::from("src/lib.rs"),
                PathBuf::from("src/elsewhere/thing.rs"),
                PathBuf::from("src/inlined.rs"),
            ],
        );
        assert!(
            report.orphans.is_empty(),
            "#[path] and include! targets are reachable: {:?}",
            report.orphans
        );
    }

    /// A `mod` inside a comment must not create reachability. Over-reporting
    /// reachability hides orphans, which is the failure this module exists to
    /// prevent — so it is the direction to be strict about.
    #[test]
    fn commented_out_mod_does_not_make_a_file_reachable() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, "src/lib.rs", "// mod ghost;\npub fn f() {}\n");
        write(root, "src/ghost.rs", "pub fn g() {}\n");

        let report = analyze(
            root,
            &[root.join("src/lib.rs")],
            &[PathBuf::from("src/lib.rs"), PathBuf::from("src/ghost.rs")],
        );
        assert_eq!(report.orphans.len(), 1, "{:?}", report.orphans);
        assert_eq!(report.orphans[0].path, "src/ghost.rs");
    }

    /// An unresolvable `mod` means the graph is incomplete, so the orphan count
    /// is a floor. Saying otherwise would repeat the defect this module fixes.
    #[test]
    fn an_unresolvable_mod_is_disclosed_and_downgrades_the_claim() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, "src/lib.rs", "mod missing;\n");

        let report = analyze(
            root,
            &[root.join("src/lib.rs")],
            &[PathBuf::from("src/lib.rs")],
        );
        assert_eq!(report.unresolved.len(), 1, "{:?}", report.unresolved);
        assert!(report.unresolved[0].contains("mod missing"));
    }

    #[test]
    fn a_fully_wired_tree_reports_clean_and_says_what_it_scanned() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, "src/lib.rs", "pub mod a;\n");
        write(root, "src/a.rs", "pub fn f() {}\n");

        let report = analyze(
            root,
            &[root.join("src/lib.rs")],
            &[PathBuf::from("src/lib.rs"), PathBuf::from("src/a.rs")],
        );
        assert!(report.orphans.is_empty());
        assert!(
            report.summary().contains("all 2 tracked"),
            "{}",
            report.summary()
        );
    }

    /// A `cfg` in front of a declaration does not cut the edge.
    #[test]
    fn a_module_behind_a_cfg_is_reachable() {
        let tmp = tempfile::tempdir().expect("a folder");
        let root = tmp.path();
        let lib = "#[cfg(all(test, feature = \"x\"))]\n#[path = \"other.rs\"]\nmod tests;\n";
        write(root, "src/lib.rs", lib);
        write(root, "src/other.rs", "#[test]\nfn a() {}\n");
        let tracked = [PathBuf::from("src/lib.rs"), PathBuf::from("src/other.rs")];
        let report = analyze(root, &[root.join("src/lib.rs")], &tracked);
        assert_eq!((report.reachable, report.orphans), (2, vec![]));
    }

    /// The demo page shows three Rust files as text. They were listed as
    /// orphans, and deleting them broke the build.
    #[test]
    fn a_file_included_as_text_is_no_orphan_but_its_modules_are() {
        let tmp = tempfile::tempdir().expect("a folder");
        let root = tmp.path();
        write(
            root,
            "src/lib.rs",
            "pub const PAGE: &str = concat!(\n    include_str!(\"page.rs\"),\n);\n\
             pub const RAW: &[u8] = include_bytes!(\"raw.rs\");\nmod both;\n\
             pub const BOTH: &str = include_str!(\"both.rs\"); // include_str!(\"gone.rs\")\n",
        );
        write(root, "src/page.rs", "mod only_text;\n");
        write(root, "src/raw.rs", "");
        write(root, "src/both.rs", "mod child;\n");
        write(root, "src/both/child.rs", "");
        write(root, "src/only_text.rs", "");
        write(root, "src/gone.rs", "");

        let tracked = [
            "lib",
            "page",
            "raw",
            "both",
            "both/child",
            "only_text",
            "gone",
        ];
        let report = analyze(
            root,
            &[root.join("src/lib.rs")],
            &tracked.map(|name| PathBuf::from(format!("src/{name}.rs"))),
        );
        let orphans: Vec<_> = report.orphans.iter().map(|o| o.path.clone()).collect();
        assert_eq!(orphans, ["src/gone.rs", "src/only_text.rs"], "{report:?}");
    }

    #[test]
    fn text_includes_are_read_as_code() {
        for (src, files) in [
            (
                r#"[include_str!("a.rs"), include_str!("b.rs")]"#,
                &["a.rs", "b.rs"][..],
            ),
            ("include_str!(\n    \"a.rs\",\n)", &["a.rs"]),
            (
                r##"include_bytes!(r"a.rs"); include_str!("page.html")"##,
                &["a.rs"],
            ),
            (r#"/* include_str!("a.rs") */ // include_str!("b.rs")"#, &[]),
            (r##"r#"include_str!("a.rs")"#"##, &[]),
            (
                r#"my_include_str!("a.rs"); include_str("b.rs"); include_str!(env!("X"))"#,
                &[],
            ),
            (r#"(include_str, ("a.rs", 1)) // include_str!"#, &[]),
            (r#"include_str!("a.rs"#, &[]),
        ] {
            assert_eq!(text_includes(src), files, "{src}");
        }
    }
}
