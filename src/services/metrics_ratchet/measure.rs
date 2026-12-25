//! Running the pinned command of every declared metric.
//!
//! [`super::config`] is pure by design and takes measurements as an argument.
//! This is the module that produces them, and it is where every fail-closed
//! decision about measurement lives: a command that does not run, exits in a
//! way the grep family does not use, prints nothing, or prints something that
//! is not a count becomes [`Measurement::Unavailable`] — never a zero.
//!
//! That distinction is the whole reason `command` is a field of
//! [`super::config::MetricBaseline`] rather than a sentence in a commit
//! message. The scope predicate IS the metric: "the unwrap count of this
//! repository" has been quoted as 570, 11,002, 20,326 and 20,378 within one
//! programme of work by people who each meant a different set of files, two of
//! those differ by 9,324, and one moved by 52 inside a single session. A
//! number nobody can recompute has already rotted.

use super::config::{Measurement, Measurements, MetricBaseline};
use crate::utils::bounded_command::{self, Outcome, DRAIN_GRACE};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

/// `grep` and `git grep` exit 1 to mean "no matches", which is a legitimate
/// count of zero, not an error. Anything else — 2 from a bad pathspec, 127
/// from a missing binary, 128 from git — is a broken measurement.
const ACCEPTABLE_EXIT_CODES: [i32; 2] = [0, 1];

/// The environment variable that carries how many measurements deep the
/// current process is nested inside other measurements. Read by
/// [`measure_now`] before it spawns anything, and set on every child it does
/// spawn, so the depth travels with the process tree rather than living in
/// any one process's memory.
///
/// This exists because of GH #1324: `pmat comply ratchet` → `measure_now` runs
/// `bash -c <command>`, and a metric whose `command` itself invokes
/// `pmat comply check` re-enters this same function with no guard, fanning out
/// by the number of ratchet entries at every level. On a 48-core machine that
/// reached a 1-minute load average of 3,026 with 9,740 processes.
const RATCHET_DEPTH_ENV: &str = "PMAT_RATCHET_DEPTH";

/// A measurement started directly by `pmat comply ratchet`/`check` runs at
/// depth 0 and is allowed. A measurement whose OWN command starts another
/// measurement would run at depth 1, and that is refused: a metric may be
/// measured, but a measurement may not measure. One level is enough to
/// describe every legitimate case (there is none) and it is the smallest
/// value that still lets the depth-0 case through.
const RATCHET_MAX_DEPTH: u32 = 1;

/// The DEFAULT budget: how long a metric that declares no
/// [`MetricBaseline::timeout_secs`] of its own may run before [`measure_now`]
/// kills it and reports `Unavailable`.
///
/// It is a default rather than the rule because one number cannot do both
/// jobs. Most ratchet measurements are a `grep`/`git grep` pipeline and finish
/// in under a second, so 300s bounds a runaway (recursive or otherwise)
/// without ever being close to legitimate. At the expensive end sits a COLD
/// `cargo clippy` over the whole crate, and there 300s is not a bound on a
/// runaway at all — it is a coin toss on the runner. This repository's
/// `unwrap_calls_shipped_code` measured 203s and passed on intel-clean-room-8
/// (run 34676994867) and was killed at this default on the more loaded
/// intel-clean-room-6 (run 34680577045): the same commit and the same command,
/// reported as a broken measurement on one machine and a clean one on the
/// other.
///
/// A metric whose legitimate cost can exceed this declares `timeout_secs` in
/// `.pmat-ratchet.toml`, next to the command whose cost it describes. What a
/// larger budget never buys is a verdict: exceeding whichever budget applies is
/// still `Unavailable`, because "we could not measure it" must never read as
/// "it did not regress" (`INV-2102-4`).
const MEASUREMENT_TIMEOUT: Duration = Duration::from_secs(300);

