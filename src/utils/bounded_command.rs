#![cfg_attr(coverage_nightly, coverage(off))]
//! Run a command with a time limit, and end everything it started.
//!
//! Both pipes are read while the command runs: a pipe holds 64 KB on Linux, and
//! a command that fills it waits for a reader before it can end.

use std::io::{self, Read};
use std::process::{Child, ChildStdout, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// How long to wait for the rest of the output once the command has ended. Something
/// it left running can keep a pipe open, and no caller may hang on that.
pub(crate) const DRAIN_GRACE: Duration = Duration::from_secs(2);

pub(crate) enum Outcome {
    Done(Output),
    /// Still running at the limit, so it was killed with everything it started.
    TimedOut,
    /// It ended, but something it started keeps this pipe open: the output is
    /// incomplete, and nothing was killed (see [`run`]).
    PipeHeld(&'static str),
}

/// Run `cmd` for `limit` at most, in a process group of its own. From there it cannot
/// read the terminal, so stdin is `/dev/null`, and Ctrl-C reaches pmat but not `cmd`,
/// which then ends at its next write or at the limit.
///
/// The group is only killed while the command has not been waited for. Afterwards
/// its id is free, and the signal could hit a stranger.
pub(crate) fn run(cmd: &mut Command, limit: Duration) -> io::Result<Outcome> {
    Ok(run_reading(cmd, limit, |out| (read_all(out), ()))?.0)
}

fn read_all(mut pipe: impl Read) -> Vec<u8> {
    let mut text = Vec::new();
    let _ = pipe.read_to_end(&mut text);
    text
}

/// [`run`] for callers that look at the output while the command runs. `read` gets
/// stdout and returns all of it, with what it learned; that is `None` unless the
/// outcome is `Done`.
pub(crate) fn run_reading<T: Send + 'static>(
    cmd: &mut Command,
    limit: Duration,
    read: impl FnOnce(ChildStdout) -> (Vec<u8>, T) + Send + 'static,
) -> io::Result<(Outcome, Option<T>)> {
    lead_new_process_group(cmd);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = read_on_thread(child.stdout.take(), read);
    let stderr = read_on_thread(child.stderr.take(), read_all);

    let started = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(None) if started.elapsed() < limit => std::thread::sleep(POLL_INTERVAL),
            ended => break ended,
        }
    };
    let Ok(Some(status)) = ended else {
        kill_process_tree(&mut child);
        let _ = child.wait();
        let _ = stdout.recv_timeout(DRAIN_GRACE);
        let _ = stderr.recv_timeout(DRAIN_GRACE);
        return ended.map(|_| (Outcome::TimedOut, None));
    };
    let Ok((stdout, learned)) = stdout.recv_timeout(DRAIN_GRACE) else {
        return Ok((Outcome::PipeHeld("stdout"), None));
    };
    let Ok(stderr) = stderr.recv_timeout(DRAIN_GRACE) else {
        return Ok((Outcome::PipeHeld("stderr"), None));
    };
    let output = Output {
        status,
        stdout,
        stderr,
    };
    Ok((Outcome::Done(output), Some(learned)))
}

/// [`run`] for callers that only care whether the limit was enough: `None` if not.
pub(crate) fn run_with_timeout(cmd: &mut Command, limit: Duration) -> io::Result<Option<Output>> {
    run(cmd, limit)?.output()
}

impl Outcome {
    /// `None` when the limit was not enough.
    pub(crate) fn output(self) -> io::Result<Option<Output>> {
        match self {
            Self::Done(output) => Ok(Some(output)),
            Self::TimedOut => Ok(None),
            Self::PipeHeld(pipe) => Err(io::Error::other(format!(
                "the command ended, but something it started keeps {pipe} open"
            ))),
        }
    }
}

/// A channel can be waited for with a limit, a thread cannot.
fn read_on_thread<R: Read + Send + 'static, T: Send + 'static>(
    pipe: Option<R>,
    read: impl FnOnce(R) -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || pipe.map(|pipe| tx.send(read(pipe))));
    rx
}

/// Everything the command starts belongs to this group, so one signal reaches it all.
#[cfg(unix)]
fn lead_new_process_group(cmd: &mut Command) {
    std::os::unix::process::CommandExt::process_group(cmd, 0);
}

#[cfg(not(unix))]
fn lead_new_process_group(_cmd: &mut Command) {}

/// `Child::kill` alone would stop `cargo` and leave its `rustc` running.
#[cfg(unix)]
fn kill_process_tree(child: &mut Child) {
    // No `as`: an id that did not fit would wrap into somebody else's group.
    let Ok(pid) = libc::pid_t::try_from(child.id()) else {
        let _ = child.kill();
        return;
    };
    // SAFETY: `kill` takes two integers and touches no memory. A negative id names the
    // group made for this child, which has not been waited for, so it is still its own.
    let _ = unsafe { libc::kill(-pid, libc::SIGKILL) };
}

/// Windows would need a job object, and a crate for it: only the command itself ends.
#[cfg(not(unix))]
fn kill_process_tree(child: &mut Child) {
    let _ = child.kill();
}

#[cfg(all(test, unix))]
#[path = "bounded_command_tests.rs"]
mod tests;
