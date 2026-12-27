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

use crate::services::reachability_edges::{self as edges, Edge, Target};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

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
    /// Tracked `.rs` files reached from some target root by an edge that
    /// COMPILES — i.e. not through the quarantine feature.
    pub reachable: usize,
    /// Tracked `.rs` files reached from nothing.
    pub orphans: Vec<Orphan>,
    /// Tracked `.rs` files reached ONLY through a [`QUARANTINE_FEATURE`] edge.
    ///
    /// Not orphans — something declares them — and not reachable either, because
    /// the declaration is behind a feature that is in no bundle and does not
    /// compile. Counting them as reachable is what hid them: 47 modules whose
    /// tests exist, are tracked, are counted by every file-based metric, and run
    /// in no build. See #1023.
    pub quarantined: Vec<Orphan>,
    /// Tracked `.rs` files that no build compiles and a compiled file reads, with `include_str!` or
    /// by a path in a string, such as the input of a test. They are used, so they are no orphans, and
    /// their code never runs, so they are not reachable.
    pub read_as_text: Vec<Orphan>,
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

    /// `#[test]` functions inside quarantined modules — declared, tracked, and
    /// executed by no build.
    #[must_use]
    pub fn quarantined_tests(&self) -> usize {
        self.quarantined.iter().map(|o| o.tests).sum()
    }

    /// Lines inside quarantined modules.
    #[must_use]
    pub fn quarantined_lines(&self) -> usize {
        self.quarantined.iter().map(|o| o.lines).sum()
    }

    /// A one-line verdict that always states the scope it was measured over.
    ///
    /// Quarantined files are reported SEPARATELY from orphans and never folded
    /// into `reachable`. They are a third state, and collapsing them into either
    /// of the other two loses the distinction that matters: an orphan is
    /// declared by nothing, a quarantined module is declared by something that
    /// does not compile, and both run exactly as often.
    #[must_use]
    pub fn summary(&self) -> String {
        let not_compiled = self.orphans.len() + self.quarantined.len() + self.read_as_text.len();
        let scanned = self.reachable + not_compiled;
        let mut s = if not_compiled == 0 {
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
        if !self.read_as_text.is_empty() {
            s.push_str(&format!("; {} read as text only", self.read_as_text.len()));
        }
        if !self.quarantined.is_empty() {
            s.push_str(&format!(
                "; {} quarantined behind `pmat_broken_tests` ({} lines, {} #[test] fns that \
                 no build compiles) — declared, so not orphans, but they run exactly as often",
                self.quarantined.len(),
                self.quarantined_lines(),
                self.quarantined_tests()
            ));
        }
        if !self.unresolved.is_empty() {
            s.push_str(&format!(
                " — {} `mod` declaration(s) could not be resolved, so this is a FLOOR, not a total",
                self.unresolved.len()
            ));
        }
        s
    }
}

/// The feature that marks a deliberately non-compiling quarantine (#1023).
///
/// `pmat_broken_tests` is set by no build, so a `mod` behind it is compiled out of every
/// build anybody runs. The declaration still exists, which is the problem: a
/// file reached only through one of these edges looked REACHABLE to this walker
/// while its tests ran in no build at all — the same "looks measured and is not"
/// shape this module was written to expose, one level down.
pub(crate) const QUARANTINE_FEATURE: &str = "pmat_broken_tests";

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
///
/// `follow_quarantined` selects which graph is walked. Running it twice — once
/// refusing quarantined edges, once accepting them — is what separates the three
/// states, and it is done this way rather than by threading a flag through the
/// queue because a file can be reached by BOTH a live and a quarantined edge.
/// Only the set difference answers "reached ONLY through the quarantine"; a
/// per-edge flag would answer "the last edge that reached it", which is
/// whichever the queue happened to pop first.
fn walk(
    project_root: &Path,
    sources: &mut Sources,
    roots: &[PathBuf],
    follow_quarantined: bool,
) -> Walk {
    let mut walk = Walk {
        queue: roots.iter().filter(|p| p.is_file()).cloned().collect(),
        owns_folder: roots.iter().filter_map(|p| p.canonicalize().ok()).collect(),
        ..Walk::default()
    };
    while let Some(file) = walk.queue.pop_front() {
        let canonical = file.canonicalize().unwrap_or_else(|_| file.clone());
        if !walk.seen.insert(canonical.clone()) {
            continue;
        }
        let source = sources
            .entry(canonical)
            .or_insert_with(|| Source::read(project_root, &file));
        walk.named.extend(source.names.iter().cloned());
        let edges = source.edges.iter();
        for edge in edges.filter(|e| follow_quarantined || !e.quarantined) {
            walk.follow(edge, &file, project_root);
        }
    }
    walk
}

