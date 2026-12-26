//! What a command changed, told apart from the user's own work (GH-2710).
//!
//! `pmat kaizen` undid a failed fix with `git checkout -- .` and committed with `git add -A`:
//! the first deleted every uncommitted change in the tree, the second committed it.
//! A [`Snapshot`] records the files as git objects before a command changes them, through an
//! index of its own: the user's index, branches and files stay as they are.

use crate::services::agent_context::function_index::GIT_DISCOVERY_ENV;
use anyhow::{bail, Context, Result};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

/// The files of a Rust project that cargo and its tools change.
pub(crate) const RUST_FILES: &[&str] = &["*.rs", "*.toml", "*.lock"];
/// Every file git does not ignore.
pub(crate) const ALL_FILES: &[&str] = &[];

/// Untracked files above this size are not recorded: git would store a copy of each.
const MAX_UNTRACKED: u64 = 10 * 1024 * 1024;

/// Which differences between two trees to list: all, new files only, all but new files.
const ANY: &str = "--diff-filter=ACDMT";
const NEW: &str = "--diff-filter=A";
const NOT_NEW: &str = "--diff-filter=a";

/// A path as git prints it: bytes, relative to the top of the working tree.
type GitPath = Vec<u8>;

/// The files of a working tree at one moment.
pub(crate) struct Snapshot {
    root: PathBuf,
    git_dir: PathBuf,
    files: &'static [&'static str],
    index: TempIndex,
    tree: String,
    /// The files the user has not committed as they are. `None` before the first commit.
    uncommitted: Option<BTreeSet<GitPath>>,
}

/// An index file of our own inside the git directory, removed when done.
struct TempIndex(PathBuf);

impl TempIndex {
    /// A copy of the index at `from`. A repository without an index yet starts empty.
    fn copy_of(from: &Path, git_dir: &Path) -> Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let copy = Self(git_dir.join(format!("pmat-{}-{n}.index", std::process::id())));
        if from.exists() {
            std::fs::copy(from, &copy.0).context("cannot copy the git index")?;
        }
        Ok(copy)
    }
}

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// `git` in the repository that holds `dir`. The git hook or alias that started pmat may name
/// another repository, or another index, in the environment.
pub(crate) fn git_command(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    for var in GIT_DISCOVERY_ENV {
        cmd.env_remove(var);
    }
    cmd.current_dir(dir);
    cmd
}

