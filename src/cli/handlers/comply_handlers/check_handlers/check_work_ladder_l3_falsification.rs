// CB-1613: L3 falsification evidence — every line of every L3+ ticket's
// `falsification.log` must report `status: "pass"`. Included into
// `check_work_ladder.rs`.

// ─── CB-1613: L3 falsification evidence ──────────────────────────────────────

/// CB-1613 (L3): L3+ completion requires `.pmat-work/<ID>/falsification.log`
/// present, and every entry in that log must carry `status: "pass"`. Any
/// `fail`, `timeout`, or malformed status gate the ticket from claiming L3.
///
/// Skip semantics (tiered):
///   • no tickets at all                         → Skip
///   • no L3+ ticket on any active contract      → Skip
///   • L3+ tickets exist but none have a log yet → Skip (in-progress tickets
///                                                  haven't run falsification)
///   • any L3+ log has a non-pass entry OR is
///     malformed                                 → Fail
pub(crate) fn check_ladder_l3_falsification(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1613: L3 Falsification Evidence";
    let mut contracts = load_active_contracts(project_path);
    if contracts.is_empty() {
        return skip_no_contracts(name);
    }
    contracts.retain(is_l3_or_higher);
    if contracts.is_empty() {
        return ComplianceCheck::skip(name, "No L3+ ticket present");
    }

    let mut checked = 0usize;
    let mut failing: Vec<String> = Vec::new();
    for c in &contracts {
        let id = &c.work_item_id;
        match log_entries(project_path, id) {
            None => continue, // in-progress ticket — per-ticket skip
            Some(Err(_)) => failing.push(format!("  {id} (unreadable log)")),
            Some(Ok(entries)) => {
                let problems = entries.iter().filter_map(|(line, entry)| match entry {
                    None => Some(format!("  {id} line {line} (malformed JSON)")),
                    Some(entry) => Some(format!("  {id} {}", log_entry_problem(entry)?)),
                });
                failing.extend(problems);
            }
        }
        checked += 1;
    }

    if !failing.is_empty() {
        let what = "L3+ log entry/entries not passing";
        return ComplianceCheck::fail(name, listed(&failing, what));
    }
    if checked == 0 {
        return ComplianceCheck::skip(
            name,
            format!(
                "No L3+ ticket has a `falsification.log` yet ({} eligible)",
                contracts.len()
            ),
        );
    }
    ComplianceCheck::pass(
        name,
        format!("{checked} L3+ log(s) checked, all entries pass"),
    )
}

fn log_entry_problem(entry: &serde_json::Value) -> Option<String> {
    let status = text_of(entry, "status").unwrap_or("<missing>");
    let label = text_of(entry, "test_id").or_else(|| text_of(entry, "method"));
    let label = label.unwrap_or("?");
    (status != "pass").then(|| format!("entry '{label}' status={status}"))
}

/// Ticket strings are typed like `"L3"` or `"L4 (kani_proof)"` — take the
/// first whitespace-separated token so annotated variants parse too.
fn is_l3_or_higher(contract: &WorkContract) -> bool {
    // Typed since MACS-004 (annotated variants handled at deserialization).
    contract.verification_level >= VerificationLevel::L3
}
