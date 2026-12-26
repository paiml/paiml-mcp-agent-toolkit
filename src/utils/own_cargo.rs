//! Cargo results that belong to this checkout (#2767).
//!
//! In a shared target folder, cargo keeps a package of two checkouts in one place
//! and goes by file times: if the files here are older than the last build, it takes
//! the result of the other checkout. Its JSON output says which results it reused.

use crate::cli::verify::strip_ansi;
use crate::utils::bounded_command;
use crate::utils::pmat_cache_dir::{ensure_self_ignoring_dir, project_cache_key, user_cache_root};
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// This checkout, and then the results that were built from it, one `time path` per line.
const RECORD: &str = ".pmat/verify-results";

/// A run of cargo with JSON output.
pub(crate) struct Run {
    output: Output,
    /// Where cargo's messages end and the output of the tests starts.
    messages_end: usize,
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

/// Reads what cargo prints and looks at each result at the moment cargo names it.
/// Returns the text, the results, and where the messages about the build end: what
/// follows comes from the tests, and they may run cargo themselves.
fn read_messages(out: impl Read) -> (Vec<u8>, (Vec<Built>, usize)) {
    let (mut out, mut said) = (BufReader::new(out), Said::default());
    let (mut text, mut built, mut start, mut end) = (Vec::new(), Vec::new(), 0, None);
    while out.read_until(b'\n', &mut text).is_ok_and(|n| n > 0) {
        let line = &text[start..];
        if end.is_none() {
            built.extend(said.result_in(line));
            let is_last = line.starts_with(b"{\"reason\":\"build-finished\"");
            end = is_last.then_some(text.len());
        }
        start = text.len();
    }
    let end = end.unwrap_or(text.len());
    (text, (built, end))
}

/// Runs a cargo command that has JSON output.
fn run(cmd: &mut Command, limit: Option<Duration>) -> Result<Run> {
    cmd.env("CARGO_TERM_COLOR", "never");
    let (output, (built, messages_end)) = if let Some(limit) = limit {
        let (outcome, read) = bounded_command::run_reading(cmd, limit, read_messages)?;
        let done = outcome.output()?.zip(read);
        done.ok_or_else(|| Error::new(ErrorKind::TimedOut, "cargo did not finish in time"))?
    } else {
        cmd.stdin(Stdio::null());
        let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let errors = child.stderr.take();
        // Read both at once: cargo stops when one of the pipes is full.
        let errors = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = errors.map(|mut e| e.read_to_end(&mut text));
            text
        });
        let read = child.stdout.take().map(read_messages);
        let (stdout, read) = read.unwrap_or_default();
        let output = Output {
            stderr: errors.join().unwrap_or_default(),
            status: child.wait()?,
            stdout,
        };
        (output, read)
    };
    Ok(Run {
        output,
        messages_end,
        built,
    })
}

/// Runs cargo with JSON output, for [`OwnResults::judge`].
pub(crate) fn cargo(cmd: &mut Command) -> Result<Run> {
    run(cmd, None)
}

/// `cmd.output()` for a cargo command that builds something, without results of
/// another checkout. The output is the usual one, also without `--message-format`.
///
/// # Errors
/// When cargo cannot start, and when it could not be made to build here.
pub(crate) fn output(cmd: &Command) -> Result<Output> {
    own_output(cmd, None)
}

/// [`output`] with a limit for everything together. `None` when that was not enough.
pub(crate) fn output_within(cmd: &Command, limit: Duration) -> Result<Option<Output>> {
    match own_output(cmd, Some(limit)) {
        Err(e) if e.kind() == ErrorKind::TimedOut => Ok(None),
        output => output.map(Some),
    }
}