/// Measure every declared metric by running its own `command`.
pub fn measure_all(
    project_path: &Path,
    metrics: &BTreeMap<String, MetricBaseline>,
) -> Measurements {
    metrics
        .iter()
        .map(|(id, m)| (id.clone(), measure_metric(project_path, m)))
        .collect()
}

/// Run one metric's command and apply the zero guard.
///
/// The guard exists because the exit-code guard below cannot reach the most
/// likely way for a pinned command to rot. `measure` protects the shape it
/// documents — a producer that FAILS inside a pipeline — and a pathspec that
/// has stopped matching any file is a producer that SUCCEEDS over nothing:
///
/// ```text
/// git grep -oF 'TOKEN' -- 'no/such/path/*.rs' | wc -l   ->  0, exit 1, no stderr
/// git grep -oF 'NOT_PRESENT' -- 'src/*.rs'    | wc -l   ->  0, exit 1, no stderr
/// ```
///
/// Byte-identical. (`TOKEN` stands in for a real pattern on purpose: this
/// repository ratchets an `.unwrap` call literal with a `git grep -oF` of exactly
/// this shape, and writing that literal out here would have moved the number this guard
/// protects by three — the metric counts occurrences in prose about itself. The
/// ratchet caught that on the commit that introduced the guard.) So the only place the two can be distinguished is against
/// the baseline, and only by a human: a drop from N to 0 in one run is either
/// the largest improvement in the project's history or a broken predicate. The
/// gate refuses to guess, and says which two things it is choosing between.
///
/// This was measured, not imagined: before the guard, editing one metric's
/// pathspec to `no/such/path/*.rs` made `pmat comply coherence` report
/// `FIRING  measured 0 count against limit 100` and exit 0, while the ratchet
/// read `0 <= 20390` as a Pass. Both gates went green on a metric that had
/// stopped measuring anything at all.
pub fn measure_metric(project_path: &Path, metric: &MetricBaseline) -> Measurement {
    let raw = match metric.analyzer.as_deref() {
        Some(name) => measure_analyzer(project_path, name),
        None => measure_with_budget(project_path, &metric.command, metric.timeout_secs),
    };
    guard_zero(raw, metric)
}

/// Measure by calling an analyzer this crate contains, in-process.
///
/// No `pmat` is spawned: a `command` that ran `pmat` would resolve whichever
/// pmat is first on `$PATH` (CRUX-19's defect, in a gate about honesty), and
/// under `cargo test --lib` in CI there is none. The `command` field still
/// carries the shell reproduction, and `drive_tests` cross-checks the two on a
/// tree where both can run. An unknown analyzer name is `Unavailable` — a
/// metric that names something this build cannot measure has rotted, and must
/// not read as zero.
fn measure_analyzer(project_path: &Path, name: &str) -> Measurement {
    match name {
        "reachability.orphan_count" => {
            use crate::services::reachability;
            let (roots, tracked) = match reachability::discover(project_path) {
                Ok(v) => v,
                Err(e) => {
                    return Measurement::Unavailable(format!(
                        "reachability discovery failed under {}: {e}",
                        project_path.display()
                    ))
                }
            };
            if roots.is_empty() {
                return Measurement::Unavailable(format!(
                    "no cargo targets found under {} — reachability could not be measured",
                    project_path.display()
                ));
            }
            let report = reachability::analyze(project_path, &roots, &tracked);
            match i64::try_from(report.orphans.len()) {
                Ok(v) => Measurement::Value(v),
                Err(_) => Measurement::Unavailable("count does not fit in i64".into()),
            }
        }
        other => Measurement::Unavailable(format!(
            "unknown analyzer `{other}` — this build has no in-process measurement by that name"
        )),
    }
}

/// Turn an unexplained zero into an `Unavailable`. Pure, so the falsification
/// tests can drive both sides of it without a shell.
pub fn guard_zero(raw: Measurement, metric: &MetricBaseline) -> Measurement {
    match raw {
        Measurement::Value(0) if metric.baseline > 0 && !metric.zero_is_reachable => {
            Measurement::Unavailable(format!(
                "measured 0 against a baseline of {} — either every occurrence was removed in \
                 one change or the command has stopped matching anything, and a count cannot \
                 tell those apart; re-run the command by hand and, if the zero is real, set \
                 `zero_is_reachable = true` on this metric",
                metric.baseline
            ))
        }
        other => other,
    }
}

