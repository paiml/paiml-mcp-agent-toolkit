#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! 4-way verdict hygiene (`--strict-exits`) and `"caught"` panic ledger (`#2572`).
//!
//! Transferred from Rattle's verdict taxonomy: distinguishes `COULD_NOT_TELL`
//! (non-git directory, `not_measured`, unmeasurable check, or recovered panic)
//! from `CLEAN` by routing `COULD_NOT_TELL` to [`crate::cli_exit::ExitCode::AnalysisError`]
//! (exit code `5`) when `--strict-exits` is enabled, and records every
//! `catch_unwind` recovery into a queryable `"caught": [...]` JSON ledger.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

static STRICT_EXITS: AtomicBool = AtomicBool::new(false);
static CAUGHT_LEDGER: OnceLock<Mutex<Vec<CaughtPanic>>> = OnceLock::new();

fn ledger() -> &'static Mutex<Vec<CaughtPanic>> {
    CAUGHT_LEDGER.get_or_init(|| Mutex::new(Vec::new()))
}

/// A single panic caught at an analysis/gate boundary rather than crashing the process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaughtPanic {
    pub site: String,
    pub message: String,
}

/// Reasons a check or command could not reach a trustworthy `CLEAN` verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CouldNotTellReason {
    /// Target directory has no `.git` ancestor, so repository freshness/scope cannot be verified.
    NonGitRepository(String),
    /// A required metric or check reported `not_measured`.
    NotMeasured(String),
    /// One or more panics were caught via `catch_unwind` during execution.
    RecoveredPanic(usize),
}

impl std::fmt::Display for CouldNotTellReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonGitRepository(path) => {
                write!(
                    f,
                    "non-git directory ({path}): cannot verify repository scope"
                )
            }
            Self::NotMeasured(detail) => write!(f, "not_measured: {detail}"),
            Self::RecoveredPanic(n) => {
                write!(f, "recovered {n} internal panic(s) via catch_unwind")
            }
        }
    }
}

/// Enable or disable `--strict-exits` mode for the current process.
pub fn set_strict_exits(enabled: bool) {
    STRICT_EXITS.store(enabled, Ordering::Relaxed);
}

/// Return `true` when `--strict-exits` is active.
#[must_use]
pub fn strict_exits_enabled() -> bool {
    STRICT_EXITS.load(Ordering::Relaxed)
}

/// Record a caught panic in the process ledger so JSON outputs surface `"caught": [...]`.
#[provable_contracts_macros::contract("verdict-hygiene-v1.yaml", equation = "caught_panic_ledger")]
pub fn record_caught_panic(site: impl Into<String>, message: impl Into<String>) {
    let entry = CaughtPanic {
        site: site.into(),
        message: message.into(),
    };
    let mut guard = ledger()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.push(entry);
}

/// Snapshot all caught panics recorded so far.
#[must_use]
pub fn caught_panics_snapshot() -> Vec<CaughtPanic> {
    let guard = ledger()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.clone()
}

/// Execute `f` inside `std::panic::catch_unwind`, recording any panic into the
/// caught-panic ledger instead of silently swallowing it.
pub fn run_catching_panic<T, F>(site: &str, f: F) -> Option<T>
where
    F: FnOnce() -> T + std::panic::UnwindSafe,
{
    match std::panic::catch_unwind(f) {
        Ok(val) => Some(val),
        Err(payload) => {
            let msg = extract_panic_message(payload.as_ref());
            record_caught_panic(site, msg);
            None
        }
    }
}

/// [`run_catching_panic`] for a future: a panic in any of its steps is recorded, and the
/// future is dropped.
///
/// What the future borrows can be half written after a panic. The caller must not read a
/// result from it.
pub async fn run_catching_panic_async<F: std::future::Future>(
    site: &str,
    future: F,
) -> Option<F::Output> {
    use std::task::Poll;
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| {
        let step = std::panic::AssertUnwindSafe(|| future.as_mut().poll(cx));
        match run_catching_panic(site, step) {
            Some(Poll::Pending) => Poll::Pending,
            Some(Poll::Ready(value)) => Poll::Ready(Some(value)),
            None => Poll::Ready(None),
        }
    })
    .await
}