fn own_output(cmd: &Command, limit: Option<Duration>) -> Result<Output> {
    let args: Vec<_> = cmd.get_args().collect();
    let cut = args.iter().position(|a| *a == "--").unwrap_or(args.len());
    let (own_args, rest) = args.split_at(cut);
    let asked_for = |flag: &str| {
        let starts = |a: &&OsStr| a.to_string_lossy().starts_with(flag);
        own_args.iter().any(starts)
    };
    let wants_json = asked_for("--message-format");
    let json = (!wants_json).then_some(OsStr::new("--message-format=json-render-diagnostics"));
    let command = |more: Option<&OsStr>| {
        let mut copy = Command::new(cmd.get_program());
        copy.args(own_args).args(json).args(more).args(rest);
        in_same_place(copy, cmd)
    };
    let started = Instant::now();
    let left = || limit.map(|limit| limit.saturating_sub(started.elapsed()));
    let project = cmd.get_current_dir().unwrap_or(Path::new("."));
    let mut own = OwnResults::of(project);
    let mut settle = |mut cmd: Command| own.settle(|| run(&mut cmd, left()));
    // Tests of another checkout must not even run here, so build the own ones first.
    let is_test = own_args.first().is_some_and(|a| *a == "test") && !asked_for("--no-run");
    let mut run = settle(command(is_test.then_some(OsStr::new("--no-run"))))?;
    if is_test && run.output.status.success() {
        run = settle(command(None))?;
    }
    if !wants_json {
        drop_messages(&mut run);
    }
    Ok(run.output)
}

/// The folder and the environment of `original` for a new command.
fn in_same_place(mut copy: Command, original: &Command) -> Command {
    for (name, value) in original.get_envs() {
        match value {
            Some(value) => copy.env(name, value),
            None => copy.env_remove(name),
        };
    }
    original.get_current_dir().map(|dir| copy.current_dir(dir));
    copy
}

/// Takes cargo's messages out of an output whose caller did not ask for them.
fn drop_messages(run: &mut Run) {
    let messages = run.output.stdout.drain(..run.messages_end);
    let text = messages.collect::<Vec<_>>();
    let lines = text.split_inclusive(|b| *b == b'\n');
    let other = lines.filter(|l| !l.starts_with(b"{\"reason\":"));
    let kept = other.flatten().copied().collect::<Vec<_>>();
    run.output.stdout.splice(..0, kept);
}

/// [`output`] off the threads of the async runtime.
pub(crate) async fn output_async(cmd: Command) -> Result<Output> {
    let output = tokio::task::spawn_blocking(move || output(&cmd)).await;
    output.map_err(Error::other)?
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
            // Git must not show it as a new file of the project.
            let _ = record.parent().map(ensure_self_ignoring_dir);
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
    fn settle(&mut self, mut run: impl FnMut() -> Result<Run>) -> Result<Run> {
        let mut source = String::new();
        for _ in 0..3 {
            let run = run()?;
            let new = run.built.iter().filter(|b| !b.reused);
            self.lines.extend(new.filter_map(|b| b.line.clone()));
            let foreign = self.foreign(&run.built);
            self.write();
            let Some(first) = foreign.first() else {
                return Ok(run);
            };
            source = first.source.display().to_string();
            foreign.iter().for_each(|b| drop(touch(&b.source)));
        }
        let help = "Set CARGO_TARGET_DIR to a new, empty folder.";
        let why = "The file cannot get a new time, or another checkout uses this target folder.";
        let what = format!("cargo kept using a result of {source} that was not built here");
        Err(Error::other(format!(
            "could not tell: {what}. {why} {help}"
        )))
    }

    /// [`Self::settle`] as a verdict, with everything that cargo printed.
    pub(crate) fn judge(&mut self, run: impl FnMut() -> Result<Run>) -> (bool, String) {
        match self.settle(run) {
            Ok(Run { mut output, .. }) => {
                output.stdout.append(&mut output.stderr);
                let text = strip_ansi(&String::from_utf8_lossy(&output.stdout));
                (output.status.success(), text)
            }
            Err(e) => (false, format!("error: {e}")),
        }
    }
}

#[cfg(test)]
#[path = "own_cargo_tests.rs"]
mod tests;