/// [`measure`], with the metric's own wall-clock budget in seconds.
///
/// `None` means the [`MEASUREMENT_TIMEOUT`] default; see
/// [`MetricBaseline::timeout_secs`] for why the budget travels with the metric
/// rather than living in one constant.
pub fn measure_with_budget(
    project_path: &Path,
    command: &str,
    timeout_secs: Option<u64>,
) -> Measurement {
    let timeout = resolve_timeout(timeout_secs);
    #[cfg(test)]
    if is_own_repo(project_path) {
        // Take the map lock only long enough to hand out this command's cell,
        // then release it and initialise the cell outside. A lock held across
        // the subprocess would serialise unrelated commands; a lock NOT held
        // across it lets every thread miss simultaneously, which is what the
        // first version of this memo did — six callers raced, all missed, and
        // the suite got 11% faster instead of 6x.
        let cell = {
            let mut map = REPO_MEASUREMENTS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            std::sync::Arc::clone(map.entry(memo_key(command, timeout)).or_default())
        };
        return cell
            .get_or_init(|| measure_now(project_path, command, timeout))
            .clone();
    }
    measure_now(project_path, command, timeout)
}

/// The memo key: the command text AND the budget it was measured under.
///
/// The budget has to be in the key. A command killed at 1s and the same command
/// given 1800s are two different measurements — one `Unavailable`, one a count —
/// and a memo keyed on the text alone would hand the first caller's verdict to
/// the second, making a result depend on which test won a race. Keying on the
/// pair keeps the whole point of the memo (six callers, one cold clippy) for
/// every caller that agrees about the budget, which is every production caller
/// of a given metric, and separates only those that do not. `\u{1f}` (ASCII
/// unit separator) cannot appear in a `u64` rendering, so the two fields cannot
/// be confused for one another.
#[cfg(test)]
fn memo_key(command: &str, timeout: Duration) -> String {
    format!("{}\u{1f}{command}", timeout.as_millis())
}

/// Test-only memo for measurements taken against THIS repository.
///
/// `cargo test --lib` reaches the committed ratchet from six independent call
/// sites — three `run_coherence`, one `run`, one per-metric `measure` loop and
/// one `measure_all` — and each used to re-run every command from scratch. With
/// a compiler-derived metric in the set that is ~40s a pass, so the suite spent
/// roughly four minutes measuring the same unchanged tree six times, on each of
/// the eight feature legs CI runs.
///
/// Keyed on the command text AND the budget it ran under (see [`memo_key`]).
/// The text alone IS the metric's identity here — two metrics sharing a command
/// must measure the same thing, or one of them is misdeclared — but a command
/// killed at 1s and the same command given 1800s are not the same measurement,
/// so the budget joins the key rather than being averaged over by the memo.
///
/// Scoped to this repository on purpose. Fixture-driven tests build a temp dir,
/// measure it, mutate it and measure again — caching those would make a test
/// observe a tree that no longer exists. The repository's own working tree is
/// not mutated by the suite, so within one process its measurements are stable.
///
/// Each command gets its own `OnceLock` so a second caller BLOCKS on the first
/// rather than duplicating a 40-second compile: `get_or_init` is what turns six
/// concurrent identical measurements into one.
#[cfg(test)]
type MeasurementCell = std::sync::Arc<std::sync::OnceLock<Measurement>>;

#[cfg(test)]
static REPO_MEASUREMENTS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, MeasurementCell>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// True only for the repository this crate is compiled from, resolved through
/// symlinks so a caller passing a different spelling of the same path is not
/// treated as a separate tree.
#[cfg(test)]
fn is_own_repo(project_path: &Path) -> bool {
    let here = std::fs::canonicalize(env!("CARGO_MANIFEST_DIR")).ok();
    let there = std::fs::canonicalize(project_path).ok();
    here.is_some() && here == there
}