/// Every file read so far: two walks read each file once.
type Sources = BTreeMap<PathBuf, Source>;

/// What one file refers to.
struct Source {
    edges: Vec<Edge>,
    /// The `.rs` files whose path stands in a string of it.
    names: Vec<PathBuf>,
}

impl Source {
    fn read(project_root: &Path, file: &Path) -> Self {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let paths = edges::paths_in_literals(&text).into_iter();
        Self {
            edges: edges::of(&text),
            names: paths
                .filter_map(|p| project_root.join(p).canonicalize().ok())
                .collect(),
        }
    }
}

#[derive(Default)]
struct Walk {
    queue: VecDeque<PathBuf>,
    /// The files whose modules lie beside them: the roots, and what `#[path]` loads.
    owns_folder: BTreeSet<PathBuf>,
    /// Compiled files.
    seen: BTreeSet<PathBuf>,
    /// Files that a compiled file includes as text.
    texts: BTreeSet<PathBuf>,
    /// Files whose path stands in a string of a compiled file.
    named: BTreeSet<PathBuf>,
    unresolved: Vec<String>,
}

impl Walk {
    fn follow(&mut self, edge: &Edge, file: &Path, project_root: &Path) {
        let canonical = |p: PathBuf| p.canonicalize().unwrap_or(p);
        let is_owner = self.owns_folder.contains(&canonical(file.to_path_buf()));
        match (edge.resolve(file, is_owner).map(canonical), &edge.target) {
            (Some(found), Target::Text(_)) => {
                self.texts.insert(found);
            }
            (Some(found), target) => {
                if matches!(target, Target::ModuleAt(_)) {
                    self.owns_folder.insert(found.clone());
                }
                self.queue.push_back(found);
            }
            (None, _) => self.unresolved.extend(edge.missing_module().map(|name| {
                let file = file.strip_prefix(project_root).unwrap_or(file);
                format!("{}: mod {name};", file.display())
            })),
        }
    }

    /// Does a compiled file read this one as text? A path in a string can also be a mere mention,
    /// so it counts only in a folder without compiled files: test data, not source.
    fn reads(&self, file: &Path) -> bool {
        let is_data = || !self.seen.iter().any(|f| f.parent() == file.parent());
        self.texts.contains(file) || (self.named.contains(file) && is_data())
    }
}

