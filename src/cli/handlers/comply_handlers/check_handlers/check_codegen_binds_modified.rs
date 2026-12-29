// CB-1635: `binds_to` path points at a file modified by the ticket.
// Included from check_codegen.rs — do NOT add `use` imports or `#!` attributes here.

pub(crate) fn check_binds_to_function_modified(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1635: binds_to Function Actually Modified";
    let mut bound = match ticket_contracts(project_path) {
        Ok(contracts) => contracts,
        Err(reason) => return ComplianceCheck::skip(name, reason),
    };
    bound.retain(|(_, contract)| iter_clauses(contract).any(|c| binds_to(c).is_some()));
    if bound.is_empty() {
        return ComplianceCheck::skip(name, "No ticket has a clause with `binds_to`");
    }

    let mut evaluated = 0usize;
    let mut violations: Vec<String> = Vec::new();
    for (ticket, contract) in &bound {
        let Some(modified) = load_modified_files(project_path, ticket) else {
            continue;
        };
        evaluated += 1;
        for clause in iter_clauses(contract) {
            let Some(target) = binds_to(clause) else {
                continue;
            };
            let candidates = resolve_binds_to_candidates(target);
            if !candidates.iter().any(|c| modified.contains(c)) {
                violations.push(format!(
                    "  {ticket}#{} → {target} (tried: {})",
                    clause_id(clause),
                    candidates.join(", ")
                ));
            }
        }
    }
    if evaluated == 0 {
        return ComplianceCheck::skip(
            name,
            "No `.pmat-work/<ID>/modified-files.json` — work CLI has not emitted diff receipts yet",
        );
    }
    if !violations.is_empty() {
        let what = "`binds_to` clause(s) target files the ticket did not modify";
        return ComplianceCheck::fail(name, listed_first_five(&violations, what));
    }
    ComplianceCheck::pass(
        name,
        format!("{evaluated} ticket(s): every `binds_to` target appears in modified files"),
    )
}

fn binds_to(clause: &serde_json::Value) -> Option<&str> {
    clause.get("binds_to").and_then(|v| v.as_str())
}

fn clause_id(clause: &serde_json::Value) -> &str {
    let id = clause.get("id").and_then(|v| v.as_str());
    id.unwrap_or("<unknown>")
}
