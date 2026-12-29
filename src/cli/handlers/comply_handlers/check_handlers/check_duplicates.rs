//! CB-306: functions that stand in the project twice, and that are not in the baseline.

use super::types::*;
use crate::cli::analysis::duplicates::baseline::{
    copies, more_than, read_copies, Copies, BASELINE_FILE,
};
use std::path::Path;

const WRITE: &str = "`pmat analyze duplicates --write-baseline`";

fn row(status: CheckStatus, message: String) -> ComplianceCheck {
    let severity = match status {
        CheckStatus::Fail => Severity::Error,
        CheckStatus::Warn => Severity::Warning,
        _ => Severity::Info,
    };
    ComplianceCheck {
        name: "CB-306: Copied Functions".to_string(),
        status,
        message,
        severity,
    }
}

pub(crate) fn check_duplicates(root: &Path) -> ComplianceCheck {
    match (read_copies(root), copies(root)) {
        (Err(error), _) => row(CheckStatus::Fail, format!("{error:#}")),
        (_, Err(error)) => row(CheckStatus::Skip, format!("not measured: {error:#}")),
        (Ok(known), Ok(found)) => verdict(&found, known.as_deref()),
    }
}

fn verdict(found: &[Copies], known: Option<&[Copies]>) -> ComplianceCheck {
    let count = found.len();
    let Some(known) = known else {
        if count == 0 {
            return row(CheckStatus::Pass, "no copied function".to_string());
        }
        let message = format!(
            "{count} function(s) stand here more than once: {}. Merge the copies, or accept them \
             once with {WRITE}: then only new ones fail",
            shown(found)
        );
        return row(CheckStatus::Warn, message);
    };
    let new = more_than(found, known);
    if !new.is_empty() {
        let message = format!(
            "{} function(s) with more copies than {BASELINE_FILE} has: {}",
            new.len(),
            shown(&new)
        );
        return row(CheckStatus::Fail, message);
    }
    let gone = match more_than(known, found).len() {
        0 => String::new(),
        gone => format!(". {gone} of its entries have fewer copies now: update them with {WRITE}"),
    };
    row(
        CheckStatus::Pass,
        format!("no new copy, {count} function(s) in {BASELINE_FILE}{gone}"),
    )
}

fn shown(copied: &[Copies]) -> String {
    let line = |c: &Copies| {
        let places = c.places.iter().take(3).cloned().collect::<Vec<_>>();
        format!("{} ({} copies: {})", c.name, c.copies, places.join(", "))
    };
    let first: Vec<String> = copied.iter().take(3).map(line).collect();
    match copied.len().saturating_sub(3) {
        0 => first.join("; "),
        more => format!("{}; and {more} more", first.join("; ")),
    }
}

#[cfg(test)]
#[path = "check_duplicates_tests.rs"]
mod tests;