/// `git diff` for a text that pmat reads. `color.ui = always` and `diff.noprefix` change the
/// header lines: then no changed line was found, and a check of the changed lines passed.
pub(crate) const PLAIN_DIFF: [&str; 6] = [
    "diff",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

/// The files that git tracks below `dir`, relative to it; `None` if it cannot list them.
pub(crate) fn tracked_files(dir: &Path) -> Option<Vec<String>> {
    let listing = git_command(dir).args(["ls-files", "-z"]).output().ok()?;
    let files = String::from_utf8_lossy(&listing.stdout);
    let files = files.split_terminator('\0').map(ToString::to_string);
    listing.status.success().then(|| files.collect())
}

/// The changes in the working tree of `dir`, as `git status --porcelain` lists them: empty for a
/// clean tree, `None` when git cannot tell. New files count, too. `status.showUntrackedFiles = no`
/// in the user's settings hides them, and a tree with new files passed as clean.
pub(crate) fn uncommitted_changes(dir: &Path) -> Option<String> {
    let status = ["status", "--porcelain", "-unormal"];
    let output = git_command(dir).args(status).output().ok()?;
    let changes = String::from_utf8_lossy(&output.stdout).into_owned();
    output.status.success().then_some(changes)
}

/// Run git in `dir`, give it `input`, and return what it prints. A failure is an error.
fn git(dir: &Path, index: Option<&Path>, args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
    let mut cmd = git_command(dir);
    if let Some(index) = index {
        cmd.env("GIT_INDEX_FILE", index);
    }
    let mut child = cmd
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("cannot run git")?;
    let stdin = child.stdin.take();
    // In a thread: git may fill its output pipe before it has read all of the input.
    let output = std::thread::scope(|scope| {
        scope.spawn(move || stdin.map(|mut pipe| pipe.write_all(input)));
        child.wait_with_output()
    })
    .context("cannot run git")?;
    if !output.status.success() {
        // A hook that refuses a commit may give its reason on either stream.
        let said = [output.stderr, output.stdout].concat();
        let said = String::from_utf8_lossy(&said);
        bail!("git {} failed: {}", args.join(" "), said.trim());
    }
    Ok(output.stdout)
}

fn git_line(dir: &Path, index: Option<&Path>, args: &[&str]) -> Result<String> {
    let out = git(dir, index, args, b"")?;
    let line = String::from_utf8_lossy(&out);
    Ok(line.strip_suffix('\n').unwrap_or(&line).to_string())
}

/// The paths in a list that git printed with `-z`.
fn split(list: &[u8]) -> Vec<GitPath> {
    list.split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(<[u8]>::to_vec)
        .collect()
}

/// The reverse of [`split`].
fn join(paths: &[GitPath]) -> Vec<u8> {
    let mut list = Vec::new();
    for path in paths {
        list.extend(path);
        list.push(0);
    }
    list
}

/// The first paths, for a message.
fn names(paths: &[GitPath]) -> String {
    const SHOWN: usize = 10;
    let mut names: Vec<_> = paths
        .iter()
        .take(SHOWN)
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect();
    if paths.len() > SHOWN {
        names.push(format!("and {} more", paths.len() - SHOWN));
    }
    names.join(", ")
}

impl Snapshot {
    /// Record the repository around `dir`: [`RUST_FILES`] or [`ALL_FILES`].
    pub(crate) fn take(dir: &Path, files: &'static [&'static str]) -> Result<Self> {
        let root = PathBuf::from(git_line(dir, None, &["rev-parse", "--show-toplevel"])?);
        if git(dir, None, &["check-ignore", "-q", "--", "."], b"").is_ok() {
            bail!("git ignores {}", dir.display());
        }
        let git_dir = PathBuf::from(git_line(dir, None, &["rev-parse", "--absolute-git-dir"])?);
        let mut snapshot = Self {
            index: TempIndex::copy_of(&git_dir.join("index"), &git_dir)?,
            root,
            git_dir,
            files,
            tree: String::new(),
            uncommitted: None,
        };
        snapshot.tree = snapshot.record(&snapshot.index.0)?;
        let (_, too_big) = snapshot.untracked(&snapshot.index.0)?;
        if !too_big.is_empty() {
            eprintln!(
                "These untracked files are over 10 MB, so changes to them cannot be undone: {}",
                names(&too_big)
            );
        }
        if let Ok(head) = git_line(dir, None, &["rev-parse", "-q", "--verify", "HEAD"]) {
            let staged = [
                "diff-index",
                "--cached",
                "-z",
                "--name-only",
                "--no-renames",
                &head,
            ];
            let mut uncommitted = BTreeSet::from_iter(too_big);
            uncommitted.extend(split(&git(&snapshot.root, None, &staged, b"")?));
            uncommitted.extend(snapshot.diff(ANY, &head, &snapshot.tree)?);
            snapshot.uncommitted = Some(uncommitted);
        }
        Ok(snapshot)
    }

    fn list(&self, index: &Path, which: &[&str]) -> Result<Vec<GitPath>> {
        let args = [&["ls-files", "-z"], which, &["--"], self.files].concat();
        Ok(split(&git(&self.root, Some(index), &args, b"")?))
    }

    /// The files that are not in `index`: those to record, and those too big for it.
    fn untracked(&self, index: &Path) -> Result<(Vec<GitPath>, Vec<GitPath>)> {
        let small = |file: &GitPath| {
            let path = self.root.join(&*String::from_utf8_lossy(file));
            path.symlink_metadata()
                .map_or(true, |meta| meta.len() <= MAX_UNTRACKED)
        };
        let files = self.list(index, &["--others", "--exclude-standard"])?;
        Ok(files.into_iter().partition(small))
    }

    /// Bring `index` up to date with the files and return the tree they make.
    fn record(&self, index: &Path) -> Result<String> {
        let (new, _) = self.untracked(index)?;
        let files = [self.list(index, &["--cached"])?, new].concat();
        let update = [
            "update-index",
            "--add",
            "--remove",
            "--replace",
            "-z",
            "--stdin",
        ];
        git(&self.root, Some(index), &update, &join(&files))?;
        git_line(&self.root, Some(index), &["write-tree"])
    }

    /// The tree the files make now.
    fn now(&self) -> Result<String> {
        self.record(&TempIndex::copy_of(&self.index.0, &self.git_dir)?.0)
    }

    fn diff(&self, filter: &str, from: &str, to: &str) -> Result<Vec<GitPath>> {
        let args = [
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            filter,
            from,
            to,
        ];
        Ok(split(&git(&self.root, None, &args, b"")?))
    }

    /// Whether the user had uncommitted changes in `file`.
    pub(crate) fn had_changes(&self, file: &Path) -> bool {
        let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        let name = file
            .strip_prefix(&self.root)
            .unwrap_or(&file)
            .to_string_lossy();
        self.uncommitted
            .as_ref()
            .is_none_or(|files| files.contains(name.replace('\\', "/").as_bytes()))
    }

    /// Whether every file is as it was.
    pub(crate) fn is_unchanged(&self) -> Result<bool> {
        Ok(self.now()? == self.tree)
    }

    /// Give each file that was changed or deleted since then its old content back.
    /// New files stay, and git keeps the undone version for a while.
    pub(crate) fn undo(&self) -> Result<()> {
        let now = self.now()?;
        let changed = self.diff(NOT_NEW, &self.tree, &now)?;
        if !changed.is_empty() {
            let checkout = ["checkout-index", "-f", "-z", "--stdin"];
            git(&self.root, Some(&self.index.0), &checkout, &join(&changed))
                .context("cannot undo the changes")?;
            eprintln!(
                "Undid the changes to {}. To see them: git diff {:.12} {now:.12}",
                names(&changed),
                self.tree
            );
        }
        let new = self.diff(NEW, &self.tree, &now)?;
        if !new.is_empty() {
            eprintln!("Left these new files in place: {}", names(&new));
        }
        Ok(())
    }

    /// Commit what changed since then and return the commit. A file that already had
    /// uncommitted changes is left out: its changes are the user's to commit.
    pub(crate) fn commit(&self, message: &str) -> Result<Option<String>> {
        let Some(uncommitted) = &self.uncommitted else {
            bail!("the branch has no commit yet");
        };
        let now = self.now()?;
        let theirs = |file: &GitPath| uncommitted.contains(file);
        let changed = self.diff(ANY, &self.tree, &now)?;
        let (mixed, mut own): (Vec<_>, Vec<_>) = changed.into_iter().partition(theirs);
        if !mixed.is_empty() {
            eprintln!(
                "Not committed, because they had uncommitted changes before: {}",
                names(&mixed)
            );
        }
        // An agent may have committed its work itself.
        let pending = self.diff(ANY, "HEAD", &now)?;
        own.retain(|file| pending.contains(file));
        if own.is_empty() {
            return Ok(None);
        }

        // `git commit <path>` knows a new file only once it is in the index.
        let mut new = self.diff(NEW, &self.tree, &now)?;
        new.retain(|file| own.contains(file));
        let index = |how| {
            git(
                &self.root,
                None,
                &["update-index", how, "-z", "--stdin"],
                &join(&new),
            )
        };
        index("--add")?;
        // PMAT-900001: messages hold text pmat did not write; a closing keyword before #N
        // would close that issue once this commit reaches the default branch.
        let message = crate::services::closing_keywords::neutralise(message);
        let commit = [
            "--literal-pathspecs",
            "commit",
            "-q",
            "-m",
            &message,
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ];
        if let Err(refused) = git(&self.root, None, &commit, &join(&own)) {
            index("--force-remove")?;
            return Err(refused);
        }
        git_line(&self.root, None, &["rev-parse", "--short", "HEAD"]).map(Some)
    }
}

