// CB-1614: L4 Kani evidence — every L4+ ticket must record a passing
// `kani-report.json`. Included into `check_work_ladder.rs`.

// ─── CB-1614: L4 Kani evidence ──────────────────────────────────────────────

/// CB-1614 (L4): every L4+ ticket must have `.pmat-work/<ID>/kani-report.json`
/// present, and that report must carry `success: true`. When Component 24
/// Kani runner lands, this check enforces that L4 claims have Kani backing.
///
/// Report schema (minimum): `{ "success": bool }` — extra fields ignored.
///
/// Skip semantics (tiered):
///   • no tickets at all                          → Skip
///   • no L4+ ticket on any active contract       → Skip
///   • L4+ tickets exist but none have a report   → Skip (runner not yet
///                                                   wired; in-progress
///                                                   tickets don't falsify)
///   • any L4+ report missing `success` key,
///     reports `success: false`, or is malformed  → Fail
pub(crate) fn check_ladder_l4_kani(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1614: L4 Kani Evidence";
    let mut contracts = load_active_contracts(project_path);
    if contracts.is_empty() {
        return skip_no_contracts(name);
    }
    contracts.retain(is_l4_or_higher);
    if contracts.is_empty() {
        return ComplianceCheck::skip(name, "No L4+ ticket present");
    }

    let problem_of = |report: &serde_json::Value| match report["success"].as_bool() {
        Some(true) => None,
        Some(false) => Some("success=false".to_string()),
        None => Some("(kani-report.json missing `success` field)".to_string()),
    };
    let (checked, failing) =
        judged_reports(project_path, &contracts, "kani-report.json", problem_of);
    if !failing.is_empty() {
        let what = "L4+ ticket(s) failed Kani evidence";
        return ComplianceCheck::fail(name, listed(&failing, what));
    }
    if checked == 0 {
        let eligible = contracts.len();
        let message = format!("No L4+ ticket has a `kani-report.json` yet ({eligible} eligible)");
        return ComplianceCheck::skip(name, message);
    }
    ComplianceCheck::pass(name, format!("{checked} L4+ Kani report(s) pass"))
}

/// Same whitespace-token shape as `is_l3_or_higher` — handles annotated
/// levels like `"L4 (kani_proof)"`.
fn is_l4_or_higher(contract: &WorkContract) -> bool {
    // Typed since MACS-004: annotated legacy variants ("L4 (kani_proof)")
    // are recovered by the migrating deserializer.
    contract.verification_level >= VerificationLevel::L4
}