// Test-only, thread-local overrides for `current_depth` and
// `resolve_timeout`.
//
// `cargo test` runs many tests concurrently as OS threads inside one
// process, and `std::env::set_var` is process-global — a test that wants to
// simulate "already at max recursion depth" or "a 1-second timeout" by
// mutating the real environment variable would leak that state into every
// other test's measurements running on other threads at the same moment
// (this was tried first, and it killed unrelated `drive_tests`/
// `coherence_drive_tests` measurements with a spurious 1s timeout). A
// thread-local is visible only to the thread that set it, so one test
// exercising the guard cannot affect another test's measurement.
//
// Production code never sets this; only `#[cfg(test)]` code (this module's
// own tests) may.
#[cfg(test)]
thread_local! {
    static TEST_DEPTH_OVERRIDE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    static TEST_TIMEOUT_OVERRIDE_MS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Make every measurement on the CALLING THREAD behave as though
/// [`RATCHET_DEPTH_ENV`] were set to `depth`, without touching the real
/// process environment. `None` clears the override. `#[cfg(test)]` only.
#[cfg(test)]
pub(crate) fn set_test_depth_override(depth: Option<u32>) {
    TEST_DEPTH_OVERRIDE.with(|cell| cell.set(depth));
}

/// Make every measurement on the CALLING THREAD use `ms` milliseconds instead
/// of the budget it would otherwise get — the metric's own `timeout_secs`, or
/// [`MEASUREMENT_TIMEOUT`] — without touching the real process environment.
/// `None` clears the override. `#[cfg(test)]` only.
#[cfg(test)]
pub(crate) fn set_test_timeout_override_ms(ms: Option<u64>) {
    TEST_TIMEOUT_OVERRIDE_MS.with(|cell| cell.set(ms));
}

/// How many measurements deep the current process is nested, read from
/// [`RATCHET_DEPTH_ENV`]. Absent or non-numeric reads as 0 — the depth-0,
/// top-level case — rather than refusing to measure at all, because an
/// operator's shell will never have this variable set.
fn current_depth() -> u32 {
    #[cfg(test)]
    {
        if let Some(d) = TEST_DEPTH_OVERRIDE.with(std::cell::Cell::get) {
            return d;
        }
    }
    std::env::var(RATCHET_DEPTH_ENV)
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0)
}

/// A short, single-line reproduction of `command` for an error message: long
/// enough to identify the offending metric, short enough that a fork-bomb's
/// own repeated command text does not itself flood the log.
fn truncate_command(command: &str) -> String {
    const MAX: usize = 160;
    let flat: String = command.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= MAX {
        flat
    } else {
        let head: String = flat.chars().take(MAX).collect();
        format!("{head}…")
    }
}

/// The wall-clock budget for one measurement, in precedence order: the
/// `#[cfg(test)]` thread-local override, then the metric's own declared
/// `timeout_secs`, then [`MEASUREMENT_TIMEOUT`].
///
/// The override is first on purpose and must stay first. It is how the kill
/// paths are tested at all — a test asserting that a runaway is killed cannot
/// wait out 300s, still less the 1800s a metric may legitimately declare — so a
/// declared budget that outranked it would make those tests unrunnable rather
/// than merely slow. It is set only by this module's own tests, only on the
/// calling thread, and no production path can reach it.
pub(crate) fn resolve_timeout(declared_secs: Option<u64>) -> Duration {
    #[cfg(test)]
    {
        if let Some(ms) = TEST_TIMEOUT_OVERRIDE_MS.with(std::cell::Cell::get) {
            return Duration::from_millis(ms);
        }
    }
    match declared_secs {
        Some(secs) => Duration::from_secs(secs),
        None => MEASUREMENT_TIMEOUT,
    }
}