/// A repository whose settings change what `git diff` prints, with two commits: `src/lib.rs` is
/// `old`, then `new`.
#[cfg(test)]
pub(crate) fn repo_with_unusual_diffs(old: &str, new: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let git = |args: &[&str]| {
        let status = git_command(dir.path()).args(args).status().expect("git");
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q", "--template="]);
    for (name, value) in [
        ("user.name", "t"),
        ("user.email", "t@example.com"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", ".git/hooks"),
        ("color.ui", "always"),
        ("diff.noprefix", "true"),
    ] {
        git(&["config", name, value]);
    }
    std::fs::create_dir(dir.path().join("src")).expect("src");
    for text in [old, new] {
        std::fs::write(dir.path().join("src/lib.rs"), text).expect("lib.rs");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "x"]);
    }
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_is_a_change_whatever_the_settings_say() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dir = dir.path();
        // A file in the place of the repository: no parent directory can stand in for it.
        std::fs::write(dir.join(".git"), "gitdir: /nonexistent\n").expect(".git");
        assert_eq!(uncommitted_changes(dir), None);
        std::fs::remove_file(dir.join(".git")).expect(".git");

        let init = ["init", "-q", "--template="];
        let hide_new_files = ["config", "status.showUntrackedFiles", "no"];
        for args in [init, hide_new_files] {
            let git = git_command(dir).args(args).status().expect("git");
            assert!(git.success(), "git {args:?}");
        }
        assert_eq!(uncommitted_changes(dir).as_deref(), Some(""));
        std::fs::write(dir.join("new.txt"), "x").expect("new.txt");
        assert_eq!(uncommitted_changes(dir).as_deref(), Some("?? new.txt\n"));
    }

    #[test]
    fn git_works_in_the_named_folder_and_not_where_a_git_hook_points() {
        let git = git_command(Path::new("/"));
        assert_eq!(git.get_current_dir(), Some(Path::new("/")));
        for var in GIT_DISCOVERY_ENV {
            assert!(git.get_envs().any(|env| env == (var.as_ref(), None)));
        }
    }
}
