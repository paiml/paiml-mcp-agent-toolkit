// Work Falsification Unification — CB-1629 L4 timeout gate.
//
// Included from `check_falsification_unification.rs` — do NOT add `use`
// imports or `#!` attributes here.
//
// Contains:
//   is_l4_or_higher — level parser helper.
//   CB-1629 — check_l4_timeout_gate (L4): L4+ tickets must not record any
//             `status: "timeout"` line in their falsification.log.

/// Return true if a ticket's declared `verification_level` parses to L4+.
/// Ticket strings are typed like `"L3"` or `"L4 (kani_proof)"` — we take
/// the first whitespace-separated token so annotated variants parse too.
fn is_l4_or_higher(contract: &WorkContract) -> bool {
    // Typed since MACS-004: annotated legacy variants ("L4 (kani_proof)")
    // are recovered by the migrating deserializer.
    contract.verification_level >= VerificationLevel::L4
}

/// CB-1629 (L4): an L4+ ticket's `falsification.log` must not record any
/// `status: "timeout"` line. L4 correctness depends on completed Kani
/// verification; a timed-out Kani harness is indistinguishable from an
/// unbounded counterexample and must not be claimed as passed.
///
/// Skip-if-absent: no L4+ ticket with a log → skip overall. Manual-source
/// timeouts also fail (the timeout semantics are level-gated, not
/// source-gated: an L4 ticket cannot admit timeouts of any kind).
pub(crate) fn check_l4_timeout_gate(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1629: L4 Timeout Gate";
    let mut contracts = load_active_contracts(project_path);
    contracts.retain(is_l4_or_higher);
    let mut timeouts: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for c in &contracts {
        let id = &c.work_item_id;
        let Some(Ok(entries)) = log_entries(project_path, id) else {
            continue;
        };
        checked += 1;
        let entries = entries
            .iter()
            .filter_map(|(line, entry)| Some((line, entry.as_ref()?)));
        let is_timeout = |entry: &serde_json::Value| {
            text_of(entry, "status").is_some_and(|status| status.eq_ignore_ascii_case("timeout"))
        };
        for (line, entry) in entries.filter(|(_, entry)| is_timeout(entry)) {
            let label = entry.get("test_id").or_else(|| entry.get("method"));
            let label = label.and_then(|label| label.as_str()).unwrap_or("?");
            timeouts.push(format!("{id}:{line} ({label})"));
        }
    }

    if checked == 0 {
        return ComplianceCheck::skip(name, "No L4+ ticket has a `falsification.log` to check");
    }
    if timeouts.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!("{checked} L4+ ticket(s): no timeouts recorded"),
        );
    }
    ComplianceCheck::fail(
        name,
        format!(
            "{} timeout(s) in L4+ ticket log(s) — Kani-adjacent flakes defeat the level: {}",
            timeouts.len(),
            timeouts.join(", ")
        ),
    )
}