#[must_use]
pub fn analyze(project_root: &Path, roots: &[PathBuf], tracked: &[PathBuf]) -> Report {
    // Live graph: what rustc actually compiles. Quarantined graph: that plus the
    // edges behind `pmat_broken_tests`. `unresolved` comes from the FULL walk so an
    // unfollowable quarantined `mod` still degrades the answer to a floor rather
    // than disappearing.
    let mut sources = Sources::new();
    let live = walk(project_root, &mut sources, roots, false);
    let all = walk(project_root, &mut sources, roots, true);

    let mut orphans = Vec::new();
    let mut quarantined = Vec::new();
    let mut read_as_text = Vec::new();
    let mut reachable = 0usize;
    for t in tracked {
        let abs = if t.is_absolute() {
            t.clone()
        } else {
            project_root.join(t)
        };
        let canonical = abs.canonicalize().unwrap_or_else(|_| abs.clone());
        if live.seen.contains(&canonical) {
            reachable += 1;
            continue;
        }
        let src = std::fs::read_to_string(&abs).unwrap_or_default();
        let entry = Orphan {
            path: t.display().to_string(),
            lines: src.lines().count(),
            tests: count_tests(&src),
        };
        if all.seen.contains(&canonical) {
            quarantined.push(entry);
        } else if live.reads(&canonical) {
            read_as_text.push(entry);
        } else {
            orphans.push(entry);
        }
    }
    orphans.sort();
    quarantined.sort();
    read_as_text.sort();

    Report {
        reachable,
        orphans,
        quarantined,
        read_as_text,
        roots: roots.len(),
        unresolved: all.unresolved,
    }
}

/// Target roots and tracked files for a cargo project, for CLI use.
///
/// Split from [`analyze`] so the walk itself stays pure: this is the only part
/// that shells out, and it is the part that cannot be unit-tested without a
/// real repository.
pub fn discover(project_root: &Path) -> std::io::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    use std::process::Command;

    let ls = Command::new("git")
        .args(["ls-files", "-z", "--", "*.rs", "*Cargo.toml"])
        .current_dir(project_root)
        .output()?;
    // Without a repository the list was empty: "all 0 tracked .rs file(s) are reachable".
    if !ls.status.success() {
        return Err(failed("git ls-files", &ls));
    }
    let listed = String::from_utf8_lossy(&ls.stdout);
    let (tracked, manifests): (Vec<PathBuf>, Vec<PathBuf>) = listed
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .partition(|p| p.extension().is_some_and(|e| e == "rs"));

    let mut packages = cargo_metadata(project_root)?;
    // A package that is no member of the workspace, such as `fuzz/`, has targets of its own.
    for manifest in manifests {
        let manifest = project_root.join(manifest);
        let manifest = manifest.canonicalize().unwrap_or(manifest);
        let folder = manifest.parent().unwrap_or(project_root);
        if manifest.is_file() && !packages.manifests.contains(&manifest) {
            // One that cargo cannot read is built by nobody, so its files stay on the list.
            let nested = cargo_metadata(folder).unwrap_or_default();
            packages.manifests.extend(nested.manifests);
            packages.roots.extend(nested.roots);
        }
    }
    Ok((packages.roots, tracked))
}

/// The manifests and the target roots of the packages of a workspace.
#[derive(Default)]
struct Packages {
    manifests: BTreeSet<PathBuf>,
    roots: Vec<PathBuf>,
}

fn cargo_metadata(folder: &Path) -> std::io::Result<Packages> {
    let output = std::process::Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(folder)
        .output()?;
    if !output.status.success() {
        return Err(failed("cargo metadata", &output));
    }
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let path = |value: &serde_json::Value| value.as_str().map(PathBuf::from);
    let mut packages = Packages::default();
    for package in json["packages"].as_array().into_iter().flatten() {
        packages.manifests.extend(path(&package["manifest_path"]));
        let targets = package["targets"].as_array().into_iter().flatten();
        packages
            .roots
            .extend(targets.filter_map(|t| path(&t["src_path"])));
    }
    Ok(packages)
}

