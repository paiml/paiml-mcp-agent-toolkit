//! CB-304: code that nothing uses, and that is not in the baseline.

use super::types::*;
use crate::cli::handlers::dead_code_handlers::measure_dead_code;
use crate::services::cargo_dead_code_analyzer::CargoDeadCodeAnalyzer;
use crate::services::dead_code_baseline::{self as baseline, Entry, BASELINE_FILE};
use crate::services::enhanced_language_detection::detect_project_language_enhanced;
use std::path::Path;
use std::time::Duration;

const ID: &str = "CB-304";
const COMMAND: &str = "pmat comply check --checks CB-304";

/// A person who names the check waits for a compiler. A run of all checks does not.
const LONG: Duration = Duration::from_secs(3600);
const SHORT: Duration = Duration::from_secs(60);

fn row(status: CheckStatus, message: String) -> ComplianceCheck {
    let severity = match status {
        CheckStatus::Fail => Severity::Error,
        CheckStatus::Warn => Severity::Warning,
        _ => Severity::Info,
    };
    ComplianceCheck {
        name: format!("{ID}: Dead Code"),
        status,
        message,
        severity,
    }
}

pub(crate) fn check_dead_code(root: &Path, selected: &[String]) -> ComplianceCheck {
    let known = match baseline::read_baseline(root) {
        Ok(known) => known,
        Err(error) => return row(CheckStatus::Fail, format!("{error:#}")),
    };
    let is_selected = selected.iter().any(|id| id == ID);
    if !is_selected && needs_a_compiler(root) {
        let reason = "not measured: the compiler judges Rust, and that takes minutes";
        return row(CheckStatus::Skip, format!("{reason}. Run `{COMMAND}`"));
    }
    let budget = if is_selected { LONG } else { SHORT };
    match measure(root, budget) {
        Ok(found) => verdict(&found, known.as_deref()),
        Err(error) => {
            // A gate that asks for this check has to hear that there is no answer.
            let is_gate = is_selected && known.is_some();
            let status = [CheckStatus::Skip, CheckStatus::Fail][usize::from(is_gate)];
            row(status, format!("not measured: {error:#}"))
        }
    }
}

/// Unless there is an answer for exactly these files.
fn needs_a_compiler(root: &Path) -> bool {
    let is_rust = detect_project_language_enhanced(root).language == "rust";
    is_rust && !CargoDeadCodeAnalyzer::new(root).has_cached_answer()
}

fn measure(root: &Path, budget: Duration) -> anyhow::Result<Vec<Entry>> {
    let run = || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(measure_dead_code(root, budget))
    };
    // The checks run inside a runtime, and a runtime cannot start another one on its thread.
    std::thread::scope(|scope| scope.spawn(run).join())
        .unwrap_or_else(|_| Err(anyhow::anyhow!("the analysis panicked")))
}

fn verdict(found: &[Entry], known: Option<&[Entry]>) -> ComplianceCheck {
    let write = "`pmat analyze dead-code --write-baseline`";
    let Some(known) = known else {
        return match found.len() {
            0 => row(CheckStatus::Pass, "no dead code".to_string()),
            count => row(
                CheckStatus::Warn,
                format!(
                    "{count} dead item(s): {}. Delete them, or accept them once with {write}: \
                     then only new ones fail",
                    shown(found)
                ),
            ),
        };
    };
    let new = baseline::missing_in(found, known);
    if !new.is_empty() {
        let message = format!(
            "{} dead item(s) that {BASELINE_FILE} does not have: {}",
            new.len(),
            shown(&new)
        );
        return row(CheckStatus::Fail, message);
    }
    let gone = baseline::missing_in(known, found).len();
    let gone = match gone {
        0 => String::new(),
        gone => format!(". {gone} of its entries are gone: remove them with {write}"),
    };
    let count = found.len();
    row(
        CheckStatus::Pass,
        format!("no new dead code, {count} item(s) in {BASELINE_FILE}{gone}"),
    )
}

fn shown(entries: &[Entry]) -> String {
    let first = entries.iter().take(5);
    let first = first.map(|entry| format!("{} in {}", entry.name, entry.file));
    let first: Vec<String> = first.collect();
    let more = entries.len().saturating_sub(5);
    match more {
        0 => first.join(", "),
        more => format!("{} and {more} more", first.join(", ")),
    }
}

#[cfg(test)]
#[path = "check_dead_code_tests.rs"]
mod tests;
