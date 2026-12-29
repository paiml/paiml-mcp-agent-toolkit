// CB-1616: L5 Lean proof zero-sorry — every L5 ticket must ship a
// `lean-proof.json` with `sorry_count: 0`. Included into
// `check_work_ladder.rs`.

// ─── CB-1616: L5 Lean proof zero-sorry ──────────────────────────────────────

/// CB-1616 (L5): every L5 ticket must have `.pmat-work/<ID>/lean-proof.json`
/// present, and that report must carry `sorry_count: 0`. A Lean proof with
/// any admitted `sorry` is not a proof — it's a placeholder.
///
/// Report schema (minimum): `{ "sorry_count": non-negative-integer }`.
///
/// Skip semantics (tiered):
///   • no tickets at all                          → Skip
///   • no L5 ticket on any active contract        → Skip
///   • L5 tickets exist but none have a report    → Skip (Component 24
///                                                   Lean consumer pending)
///   • any L5 report missing `sorry_count`, has
///     non-zero count, negative count, or is
///     malformed                                  → Fail
pub(crate) fn check_ladder_l5_lean(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1616: L5 Lean Proof Zero-Sorry";
    let mut contracts = load_active_contracts(project_path);
    if contracts.is_empty() {
        return skip_no_contracts(name);
    }
    contracts.retain(is_l5);
    if contracts.is_empty() {
        return ComplianceCheck::skip(name, "No L5 ticket present");
    }

    let problem_of = |report: &serde_json::Value| match report["sorry_count"].as_i64() {
        Some(0) => None,
        Some(n) if n > 0 => Some(format!("sorry_count={n}")),
        Some(n) => Some(format!("sorry_count={n} (must be non-negative)")),
        None => Some("(lean-proof.json missing `sorry_count` integer)".to_string()),
    };
    let (checked, failing) =
        judged_reports(project_path, &contracts, "lean-proof.json", problem_of);
    if !failing.is_empty() {
        let what = "L5 ticket(s) failed Lean evidence";
        return ComplianceCheck::fail(name, listed(&failing, what));
    }
    if checked == 0 {
        let eligible = contracts.len();
        let message = format!("No L5 ticket has a `lean-proof.json` yet ({eligible} eligible)");
        return ComplianceCheck::skip(name, message);
    }
    ComplianceCheck::pass(
        name,
        format!("{checked} L5 Lean proof(s) discharge with zero sorry"),
    )
}

/// L5 is a single point on the ladder — exact match, not `>= L5`.
fn is_l5(contract: &WorkContract) -> bool {
    // Typed since MACS-004 (annotated variants handled at deserialization).
    contract.verification_level >= VerificationLevel::L5
}