/// Run one command and classify its result. Every fail-closed decision lives
/// here; [`measure`] adds only the test-time memo.
///
/// Two guards stand around the command (GH #1324): a limit on the recursion depth,
/// because a command that starts a measurement itself would fan out without bound,
/// and the time limit of [`bounded_command::run`], which also ends everything the
/// command started. Output that is incomplete is never counted.
fn measure_now(project_path: &Path, command: &str, timeout: Duration) -> Measurement {
    if command.trim().is_empty() {
        return Measurement::Unavailable(
            "the metric declares no command, so its baseline cannot be reproduced".into(),
        );
    }

    let depth = current_depth();
    if depth >= RATCHET_MAX_DEPTH {
        return Measurement::Unavailable(format!(
            "refused to run a ratchet measurement at recursion depth {depth} (max {RATCHET_MAX_DEPTH}); \
             this command was itself started by another measurement, which is the fork-bomb GH #1324 \
             guards against — set {RATCHET_DEPTH_ENV} only if you understand that risk. Refused command: {}",
            truncate_command(command)
        ));
    }

    let mut cmd = Command::new("bash");
    cmd.arg("-o")
        .arg("pipefail")
        .arg("-c")
        .arg(command)
        .current_dir(project_path)
        // Deterministic collation and message text: a metric that greps must
        // not depend on the locale of whoever ran it.
        .env("LC_ALL", "C")
        // Carries the recursion guard to any measurement this command starts.
        .env(RATCHET_DEPTH_ENV, (depth + 1).to_string())
        // A metric must measure the tree, not the shell that happened to invoke
        // it. These five can silently change what a nested cargo compiles — and
        // therefore what a compiler-derived metric counts — when the gate runs
        // under another cargo. CARGO_TARGET_DIR is deliberately NOT removed:
        // the commands that need isolation set it inline, which is what keeps a
        // nested cargo from blocking on the outer invocation's target-dir lock.
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_BUILD_RUSTFLAGS")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_BUILD_JOBS");
    let Output {
        status,
        stdout,
        stderr,
    } = match bounded_command::run(&mut cmd, timeout) {
        Ok(Outcome::Done(output)) => output,
        Ok(Outcome::TimedOut) => {
            return Measurement::Unavailable(format!(
                "command exceeded the {}s measurement timeout and was killed: {}",
                timeout.as_secs(),
                truncate_command(command)
            ))
        }
        Ok(Outcome::PipeHeld(pipe)) => {
            return Measurement::Unavailable(format!(
                "bash exited but a descendant it backgrounded kept {pipe} open past the {}s drain grace period; its pid is no longer ours to signal, so it was left running: {}",
                DRAIN_GRACE.as_secs(),
                truncate_command(command)
            ))
        }
        Err(e) => return Measurement::Unavailable(format!("could not run bash: {e}")),
    };

    match status.code() {
        Some(c) if ACCEPTABLE_EXIT_CODES.contains(&c) => {}
        Some(c) => {
            return Measurement::Unavailable(format!(
                "command exited {c}: {}",
                first_line(&String::from_utf8_lossy(&stderr))
            ))
        }
        None => return Measurement::Unavailable("command was killed by a signal".into()),
    }

    parse_count(&String::from_utf8_lossy(&stdout))
}

/// The last non-empty line of `stdout`, parsed as a count.
///
/// Last rather than first: the `| wc -l` idiom puts the answer at the end, and
/// a command that also prints progress must not be silently misread.
pub fn parse_count(stdout: &str) -> Measurement {
    let Some(line) = stdout.lines().rev().find(|l| !l.trim().is_empty()) else {
        return Measurement::Unavailable("command printed nothing".into());
    };
    match line.trim().parse::<i64>() {
        Ok(v) => Measurement::Value(v),
        Err(_) => Measurement::Unavailable(format!(
            "command printed `{}`, which is not a count",
            line.trim()
        )),
    }
}

fn first_line(text: &str) -> String {
    text.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("(no stderr)")
        .trim()
        .to_string()
}
