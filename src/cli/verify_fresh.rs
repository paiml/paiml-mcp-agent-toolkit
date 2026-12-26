//! Cargo results that belong to this checkout (#2767).
//!
//! In a shared target folder, cargo keeps a package of two checkouts in one place
//! and goes by file times: if the files here are older than the last build, it takes
//! the result of the other checkout. Its JSON output says which results it reused.

use crate::utils::pmat_cache_dir::{project_cache_key, user_cache_root};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

/// This checkout, and then the results that were built from it, one `time path` per line.
const RECORD: &str = ".pmat/verify-results";

/// A run of cargo with JSON output.
pub(crate) struct Run {
    pub(crate) ok: bool,
    pub(crate) output: String,
    built: Vec<Built>,
}

/// A result of a package on this disk, not of a dependency from a registry.
struct Built {
    file: PathBuf,
    /// The file as it was when cargo named it. Cargo still held the lock of the
    /// target folder then, so nobody else can have replaced it.
    line: Option<String>,
    /// What to touch to have it built again.
    source: PathBuf,
    reused: bool,
    is_program: bool,
}

/// What cargo's messages have said so far.
#[derive(Default)]
struct Said {
    /// The time of the first message. From then on this cargo holds the lock of the
    /// target folder, so what is newer was written by it and by nobody else.
    locked: Option<SystemTime>,
    /// For each package its build script, and whether this run compiled it.
    scripts: HashMap<String, (PathBuf, bool)>,
}

impl Said {
    /// The result that a line of cargo's output names. What we cannot read counts as reused.
    fn result_in(&mut self, line: &[u8]) -> Option<Built> {
        let v: Value = serde_json::from_slice(line).ok()?;
        let reason = v["reason"].as_str()?;
        let locked = *self.locked.get_or_insert_with(SystemTime::now);
        let package = v["package_id"].as_str()?;
        package.contains("path+file://").then_some(())?;
        if reason == "build-script-executed" {
            let (source, compiled) = self.scripts.get(package).cloned().unwrap_or_default();
            return Some(script_run(&v["out_dir"], source, compiled, locked));
        }
        (reason == "compiler-artifact").then_some(())?;
        let source = PathBuf::from(v["target"]["src_path"].as_str().unwrap_or_default());
        let reused = v["fresh"].as_bool().unwrap_or(true);
        if v["target"]["kind"][0] == "custom-build" {
            let script = self.scripts.entry(package.to_string());
            script.or_insert((source.clone(), true)).1 &= !reused;
        }
        let file = PathBuf::from(v["filenames"][0].as_str().unwrap_or_default());
        Some(Built {
            line: line_of(&file),
            file,
            source,
            reused,
            is_program: v["executable"].is_string(),
        })
    }
}

/// Cargo does not say whether it reused the run of a build script. It did not if it had just
/// compiled the script. Else the time of `root-output` tells: cargo writes that file last in
/// each run, next to `OUT_DIR` or in `run` (since 1.100).
fn script_run(out_dir: &Value, source: PathBuf, compiled: bool, locked: SystemTime) -> Built {
    let dir = Path::new(out_dir.as_str().unwrap_or_default()).parent();
    let dir = dir.unwrap_or(Path::new(""));
    let file = Some(dir.join("run/root-output")).filter(|f| f.exists());
    let file = file.unwrap_or_else(|| dir.join("root-output"));
    let time = file.metadata().and_then(|m| m.modified());
    Built {
        line: line_of(&file),
        file,
        source,
        reused: !compiled && !time.is_ok_and(|t| t >= locked),
        is_program: false,
    }
}

/// Runs cargo and looks at each result at the moment cargo names it.
pub(crate) fn cargo(cmd: &mut Command) -> Result<Run> {
    cmd.stdin(Stdio::null()).env("CARGO_TERM_COLOR", "never");
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let errors = child.stderr.take();
    // Read both at once: cargo stops when one of the pipes is full.
    let errors = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = errors.map(|mut e| e.read_to_end(&mut text));
        text
    });
    let (mut text, mut built, mut start) = (Vec::new(), Vec::new(), 0);
    let mut said = Said::default();
    if let Some(mut out) = child.stdout.take().map(BufReader::new) {
        let mut building = true;
        while out.read_until(b'\n', &mut text)? > 0 {
            let line = &text[start..];
            built.extend(said.result_in(line).filter(|_| building));
            // What follows comes from the tests, and they may run cargo themselves.
            building &= !line.starts_with(b"{\"reason\":\"build-finished\"");
            start = text.len();
        }
    }
    text.extend(errors.join().unwrap_or_default());
    Ok(Run {
        ok: child.wait()?.success(),
        output: super::verify::strip_ansi(&String::from_utf8_lossy(&text)),
        built,
    })
}

