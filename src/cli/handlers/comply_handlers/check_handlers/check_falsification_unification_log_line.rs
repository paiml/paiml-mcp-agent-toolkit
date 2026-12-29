// Work Falsification Unification — CB-1628 per-run log line shape.
//
// Included from `check_falsification_unification.rs` — do NOT add `use`
// imports or `#!` attributes here.
//
// Contains:
//   CB-1628 — check_per_run_log_line (L3): every inherited log line must
//             carry `{yaml, test_id, status, duration_ms}`.

/// CB-1628 (L3): each line in `.pmat-work/<ID>/falsification.log` that
/// represents an inherited run must carry the 4-field shape
/// `{yaml, test_id, status, duration_ms}`. Missing fields mean the
/// emitter dropped data — silent skips are indistinguishable from real
/// passes post-hoc. Manual-source lines (no `yaml`) are ignored per spec.
///
/// Skip-if-absent: no falsification.log files → skip overall.
pub(crate) fn check_per_run_log_line(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1628: Per-run Log Line Emitted";
    let mut malformed: Vec<String> = Vec::new();
    let mut incomplete: Vec<String> = Vec::new();
    let mut checked_logs = 0usize;
    let mut checked_lines = 0usize;
    for c in &load_active_contracts(project_path) {
        let id = &c.work_item_id;
        let Some(Ok(entries)) = log_entries(project_path, id) else {
            continue;
        };
        checked_logs += 1;
        for (line, entry) in &entries {
            let Some(entry) = entry else {
                malformed.push(format!("{id}:{line}"));
                continue;
            };
            if is_inherited_receipt(entry) {
                checked_lines += 1;
                let missing = missing_receipt_fields(entry);
                incomplete.extend(missing.map(|m| format!("{id}:{line} missing [{m}]")));
            }
        }
    }

    if checked_logs == 0 {
        return ComplianceCheck::skip(
            name,
            "No `.pmat-work/<ID>/falsification.log` files to validate",
        );
    }
    if malformed.is_empty() && incomplete.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!(
                "{checked_logs} log(s), {checked_lines} inherited line(s) carry the 4-field shape"
            ),
        );
    }
    let mut msg = String::new();
    if !malformed.is_empty() {
        msg.push_str(&format!(
            "{} malformed JSONL line(s): {}\n",
            malformed.len(),
            malformed.join(", ")
        ));
    }
    if !incomplete.is_empty() {
        msg.push_str(&format!(
            "{} line(s) missing required fields: {}",
            incomplete.len(),
            incomplete.join("; ")
        ));
    }
    ComplianceCheck::fail(name, msg)
}

/// The names of the required fields that a log entry does not have.
fn missing_receipt_fields(entry: &serde_json::Value) -> Option<String> {
    let mut missing = vec!["yaml", "test_id", "status", "duration_ms"];
    missing.retain(|field| entry.get(field).is_none());
    (!missing.is_empty()).then(|| missing.join(", "))
}
