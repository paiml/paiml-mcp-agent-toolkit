// CB-1606 Lean Theorem Linkage — included from check_binding_scope.rs.
// Do NOT add `use` imports or `#!` attributes here.

/// Scan a YAML for `lean_theorem:` block and return the status value if
/// present, else `None`. Recognizes nested form only — matching the shape
/// used by provable-contracts YAML files:
///
/// ```yaml
/// lean_theorem:
///   status: proved
///   name: rope_periodicity
/// ```
///
/// Quotes around the value are stripped. Case-insensitive comparison is
/// left to callers.
fn yaml_lean_theorem_status(yaml: &str) -> Option<String> {
    let lines = yaml_lines::code(yaml);
    let theorem = yaml_lines::block(&lines, 0, "lean_theorem")?;
    let mut values = theorem
        .iter()
        .filter_map(|line| line.trim().strip_prefix("status:"));
    values.find_map(yaml_lines::unquoted)
}

/// True if the loaded contract JSON references a BLOCK-ON-PROOF follow-up.
/// We deliberately match against the serialized JSON text — the schema
/// doesn't have a dedicated linked-tickets field yet, so any mention in
/// work_item_id, notes, oracle_context, chain_of_thought, clauses, or
/// references counts as a link. Case-insensitive.
fn contract_has_block_on_proof_link(project_path: &Path, ticket_id: &str) -> bool {
    let contract_path = project_path
        .join(".pmat-work")
        .join(ticket_id)
        .join("contract.json");
    let Ok(bytes) = std::fs::read(&contract_path) else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return false;
    };
    text.to_ascii_uppercase().contains("BLOCK-ON-PROOF")
}

/// CB-1606 (L5): for every binding whose YAML declares a `lean_theorem:`
/// block with a status other than `proved`, the owning ticket must
/// reference a `BLOCK-ON-PROOF` follow-up (somewhere in the contract.json
/// free text — the schema doesn't yet have a dedicated linked-tickets
/// field).
///
/// Tiered skip semantics:
///   - no `implements:` entries                  → Skip
///   - no bound YAML declares `lean_theorem:`    → Skip
///   - all Lean theorems are `status: proved`    → Pass (no stranding risk)
///   - else                                      → Pass/Fail per BLOCK-ON-PROOF
pub(crate) fn check_binding_lean_theorem(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1606: Lean Theorem Linkage";
    let contracts = load_active_contracts(project_path);
    if iter_bindings(&contracts).next().is_none() {
        return skip_no_bindings(name);
    }

    let mut with_lean = 0usize;
    let mut unproved = 0usize;
    let mut stranded: Vec<String> = Vec::new();
    for (id, binding) in iter_bindings(&contracts) {
        let yaml = std::fs::read_to_string(project_path.join(&binding.file)).unwrap_or_default();
        let Some(status) = yaml_lean_theorem_status(&yaml) else {
            continue;
        };
        with_lean += 1;
        if status.eq_ignore_ascii_case("proved") {
            continue;
        }
        unproved += 1;
        if !contract_has_block_on_proof_link(project_path, id) {
            stranded.push(format!(
                "  {id} [{}] lean_theorem.status='{status}' — no BLOCK-ON-PROOF follow-up referenced",
                binding.key()
            ));
        }
    }

    if with_lean == 0 {
        return ComplianceCheck::skip(name, "No bound YAML declares `lean_theorem:`");
    }
    if unproved == 0 {
        return ComplianceCheck::pass(
            name,
            format!("{with_lean} binding(s) have lean_theorem — all `status: proved`"),
        );
    }
    if stranded.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!("{unproved} unproved lean_theorem binding(s) all reference BLOCK-ON-PROOF follow-up"),
        );
    }
    let what = "unproved lean_theorem binding(s) stranded without BLOCK-ON-PROOF follow-up";
    ComplianceCheck::fail(name, listed(&stranded, what))
}
