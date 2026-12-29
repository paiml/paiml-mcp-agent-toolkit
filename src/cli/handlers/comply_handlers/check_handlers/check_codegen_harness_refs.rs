// CB-1639: every declared Kani harness body references the generated contract
// macros for its ticket.
// Included from check_codegen.rs — do NOT add `use` imports or `#!` attributes here.

/// CB-1639 (L4+): every `kani_harnesses[]` entry in an L4+ ticket's bound
/// YAML must be backed by a harness function body that references the
/// generated contract macros. An "orphaned" harness — a `#[kani::proof]`
/// function that doesn't invoke any generated `contracts::work::<ID>`
/// macros — proves nothing about the ticket's contract and is the exact
/// failure mode this gate catches.
///
/// Detection is file-level: the file declaring `fn <harness_name>` must
/// also contain one of the expected macro references (module path or
/// attribute). Function-level precision lands once Component 30 codegen
/// settles on stable macro naming.
///
/// # Accepted references
///
/// * `contracts::work::<ticket_id>` (module path, ticket id verbatim)
/// * `contracts::work::<TICKET_ID_with_underscores>` (Rust module naming)
/// * `#[pmat_work_contract(id = "<ticket_id>")]` (attribute form)
///
/// # Skip semantics (tiered)
///
/// * `.pmat-work/` absent                             → Skip
/// * no `.pmat-work/<ID>/contract.json` tickets       → Skip
/// * no ticket targets L4 or higher                   → Skip
/// * no L4+ ticket has `implements:` bindings         → Skip
/// * no L4+ bound YAML declares `kani_harnesses:`     → Skip
/// * no declared harness has a `fn <name>` body in
///   `kani/`, `tests/`, `harnesses/`, or `src/`       → Skip (Kani integration pending)
///
/// # Pass
///
/// Every found harness body lives in a file that references the ticket's
/// generated contract macros.
///
/// # Fail
///
/// Any found harness body lives in a file that does NOT reference the
/// ticket's generated contract macros (the orphan case).
pub(crate) fn check_kani_harness_macro_reference(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1639: Kani Harnesses Reference Generated Macros";
    let contracts = match ticket_contracts(project_path) {
        Ok(contracts) => contracts,
        Err(reason) => return ComplianceCheck::skip(name, reason),
    };
    let l4: Vec<_> = contracts
        .iter()
        .filter(|(_, contract)| contract_level_at_least(contract, 4))
        .collect();
    if l4.is_empty() {
        return ComplianceCheck::skip(name, "No ticket targets L4 or higher");
    }

    let bindings: Vec<(&str, &serde_json::Value)> = l4
        .iter()
        .flat_map(|(ticket, contract)| {
            let implements = contract.get("implements").and_then(|v| v.as_array());
            let implements = implements.into_iter().flatten();
            implements.map(move |binding| (ticket.as_str(), binding))
        })
        .collect();
    if bindings.is_empty() {
        return ComplianceCheck::skip(name, "No L4+ ticket has `implements:` bindings");
    }

    let harnesses: Vec<(&str, String)> = bindings
        .iter()
        .flat_map(|(ticket, binding)| {
            let names = harnesses_of_binding(project_path, binding).into_iter();
            names.map(move |harness| (*ticket, harness))
        })
        .collect();
    if harnesses.is_empty() {
        return ComplianceCheck::skip(name, "No L4+ bound YAML declares `kani_harnesses:`");
    }

    let bodies: Vec<(&str, &str, PathBuf)> = harnesses
        .iter()
        .filter_map(|(ticket, harness)| {
            let body = find_file_declaring_harness(project_path, harness)?;
            Some((*ticket, harness.as_str(), body))
        })
        .collect();
    if bodies.is_empty() {
        return ComplianceCheck::skip(
            name,
            "No declared harness has a `fn <name>` body in `kani/`, `tests/`, `harnesses/`, or `src/` — Kani integration pending",
        );
    }

    let violations: Vec<String> = bodies
        .iter()
        .filter(|(ticket, _, body)| {
            let text = std::fs::read_to_string(body);
            text.is_ok_and(|text| !file_references_generated_macros(&text, ticket))
        })
        .map(|(ticket, harness, body)| {
            let relative = body.strip_prefix(project_path).unwrap_or(body).display();
            format!(
                "  {ticket} harness `{harness}` in {relative} — no reference to `contracts::work::{ticket}` or `#[pmat_work_contract(id = \"{ticket}\")]`"
            )
        })
        .collect();
    if !violations.is_empty() {
        return ComplianceCheck::fail(
            name,
            listed_first_five(
                &violations,
                "Kani harness(es) do not reference generated contract macros",
            ),
        );
    }
    ComplianceCheck::pass(
        name,
        format!(
            "{} Kani harness body(ies) reference generated contract macros",
            bodies.len()
        ),
    )
}

/// The Kani harnesses that the YAML of a binding declares.
fn harnesses_of_binding(project_path: &Path, binding: &serde_json::Value) -> Vec<String> {
    let file = binding.get("file").and_then(|v| v.as_str());
    let yaml = file.and_then(|file| std::fs::read_to_string(project_path.join(file)).ok());
    yaml.and_then(|yaml| yaml_lines::kani_harness_names(&yaml))
        .unwrap_or_default()
}

/// Walk `kani/`, `tests/`, `harnesses/`, `src/` (in that order) and return
/// the first `.rs` file whose text contains `fn <harness_name>`. Returns
/// `None` when no candidate file is found — caller treats that as "Kani
/// integration pending".
fn find_file_declaring_harness(project_path: &Path, harness_name: &str) -> Option<PathBuf> {
    let pattern = format!("fn {}", harness_name);
    for root in ["kani", "tests", "harnesses", "src"] {
        let root_path = project_path.join(root);
        if !root_path.exists() {
            continue;
        }
        for entry in WalkDir::new(&root_path).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            if text.contains(&pattern) {
                return Some(path.to_path_buf());
            }
        }
    }
    None
}

/// Return true iff `text` references the generated contract macros for
/// `ticket_id`. Accepts the verbatim ticket id, the underscored form
/// (`PMAT-200` → `PMAT_200`), or the attribute form
/// `#[pmat_work_contract(id = "<ticket_id>")]`.
fn file_references_generated_macros(text: &str, ticket_id: &str) -> bool {
    let underscored = ticket_id.replace('-', "_");
    if text.contains(&format!("contracts::work::{}", ticket_id)) {
        return true;
    }
    if text.contains(&format!("contracts::work::{}", underscored)) {
        return true;
    }
    if text.contains(&format!("id = \"{}\"", ticket_id)) {
        return true;
    }
    false
}