fn failed(command: &str, output: &std::process::Output) -> std::io::Error {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let reason = stderr.trim();
    std::io::Error::other(format!(
        "`{command}` failed, so reachability could not be measured \
         (this is not a clean result): {reason}"
    ))
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    /// The quarantine attribute, ASSEMBLED rather than written out.
    ///
    /// `broken_tests_quarantine_tests.rs` censuses the tree by looking for a
    /// line that starts with `#[` and names the marker, and caps the count at a
    /// ceiling that may only fall. A fixture written as a literal
    /// `"#[cfg(all(test, pmat_broken_tests))]\n"` inside a raw-string block is
    /// indistinguishable from a real declaration at that level — it added two
    /// phantom sites and pushed the census over its ceiling. Building the string
    /// from this const keeps the fixtures honest without weakening the census
    /// with a path exclusion, which is the #923 mistake.
    const Q_ATTR: &str = "#[cfg(all(test, pmat_broken_tests))]";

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

    /// #1023: a module declared ONLY behind `pmat_broken_tests` is a third state.
    ///
    /// It is not an orphan — something declares it, so a search for "who
    /// references this file" finds an answer — and it is not reachable, because
    /// the feature is in no bundle and rustc never follows the edge. Before this
    /// distinction existed the walker counted it as REACHABLE, which is how 82
    /// files and 2,021 `#[test]` functions in this repository read as measured
    /// while running in no build at all.
    #[test]
    fn a_module_declared_only_behind_broken_tests_is_quarantined_not_reachable() {
        let tmp = tempfile::tempdir().expect("tempdir for the reachability fixture");
        let root = tmp.path();
        write(
            root,
            "src/lib.rs",
            &format!("pub mod live;\n{Q_ATTR}\n#[path = \"quarantined.rs\"]\nmod quarantined;\n"),
        );
        write(root, "src/live.rs", "pub fn f() {}\n");
        write(
            root,
            "src/quarantined.rs",
            "pub fn g() {}\n#[test]\nfn t1() {}\n#[test]\nfn t2() {}\n",
        );

        let report = analyze(
            root,
            &[root.join("src/lib.rs")],
            &[
                PathBuf::from("src/lib.rs"),
                PathBuf::from("src/live.rs"),
                PathBuf::from("src/quarantined.rs"),
            ],
        );

        assert!(
            report.orphans.is_empty(),
            "a declared module is not an orphan: {:?}",
            report.orphans
        );
        assert_eq!(
            report.quarantined.len(),
            1,
            "expected exactly the quarantined file, got {:?}",
            report.quarantined
        );
        assert_eq!(report.quarantined[0].path, "src/quarantined.rs");
        assert_eq!(
            report.quarantined_tests(),
            2,
            "the two #[test] fns behind the quarantine must be counted"
        );
        assert_eq!(
            report.reachable, 2,
            "the quarantined file must NOT be counted as reachable — that is the defect"
        );
        assert!(
            report
                .summary()
                .contains("quarantined behind `pmat_broken_tests`"),
            "the summary must name the third state: {}",
            report.summary()
        );
    }

    /// The control for the test above. Change ONLY the cfg, and the same file
    /// must come back reachable.
    ///
    /// Without this, a bug that marked every `#[path]` edge quarantined would
    /// satisfy the assertions above and look like a working feature.
    #[test]
    fn the_same_module_declared_without_the_feature_is_plain_reachable() {
        let tmp = tempfile::tempdir().expect("tempdir for the reachability fixture");
        let root = tmp.path();
        write(
            root,
            "src/lib.rs",
            "pub mod live;\n\
             #[cfg(test)]\n\
             #[path = \"quarantined.rs\"]\n\
             mod quarantined;\n",
        );
        write(root, "src/live.rs", "pub fn f() {}\n");
        write(
            root,
            "src/quarantined.rs",
            "pub fn g() {}\n#[test]\nfn t1() {}\n",
        );

        let report = analyze(
            root,
            &[root.join("src/lib.rs")],
            &[
                PathBuf::from("src/lib.rs"),
                PathBuf::from("src/live.rs"),
                PathBuf::from("src/quarantined.rs"),
            ],
        );
        assert!(
            report.quarantined.is_empty(),
            "only `pmat_broken_tests` marks a quarantine, not any cfg: {:?}",
            report.quarantined
        );
        assert_eq!(report.reachable, 3);
    }

    /// A file reached by BOTH a live and a quarantined edge is REACHABLE.
    ///
    /// This is why the implementation walks twice and takes a set difference
    /// rather than tagging each visited file with the flag of the edge that
    /// reached it: which edge arrives first is queue order, so a per-edge tag
    /// would report this file quarantined about half the time.
    #[test]
    fn a_file_reached_by_both_a_live_and_a_quarantined_edge_is_reachable() {
        let tmp = tempfile::tempdir().expect("tempdir for the reachability fixture");
        let root = tmp.path();
        write(
            root,
            "src/lib.rs",
            &format!("pub mod a;\n{Q_ATTR}\n#[path = \"shared.rs\"]\nmod shared_q;\n"),
        );
        write(
            root,
            "src/a.rs",
            "#[path = \"shared.rs\"]\nmod shared_live;\n",
        );
        write(root, "src/shared.rs", "pub fn g() {}\n");

        let report = analyze(
            root,
            &[root.join("src/lib.rs")],
            &[
                PathBuf::from("src/lib.rs"),
                PathBuf::from("src/a.rs"),
                PathBuf::from("src/shared.rs"),
            ],
        );
        assert!(
            report.quarantined.is_empty(),
            "a file with any live edge is reachable: {:?}",
            report.quarantined
        );
        assert_eq!(report.reachable, 3);
    }

    /// Data of a test is no orphan, and it is not reachable either. A path in a message says
    /// nothing about a file that lies between source files.
    #[test]
    fn a_file_that_code_reads_as_text_is_no_orphan() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        write(
            root,
            "src/lib.rs",
            "const A: &str = include_str!(\"../data/included.rs\");\n\
             fn f() { open(\"data/opened.rs\"); print(\"see src/orphan.rs\", \"src/orphan.rs\"); }\n\
             const FIXTURE: &str = \"\nmod orphan;\n\";\n",
        );
        let data = [
            "data/included.rs",
            "data/opened.rs",
            "data/unused.rs",
            "src/orphan.rs",
        ];
        data.iter().for_each(|file| write(root, file, ""));

        let tracked: Vec<PathBuf> = data
            .iter()
            .chain(&["src/lib.rs"])
            .map(PathBuf::from)
            .collect();
        let report = analyze(root, &[root.join("src/lib.rs")], &tracked);
        let paths = |files: &[Orphan]| files.iter().map(|o| o.path.clone()).collect::<Vec<_>>();
        assert_eq!(paths(&report.read_as_text), data[..2]);
        assert_eq!(paths(&report.orphans), data[2..]);
        assert_eq!(report.reachable, 1);
        assert!(report.unresolved.is_empty(), "{:?}", report.unresolved);
        let summary = report.summary();
        assert!(summary.starts_with("1 of 5 tracked"), "{summary}");
        assert!(summary.contains("2 read as text only"), "{summary}");
    }

    /// `fuzz/` and the like are workspaces of their own. Cargo names no target of theirs when it
    /// is asked in the main folder.
    #[test]
    fn the_targets_of_a_nested_package_are_roots() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let manifest = |name: &str| {
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[workspace]\n")
        };
        write(root, "Cargo.toml", &manifest("a"));
        write(root, "src/lib.rs", "");
        write(root, "fuzz/Cargo.toml", &manifest("b"));
        write(root, "fuzz/src/main.rs", "mod x;\nfn main() {}\n");
        write(root, "fuzz/src/x.rs", "");
        // Cargo cannot read this one, so nobody builds it.
        write(root, "broken/Cargo.toml", "[package]\n");
        write(root, "broken/src/lib.rs", "");
        for arguments in [["init", "-q"], ["add", "."]] {
            let git = std::process::Command::new("git")
                .args(arguments)
                .current_dir(root)
                .status();
            assert!(git.expect("git runs").success());
        }

        let (roots, tracked) = discover(root).expect("the main package can be read");
        let report = analyze(root, &roots, &tracked);
        assert_eq!(report.reachable, 3, "{:?}", report.orphans);
        assert_eq!(report.orphans.len(), 1);
        assert_eq!(report.orphans[0].path, "broken/src/lib.rs");
    }
}