fn extract_panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Return `true` if `path` or any of its ancestors contains a `.git` entry.
#[must_use]
pub fn is_git_repository(path: &Path) -> bool {
    let start = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    start.ancestors().any(|dir| dir.join(".git").exists())
}

/// Collect `COULD_NOT_TELL` reasons for a target directory and current panic ledger.
#[must_use]
pub fn collect_could_not_tell(path: &Path) -> Vec<CouldNotTellReason> {
    let mut reasons = Vec::new();
    if !is_git_repository(path) {
        reasons.push(CouldNotTellReason::NonGitRepository(
            path.display().to_string(),
        ));
    }
    let caught = caught_panics_snapshot();
    if !caught.is_empty() {
        reasons.push(CouldNotTellReason::RecoveredPanic(caught.len()));
    }
    reasons
}

/// When `strict_exits` is enabled and `reasons` is non-empty, return an
/// [`crate::cli_exit::ExitCode::AnalysisError`] (exit code `5`).
#[provable_contracts_macros::contract(
    "verdict-hygiene-v1.yaml",
    equation = "strict_exits_taxonomy"
)]
pub fn enforce_strict_exit(
    strict_exits: bool,
    reasons: &[CouldNotTellReason],
) -> anyhow::Result<()> {
    if !strict_exits || reasons.is_empty() {
        return Ok(());
    }
    let joined = reasons
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ");
    Err(crate::cli_exit::analysis_error(anyhow::anyhow!(
        "COULD_NOT_TELL (--strict-exits): {joined}"
    )))
}

/// Clear the caught-panic ledger (primarily for unit tests).
#[cfg(test)]
pub fn clear_caught_panics() {
    let mut guard = ledger()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_exit::{code_for, ExitCode};

    #[test]
    fn non_git_tempdir_triggers_exit_5_under_strict_exits() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!is_git_repository(dir.path()));
        let reasons = vec![CouldNotTellReason::NonGitRepository(
            dir.path().display().to_string(),
        )];
        assert!(enforce_strict_exit(false, &reasons).is_ok());
        let err = enforce_strict_exit(true, &reasons).expect_err("must fail under strict exits");
        assert_eq!(code_for(&err), ExitCode::AnalysisError);
        assert_eq!(i32::from(code_for(&err)), 5);
    }

    #[test]
    fn caught_panic_is_recorded_and_triggers_strict_exit_5() {
        clear_caught_panics();
        let res: Option<()> = run_catching_panic("test_site", || {
            std::panic::panic_any("synthetic boundary fault");
        });
        assert!(res.is_none());
        let snap = caught_panics_snapshot();
        assert!(snap
            .iter()
            .any(|c| c.site == "test_site" && c.message == "synthetic boundary fault"));
        let err = enforce_strict_exit(true, &[CouldNotTellReason::RecoveredPanic(snap.len())])
            .expect_err("recovered panic must fail strict exits");
        assert_eq!(code_for(&err), ExitCode::AnalysisError);
        clear_caught_panics();
    }

    #[tokio::test]
    async fn a_panic_after_the_first_step_of_a_future_ends_as_none() {
        let site = "test_site_async";
        let done = run_catching_panic_async(site, async {
            tokio::task::yield_now().await;
            7
        });
        assert_eq!(done.await, Some(7));
        let crashed: Option<()> = run_catching_panic_async(site, async {
            tokio::task::yield_now().await;
            std::panic::panic_any("second step");
        })
        .await;
        assert_eq!(crashed, None);
        // The two tests share the ledger, and the other one clears it: this only checks the
        // result. `tests/strict_exits_falsification.rs` reads the ledger of a real run.
    }
}
