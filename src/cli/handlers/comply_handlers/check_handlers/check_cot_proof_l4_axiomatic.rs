// CB-1648 — L4 Axiomatic discharge bounded: every `Axiomatic` discharge in
// an L4+ ticket is backed by either a bound equation invariant (name match
// against `implements:` bindings) or a documented lemma (non-empty `reason`).
// Included from `check_cot_proof.rs` — do NOT add `use` imports or `#!` attributes here.

/// CB-1648 (L4): every `Axiomatic` discharge in an L4+ ticket's chain-of-
/// thought must be backed by one of:
///
/// * a bound equation invariant — the `Axiomatic` reason or lemma name
///   matches an `equation` declared in the ticket's `implements:` array
/// * a documented lemma — the `Axiomatic` object carries a non-empty
///   `reason` string (prose-level documentation is acceptable at L4; L5
///   adds the Lean mapping requirement via CB-1649).
///
/// An Axiomatic discharge with neither is an "unchecked axiom" — the step
/// asserts something without evidence, which is exactly what formal
/// verification claims are supposed to prevent.
///
/// # Skip semantics (tiered)
///
/// * no tickets                                 → Skip
/// * no L4+ ticket                              → Skip
/// * no L4+ step uses `Axiomatic` discharge     → Skip
///
/// # Fail
///
/// Any Axiomatic discharge lacks both a `reason` and a match against a
/// bound equation name.
pub(crate) fn check_l4_axiomatic_discharge_bounded(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1648: L4 Axiomatic Discharge Bounded";
    let mut contracts = load_contract_values(project_path);
    if contracts.is_empty() {
        return ComplianceCheck::skip(name, "No `.pmat-work/<ID>/contract.json` tickets present");
    }
    contracts.retain(|(_, contract)| parse_level(contract) >= 4);
    if contracts.is_empty() {
        return ComplianceCheck::skip(name, "No L4+ ticket present");
    }

    let mut checked = 0usize;
    let mut violations: Vec<String> = Vec::new();
    for (ticket, contract) in &contracts {
        for step in cot_steps(contract) {
            let Some(axiomatic) = step.get("discharged_by").and_then(|d| d.get("Axiomatic")) else {
                continue;
            };
            checked += 1;
            if !is_bounded(axiomatic, contract) {
                violations.push(format!(
                    "  {ticket}:{} Axiomatic discharge lacks `reason`/`lemma` and no bound equation match",
                    step_id(step)
                ));
            }
        }
    }

    if checked == 0 {
        return ComplianceCheck::skip(
            name,
            format!(
                "No L4+ step uses `Axiomatic` discharge ({} eligible)",
                contracts.len()
            ),
        );
    }
    if !violations.is_empty() {
        let what = "unchecked Axiomatic discharge(s) in L4+ ticket(s)";
        return ComplianceCheck::fail(name, listed_first_five(&violations, what));
    }
    ComplianceCheck::pass(
        name,
        format!("{checked} Axiomatic discharge(s) in L4+ ticket(s) are bounded"),
    )
}

/// Whether the discharge gives a reason or a lemma.
///
/// An empty one is bounded only if the ticket implements an equation without a name:
/// nothing else is contained in an empty text.
fn is_bounded(axiomatic: &Value, contract: &Value) -> bool {
    let is_given = |key: &str| !axiomatic[key].as_str().unwrap_or("").trim().is_empty();
    let equations = contract["implements"].as_array().into_iter().flatten();
    let mut names = equations.filter_map(|binding| binding["equation"].as_str());
    is_given("reason") || is_given("lemma") || names.any(str::is_empty)
}
