// Work Falsification Unification — CB-1621 expected-snapshot drift.
//
// Included from `check_falsification_unification.rs` — do NOT add `use`
// imports or `#!` attributes here.
//
// Contains:
//   CB-1621 — check_expected_snapshot_drift (L1): ProvableContract{expected}
//             snapshots must match current YAML scalar `expected:`.
//   Helpers — provable_contract_entries_with_expected,
//             yaml_expected_by_test_id, yaml_scalar_to_canonical_json.

// ─── CB-1621: Expected-snapshot drift ───────────────────────────────────────

/// CB-1621 (L1): `ProvableContract{expected}` snapshots taken at bind time
/// must match the current YAML's `expected:` field for that test. A
/// divergence is *silent* test-expectation drift — the test_id is stable,
/// the method executes the same code, but the asserted value changed.
///
/// # Schema
///
/// Snapshot: `ProvableContract.expected` — canonical JSON emitted by the
/// bind step. Today's writer may leave this empty; empty snapshots skip
/// per-entry (nothing to diff against).
///
/// Current value: line-scanned from the bound YAML's `falsification_tests:`
/// block. Only scalar shapes (bool, number, quoted/bare string, null) are
/// compared — inline mappings (`expected: {a: 1}`) and block scalars
/// (`expected: |\n  ...`) need a structural YAML parser and are silently
/// skipped until the pv-yaml-loader (Component 29) is in place.
///
/// # Skip semantics (tiered)
///
/// * no `.pmat-work/*/contract.json` tickets        → Skip
/// * no ticket has a ProvableContract entry with a
///   non-empty `expected` snapshot                  → Skip
/// * YAMLs exist but none declare scalar `expected:`
///   for any bound test_id                          → Skip
///
/// # Fail
///
/// * snapshot and current scalar decode to different JSON values
pub(crate) fn check_expected_snapshot_drift(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1621: Expected Snapshot Drift";
    let contracts = load_active_contracts(project_path);
    if contracts.is_empty() {
        return ComplianceCheck::skip(name, "No `.pmat-work/*/contract.json` tickets present");
    }

    let snapshots: Vec<_> = contracts
        .iter()
        .flat_map(|c| {
            let entries = provable_contract_entries_with_expected(c).into_iter();
            entries.map(move |entry| (&c.work_item_id, entry))
        })
        .filter(|(_, (_, _, _, snapshot))| !snapshot.trim().is_empty())
        .collect();
    if snapshots.is_empty() {
        return ComplianceCheck::skip(
            name,
            "No ProvableContract entry has a non-empty `expected` snapshot",
        );
    }

    let mut compared = 0usize;
    let mut drift: Vec<String> = Vec::new();
    for (id, (yaml, equation, test_id, snapshot)) in &snapshots {
        let body = std::fs::read_to_string(project_path.join(yaml)).unwrap_or_default();
        let Some(current) = yaml_expected_by_test_id(&body).remove(test_id) else {
            continue;
        };
        compared += 1;
        if !is_same_json(snapshot, &current) {
            drift.push(format!(
                "  {id} [{}/{equation}#{test_id}] expected drifted: {snapshot} → {current}",
                yaml.display()
            ));
        }
    }
    if compared == 0 {
        return ComplianceCheck::skip(
            name,
            "No bound YAML declares scalar `expected:` for any seeded test_id",
        );
    }
    if !drift.is_empty() {
        return ComplianceCheck::fail(name, listed(&drift, "expected snapshot drift(s)"));
    }
    ComplianceCheck::pass(
        name,
        format!("{compared} ProvableContract snapshot(s) match current YAML `expected:`"),
    )
}

/// Compares two texts as JSON, or as they are if one of them is not JSON.
fn is_same_json(a: &str, b: &str) -> bool {
    let parsed = |text: &str| serde_json::from_str::<serde_json::Value>(text);
    match (parsed(a), parsed(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Collect ProvableContract roster entries with their bind-time `expected`
/// snapshot. Sibling of `provable_contract_entries` — that helper drops
/// the snapshot for checks that only care about `(yaml, eq, test_id)`.
fn provable_contract_entries_with_expected(
    c: &WorkContract,
) -> Vec<(PathBuf, String, String, String)> {
    c.claims
        .iter()
        .filter_map(|claim| match &claim.falsification_method {
            FalsificationMethod::ProvableContract {
                yaml_path,
                equation,
                test_id,
                expected,
            } => Some((
                yaml_path.clone(),
                equation.clone(),
                test_id.clone(),
                expected.clone(),
            )),
            _ => None,
        })
        .collect()
}

/// Parse a YAML's top-level `falsification_tests:` block and return a
/// `{test_id → canonical-JSON expected}` map. Only scalar `expected:`
/// values are converted; inline mappings/sequences and block scalars are
/// silently skipped — they'd need a structural parser (Component 29
/// pv-yaml-loader) to round-trip safely.
fn yaml_expected_by_test_id(yaml: &str) -> std::collections::HashMap<String, String> {
    let tests = yaml_lines::list_items(yaml, "falsification_tests").unwrap_or_default();
    let expected = tests.iter().filter_map(|test| {
        let value = yaml_scalar_to_canonical_json(test.raw("expected")?)?;
        Some((test.text("id")?, value))
    });
    expected.collect()
}

/// Convert a YAML scalar to canonical JSON. Handles booleans, nulls,
/// integers/floats, quoted strings, and bare strings. Returns `None` for
/// complex shapes (inline mappings, sequences, block scalars) so callers
/// skip the entry instead of comparing wrong shapes.
fn yaml_scalar_to_canonical_json(raw: &str) -> Option<String> {
    let s = raw.trim();
    // Inline mapping / sequence / block scalar — bail.
    if s.is_empty() || s.starts_with(['{', '[', '|', '>']) {
        return None;
    }
    match s {
        "true" | "false" => return Some(s.to_string()),
        "null" | "~" => return Some("null".to_string()),
        _ => {}
    }
    if let Ok(n) = s.parse::<i64>() {
        return Some(n.to_string());
    }
    let number = s.parse::<f64>().ok();
    if let Some(json) = number.and_then(|n| serde_json::to_string(&n).ok()) {
        return Some(json);
    }
    let without = |quote: char| s.strip_prefix(quote).and_then(|s| s.strip_suffix(quote));
    serde_json::to_string(without('"').or_else(|| without('\'')).unwrap_or(s)).ok()
}
