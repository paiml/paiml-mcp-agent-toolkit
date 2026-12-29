// Work Falsification Unification — CB-1627 post-bind YAML drift.
//
// Included from `check_falsification_unification.rs` — do NOT add `use`
// imports or `#!` attributes here.
//
// Contains:
//   CB-1627 — check_post_bind_yaml_drift (L3): warn when a bound YAML's
//             `falsification_tests[]` has grown since bind time.
//   is_inherited_receipt — shared helper used by CB-1625 and CB-1628 to
//             decide whether a log line is inherited (has `yaml`/`test_id`).

/// CB-1627 (L3): warn when the bound YAML's `falsification_tests[]` has
/// gained entries since bind time. The bind-time snapshot is implicit:
/// every `ProvableContract{ yaml_path, equation, test_id }` entry in the
/// ticket's claims roster was seeded *at bind time* from the YAML that
/// existed then. Any test_id currently in the YAML that is NOT in that
/// seeded roster is a post-bind addition — the contract owner should
/// re-bind (or explicitly opt out) to pick up the new coverage.
///
/// Result is always WARN — per spec §CB-1627 this is a drift signal, not
/// a hard failure. The ticket still completes; the warning surfaces the
/// missed coverage for the next planning cycle.
///
/// Skip semantics (tiered):
///   • no `.pmat-work/` directory                → Skip
///   • no ticket has `implements:` bindings      → Skip
///   • every binding's YAML is missing or has
///     no `falsification_tests[]`                → Skip
pub(crate) fn check_post_bind_yaml_drift(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1627: Post-bind YAML Drift";
    if !project_path.join(".pmat-work").exists() {
        return ComplianceCheck::skip(name, "No `.pmat-work/` directory");
    }
    let contracts = load_active_contracts(project_path);
    if contracts.is_empty() {
        return ComplianceCheck::skip(name, "No `.pmat-work/*/contract.json` tickets present");
    }
    if contracts.iter().all(|c| c.implements.is_empty()) {
        return ComplianceCheck::skip(name, "No ticket has `implements:` bindings");
    }

    let found = tests_without_claim(project_path, &contracts);
    if found.checked_bindings == 0 {
        return ComplianceCheck::skip(name, "No binding's YAML declares `falsification_tests[]`");
    }
    if found.tests.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!(
                "{} binding(s) checked, no post-bind YAML additions",
                found.checked_bindings
            ),
        );
    }
    ComplianceCheck::warn(
        name,
        format!(
            "{} new `falsification_tests[]` entry/entries post-bind — rebind or opt-out: {}",
            found.tests.len(),
            found.preview()
        ),
    )
}

/// Decide whether a log line is an inherited (ProvableContract) receipt.
/// Per spec §falsification.log, inherited lines carry a `yaml` key;
/// manual lines carry a `method` key instead. Only inherited lines are
/// subject to the 4-field shape requirement in CB-1628.
fn is_inherited_receipt(v: &serde_json::Value) -> bool {
    v.get("yaml").and_then(|y| y.as_str()).is_some()
        || v.get("test_id").and_then(|t| t.as_str()).is_some()
}
