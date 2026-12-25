use super::*;

/// True while `pid` still names a *running* process.
///
/// `kill(pid, 0)` is the POSIX liveness probe: it runs the existence and
/// permission checks and delivers nothing. It answers "yes" for a zombie
/// though, and a killed grandchild whose parent died with it stays a zombie
/// until whatever inherits it reaps — prompt under a normal init, never
/// under a PID 1 that does not reap, which is the shape of a bare
/// container. On Linux the state field of `/proc/<pid>/stat` separates the
/// two, so the assertion below does not silently depend on the reaper.
fn process_is_running(pid: libc::pid_t) -> bool {
    // SAFETY: two integers in, one out, no pointer dereferenced — the same
    // argument as `kill_process_tree`, and signal 0 delivers nothing.
    if unsafe { libc::kill(pid, 0) } != 0 {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            // Field 2 is the executable name in parentheses and may itself
            // contain spaces and parentheses, so the state character is the
            // first token after the LAST ')'.
            if let Some((_, after_comm)) = stat.rsplit_once(')') {
                return after_comm.split_whitespace().next() != Some("Z");
            }
        }
    }
    true
}

/// The shape the deadline has to survive: a supervisor whose work outlives
/// its own death through a process it spawned. `sh` stands in for `cargo`
/// and the backgrounded `sleep` for the `rustc` / `clippy-driver` that
/// actually holds the memory.
///
/// This fails on the pre-fix code, and for the reason the fix names:
/// `child.kill()` signals `sh` alone, so the `sleep` is reparented and runs
/// its full 300 seconds, and the probe below still finds it alive.
#[test]
fn timeout_kills_the_grandchild_not_only_the_child() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pid_file = dir.path().join("grandchild.pid");
    let script = format!(
        "sleep 300 & printf '%s' \"$!\" > '{}'; wait",
        pid_file.display()
    );

    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(script);

    let started = Instant::now();
    let outcome = run_with_timeout(&mut cmd, Duration::from_secs(1)).expect("sh must spawn");
    let elapsed = started.elapsed();

    assert!(outcome.is_none(), "a 300s sleep must outrun a 1s deadline");

    let pid: libc::pid_t = std::fs::read_to_string(&pid_file)
        .expect("the shell must have recorded the grandchild pid")
        .trim()
        .parse()
        .expect("the recorded pid must parse");

    // Poll rather than probe once: SIGKILL is delivered asynchronously.
    let mut alive = true;
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if !process_is_running(pid) {
            alive = false;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    // Leave nothing behind whichever way the assertion goes: on the unfixed
    // code this `sleep` would otherwise sit in the test run for five more
    // minutes, which is exactly the defect and a poor way to observe it.
    if alive {
        // SAFETY: as above — integers only, and `pid` names a process this
        // test's own subtree created.
        let _ = unsafe { libc::kill(pid, libc::SIGKILL) };
    }

    assert!(
        !alive,
        "the grandchild ({pid}) outlived the deadline: the timeout killed the \
         supervisor and left the process that burns the memory running"
    );
    assert!(
        elapsed < Duration::from_secs(3),
        "the timeout path took {elapsed:?}; the pipe readers cannot have reached \
         EOF, so it spent the {DRAIN_GRACE:?} grace on each instead of returning"
    );
}

/// The process group is created for every spawn, not only the ones that
/// time out, so pin that an ordinary run still reports what it always did.
#[test]
fn a_command_that_finishes_still_returns_its_output_and_status() {
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg("printf out; printf err >&2; exit 3");

    let output = run_with_timeout(&mut cmd, Duration::from_secs(30))
        .expect("sh must spawn")
        .expect("30s is not a bound two printfs can outrun");

    assert_eq!(String::from_utf8_lossy(&output.stdout), "out");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "err");
    assert_eq!(output.status.code(), Some(3));
}

/// A child in a background process group that reads the terminal takes
/// SIGTTIN and stops, and a stopped child looks exactly like a slow one to
/// `try_wait` — it would burn the whole deadline. Null stdin means `cat`
/// reads EOF and exits at once instead.
#[test]
fn the_child_reads_eof_rather_than_the_terminal() {
    let mut cmd = Command::new("cat");

    let output = run_with_timeout(&mut cmd, Duration::from_secs(10))
        .expect("cat must spawn")
        .expect("cat must see EOF on a null stdin rather than block on a terminal");

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
}

/// Reading only after the end would hang here: 200 KB do not fit into a pipe.
#[test]
fn output_larger_than_a_pipe_arrives_whole() {
    let mut cmd = Command::new("sh");
    cmd.args([
        "-c",
        "head -c 200000 /dev/zero; head -c 200000 /dev/zero >&2",
    ]);
    let output = run_with_timeout(&mut cmd, Duration::from_secs(30))
        .expect("sh must spawn")
        .expect("400 KB take no 30s");
    assert_eq!(
        (output.stdout.len(), output.stderr.len()),
        (200_000, 200_000)
    );
}

/// The command ends at once, and what it started keeps stdout open.
#[test]
fn a_pipe_that_stays_open_is_reported_and_does_not_hang() {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "sleep 5 & exit 0"]);
    let started = Instant::now();
    let outcome = run(&mut cmd, Duration::from_secs(30)).expect("sh must spawn");
    assert!(matches!(outcome, Outcome::PipeHeld("stdout")));
    assert!(started.elapsed() < Duration::from_secs(5));
}
