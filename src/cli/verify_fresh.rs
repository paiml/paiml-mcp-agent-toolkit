//! Cargo results that belong to this checkout (#2767).
//!
//! In a shared target folder, cargo keeps a package of two checkouts in one place
//! and goes by file times: if the files here are older than the last build, it takes
//! the result of the other checkout. Its JSON output says which results it reused.

use serde_json::Value;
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

/// The compiled result that a line of cargo's output names. The run of a build script
/// is none: cargo does not say if it reused that. What we cannot read counts as reused.
fn result_in(line: &[u8]) -> Option<Built> {
    let v: Value = serde_json::from_slice(line).ok()?;
    let on_disk = v["package_id"].as_str()?.contains("path+file://");
    (on_disk && v["reason"] == "compiler-artifact").then_some(())?;
    let file = PathBuf::from(v["filenames"][0].as_str().unwrap_or_default());
    Some(Built {
        line: line_of(&file),
        file,
        source: v["target"]["src_path"].as_str().unwrap_or_default().into(),
        reused: v["fresh"].as_bool().unwrap_or(true),
        is_program: v["executable"].is_string(),
    })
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
    if let Some(mut out) = child.stdout.take().map(BufReader::new) {
        let mut building = true;
        while out.read_until(b'\n', &mut text)? > 0 {
            let line = &text[start..];
            built.extend(result_in(line).filter(|_| building));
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
    lines: Vec<String>,
}

impl<'a> OwnResults<'a> {
    pub(crate) fn of(project: &'a Path) -> Self {
        let text = std::fs::read_to_string(project.join(RECORD)).unwrap_or_default();
        let mut lines = text.lines().map(str::to_string);
        let is_ours = lines.next() == Some(checkout(project));
        let lines = lines.filter(|_| is_ours).collect();
        Self { project, lines }
    }

    /// For the next process. Without the file it builds once more than it has to.
    fn write(&mut self) {
        self.lines.retain(|l| {
            let file = l.split_once(' ').map(|(_, file)| Path::new(file));
            file.and_then(line_of).as_ref() == Some(l)
        });
        let text = checkout(self.project) + "\n" + &self.lines.join("\n");
        let _ = std::fs::create_dir_all(self.project.join(".pmat"));
        let _ = std::fs::write(self.project.join(RECORD), text);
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
