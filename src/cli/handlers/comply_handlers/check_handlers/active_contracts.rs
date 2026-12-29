//! The contracts of the tickets that are being worked on.

use super::types::ComplianceCheck;
use crate::cli::handlers::work_contract::WorkContract;
use serde_json::Value;
use std::path::Path;

/// Walk `.pmat-work/<ID>/contract.json` and load each work contract.
/// Bindings from each contract feed the per-ticket checks below.
pub(super) fn load_active_contracts(project_path: &Path) -> Vec<WorkContract> {
    let dir = project_path.join(".pmat-work");
    if !dir.exists() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let Some(ticket_id) = entry.file_name().to_str().map(|s| s.to_string()) else {
            continue;
        };
        if ticket_id.starts_with('.') || ticket_id == "ledger" {
            continue;
        }
        if let Ok(c) = WorkContract::load(project_path, &ticket_id) {
            out.push(c);
        }
    }
    out
}

/// Id and text of each `.pmat-work/<ID>/contract.json`. One that cannot be read has
/// no text. Without a `.pmat-work` directory there is no list.
pub(super) fn work_contract_texts(project_path: &Path) -> Option<Vec<(String, Option<String>)>> {
    let work_dir = project_path.join(".pmat-work");
    if !work_dir.exists() {
        return None;
    }
    let entries = std::fs::read_dir(&work_dir).into_iter().flatten().flatten();
    let contracts = entries.filter_map(|entry| {
        let contract = entry.path().join("contract.json");
        let id = entry.file_name().to_string_lossy().to_string();
        contract
            .exists()
            .then(|| (id, std::fs::read_to_string(&contract).ok()))
    });
    Some(contracts.collect())
}

/// How many of the work contracts `is_counted`, by id and text, and how many there
/// are. The error is the check's result if there are none.
pub(super) fn count_work_contracts(
    project_path: &Path,
    name: &str,
    is_counted: impl Fn(&str, &str) -> bool,
) -> Result<(usize, usize), ComplianceCheck> {
    let Some(contracts) = work_contract_texts(project_path) else {
        return Err(ComplianceCheck::skip(
            name,
            "No .pmat-work/ directory found",
        ));
    };
    if contracts.is_empty() {
        return Err(ComplianceCheck::skip(name, "No work contracts found"));
    }
    let counted = contracts
        .iter()
        .filter(|(id, text)| is_counted(id, text.as_deref().unwrap_or_default()));
    Ok((counted.count(), contracts.len()))
}

/// The text of `.pmat-work/<ID>/<file>`, if the file exists.
pub(super) fn ticket_file(
    project_path: &Path,
    ticket: &str,
    file: &str,
) -> Option<std::io::Result<String>> {
    let path = project_path.join(".pmat-work").join(ticket).join(file);
    path.exists().then(|| std::fs::read_to_string(&path))
}

/// The line number of a log entry and its content, if it is JSON.
pub(super) type LogEntry = (usize, Option<Value>);

/// The entries in a ticket's `falsification.log`.
pub(super) fn log_entries(
    project_path: &Path,
    ticket: &str,
) -> Option<std::io::Result<Vec<LogEntry>>> {
    let log = ticket_file(project_path, ticket, "falsification.log")?;
    Some(log.map(|log| {
        let lines = log.lines().map(str::trim).enumerate();
        lines
            .filter(|(_, line)| !line.is_empty())
            .map(|(i, line)| (i + 1, serde_json::from_str(line).ok()))
            .collect()
    }))
}

/// The text of a field.
pub(super) fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}
