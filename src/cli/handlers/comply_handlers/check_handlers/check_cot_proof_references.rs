// CB-1640 — Assumption references resolve to prior steps, bound equation
// names, or axiomatic discharge (exact-string fallback per spec §Chain
// Integrity Rule when semantic-search vocabulary is absent).
// Included from `check_cot_proof.rs` — do NOT add `use` imports or `#!` attributes here.

// ─── CB-1640 — Assumption references resolve ────────────────────────────────

/// Collect every identifier an assumption can legitimately reference in a
/// single contract: prior step ids, prior implication predicates/exprs, and
/// the equation names of any declared `implements:` bindings. The check
/// consults this set per-step; references not in it become violations.
fn resolvable_references(contract: &Value, up_to_step_index: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let steps = cot_steps(contract);
    for prior in steps.iter().take(up_to_step_index) {
        if let Some(id) = prior.get("id").and_then(|v| v.as_str()) {
            out.push(id.to_string());
        }
        if let Some(pred) = prior
            .get("implication")
            .and_then(|i| i.get("predicate"))
            .and_then(|v| v.as_str())
        {
            out.push(pred.to_string());
        }
        if let Some(expr) = prior
            .get("implication")
            .and_then(|i| i.get("expr"))
            .and_then(|v| v.as_str())
        {
            out.push(expr.to_string());
        }
    }
    if let Some(implements) = contract.get("implements").and_then(|v| v.as_array()) {
        for binding in implements {
            if let Some(eq) = binding.get("equation").and_then(|v| v.as_str()) {
                out.push(eq.to_string());
            }
        }
    }
    out
}

/// A reference resolves if (a) a step with `discharged_by.Axiomatic` is
/// self-discharging regardless of its references (spec §Chain Integrity
/// Rule — "axiomatic discharge with explicit reason"), or (b) the string
/// appears in the resolvable set via exact match — the spec's mandated
/// fallback when the TF-IDF semantic-search vocabulary is unavailable.
fn is_axiomatic(step: &Value) -> bool {
    step.get("discharged_by")
        .and_then(|d| d.get("Axiomatic"))
        .is_some()
}

pub(crate) fn check_assumption_references_resolve(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1640: Assumption References Resolve";
    let contracts = load_contract_values(project_path);

    let mut unmatched: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for (ticket, contract) in &contracts {
        for (idx, step) in cot_steps(contract).iter().enumerate() {
            let references = assumption_references(step);
            checked += references.len();
            let resolvable = resolvable_references(contract, idx);
            let unresolved = references
                .into_iter()
                .filter(|reference| !resolvable.iter().any(|r| r == reference));
            unmatched.extend(
                unresolved
                    .map(|reference| format!("{ticket}:{} -> \"{reference}\"", step_id(step))),
            );
        }
    }

    // MACS-008: the typed chain checker adds what Value introspection cannot
    // see — discharge cycles and duplicate step ids (the graph must be a
    // DAG). unresolved-ref and undischarged stay owned by the reference loop
    // above / `pmat work cot check`, whose resolution semantics are broader
    // (implication predicates and exprs also discharge).
    for (ticket, contract) in &contracts {
        let steps = crate::models::work_cot::parse_steps(contract);
        if !steps.iter().any(|s| s.structured) {
            continue;
        }
        let violations = crate::models::work_cot::check_chain(&steps).into_iter();
        for violation in violations.filter(|v| matches!(v.kind.as_str(), "cycle" | "duplicate-id"))
        {
            checked += 1;
            unmatched.push(format!("{ticket}: {violation}"));
        }
    }

    if checked == 0 {
        ComplianceCheck::skip(name, "No structured CoT assumption references to resolve")
    } else if unmatched.is_empty() {
        ComplianceCheck::pass(
            name,
            format!("{checked} assumption reference(s) resolve; discharge graph is a DAG"),
        )
    } else {
        ComplianceCheck::fail(
            name,
            format!(
                "{} unmatched assumption reference(s): {}",
                unmatched.len(),
                unmatched.join(", ")
            ),
        )
    }
}

/// What the assumption of a structured step refers to. An axiom needs no support.
fn assumption_references(step: &Value) -> Vec<&str> {
    if !is_structured(step) || is_axiomatic(step) {
        return Vec::new();
    }
    let references = step.get("assumption").and_then(|a| a.get("references"));
    let references = references.and_then(|r| r.as_array()).into_iter().flatten();
    references.filter_map(|r| r.as_str()).collect()
}