/// The line that the record holds for a file as it is now.
fn line_of(file: &Path) -> Option<String> {
    let time = file.metadata().ok()?.modified().ok()?;
    let nanos = time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{nanos} {}", file.display()))
}

/// The first line of the record: a copy of the file proves nothing elsewhere.
fn checkout(project: &Path) -> String {
    let path = project.canonicalize();
    path.map_or(String::new(), |p| format!("checkout {}", p.display()))
}

/// Give a file a new time, so that cargo builds it again. The owner of a file may
/// do that on Unix even if it is write-protected; Windows wants it open for writing.
fn touch(file: &Path) -> Result<()> {
    let open = File::options().append(true).open(file);
    let open = open.or_else(|_| File::open(file))?;
    open.set_modified(SystemTime::now())
}

/// What was built from this checkout, by this process and by earlier ones.
pub(crate) struct OwnResults<'a> {
    project: &'a Path,
    /// Where the record goes, best place first. Nothing can be written into a project
    /// that is mounted read-only, and there no file can get a new time either.
    records: [PathBuf; 2],
    lines: Vec<String>,
}

impl<'a> OwnResults<'a> {
    pub(crate) fn of(project: &'a Path) -> Self {
        Self::with_cache(project, &user_cache_root())
    }

    fn with_cache(project: &'a Path, cache: &Path) -> Self {
        let in_cache = cache.join("verify").join(project_cache_key(project));
        let records = [project.join(RECORD), in_cache];
        let ours = checkout(project);
        let lines_in = |record: &PathBuf| {
            let text = std::fs::read_to_string(record).unwrap_or_default();
            let is_ours = text.lines().next() == Some(ours.as_str());
            let lines = text.lines().skip(1).filter(|_| is_ours);
            lines.map(str::to_string).collect::<Vec<_>>()
        };
        let lines = records.iter().flat_map(lines_in).collect();
        Self {
            project,
            records,
            lines,
        }
    }

    /// For the next process. Without the file it builds once more than it has to.
    fn write(&mut self) {
        self.lines.retain(|l| {
            let file = l.split_once(' ').map(|(_, file)| Path::new(file));
            file.and_then(line_of).as_ref() == Some(l)
        });
        self.lines.sort_unstable();
        self.lines.dedup();
        let text = checkout(self.project) + "\n" + &self.lines.join("\n");
        let put = |record: &PathBuf| {
            let _ = record.parent().map(std::fs::create_dir_all);
            std::fs::write(record, &text).is_ok()
        };
        let _ = self.records.iter().any(put);
    }

    /// The results that somebody else built. Cargo starts a single test program right after
    /// the build. Of several, the later ones can be replaced while the earlier ones run.
    fn foreign<'b>(&self, built: &'b [Built]) -> Vec<&'b Built> {
        let several = built.iter().filter(|b| b.is_program).count() > 1;
        let is_foreign = |b: &&Built| {
            let is_ours = b.line.as_ref().is_some_and(|l| self.lines.contains(l));
            let was_replaced = several && b.is_program && line_of(&b.file) != b.line;
            (b.reused && !is_ours) || was_replaced
        };
        built.iter().filter(is_foreign).collect()
    }

    /// Run cargo until every result was built by a run like this one, in this checkout.
    /// A result of a plain `cargo build` is not known here and is built again once.
    pub(crate) fn judge(&mut self, mut run: impl FnMut() -> Result<Run>) -> (bool, String) {
        let mut source = String::new();
        for _ in 0..3 {
            let run = match run() {
                Ok(run) => run,
                Err(e) => return (false, format!("failed to run cargo: {e}")),
            };
            let new = run.built.iter().filter(|b| !b.reused);
            self.lines.extend(new.filter_map(|b| b.line.clone()));
            let foreign = self.foreign(&run.built);
            self.write();
            let Some(first) = foreign.first() else {
                return (run.ok, run.output);
            };
            source = first.source.display().to_string();
            foreign.iter().for_each(|b| drop(touch(&b.source)));
        }
        let help = "Set CARGO_TARGET_DIR to a new, empty folder.";
        let why = "The file cannot get a new time, or another checkout uses this target folder.";
        let what = format!("cargo kept using a result of {source} that was not built here");
        (
            false,
            format!("error: could not tell: {what}. {why} {help}"),
        )
    }
}

#[cfg(test)]
#[path = "verify_fresh_tests.rs"]
mod tests;
