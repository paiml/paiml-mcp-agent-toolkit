// CB-1615: Kani harness SHA drift — bind-time harness hash snapshot must
// match the current YAML's per-harness `sha:` fields. Included into
// `check_work_ladder.rs`.

/// CB-1615 (L4): Kani harness hash in ticket must match harness hash in YAML
/// at bind time — catches post-bind drift where a harness body is edited
/// without re-binding the ticket.
///
/// # Schema
///
/// Bind-time snapshot lives at `.pmat-work/<ID>/kani-harness-shas.json`.
/// Component 27's planned `work bind` is expected to emit it; this check
/// tolerates two shapes until the writer converges:
///
/// ```json
/// { "harnesses": [ { "name": "verify_foo", "sha": "abc…" } ] }
/// ```
///
/// ```json
/// { "harnesses": { "verify_foo": "abc…" } }
/// ```
///
/// Current harness hash is read from the bound YAML's `kani_harnesses:`
/// block, accepting object-form entries with `sha:` siblings:
///
/// ```yaml
/// kani_harnesses:
///   - name: verify_foo
///     sha: abc…
/// ```
///
/// # Skip semantics (tiered)
///
/// * no `.pmat-work/` tickets                       → Skip
/// * no L4+ ticket on any active contract           → Skip
/// * no L4+ ticket has `implements:` bindings       → Skip
/// * no L4+ ticket has a snapshot file yet          → Skip (Component 27 bind writer pending)
/// * snapshot(s) present but all empty              → Skip
///
/// # Fail
///
/// * snapshot present, harness present in snapshot but removed from the
///   current YAML, OR sha values disagree
pub(crate) fn check_ladder_kani_harness_sha(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1615: Kani Harness SHA";
    let contracts = load_active_contracts(project_path);
    if contracts.is_empty() {
        return skip_no_contracts(name);
    }
    let l4_plus: Vec<&WorkContract> = contracts.iter().filter(|c| is_l4_or_higher(c)).collect();
    if l4_plus.is_empty() {
        return ComplianceCheck::skip(name, "No L4+ ticket present");
    }
    let mut with_bindings = l4_plus;
    with_bindings.retain(|c| !c.implements.is_empty());
    if with_bindings.is_empty() {
        return ComplianceCheck::skip(name, "No L4+ ticket has `implements:` bindings");
    }

    let snapshots: Vec<(&WorkContract, std::path::PathBuf)> = with_bindings
        .iter()
        .map(|c| {
            let ticket = project_path.join(".pmat-work").join(&c.work_item_id);
            (*c, ticket.join("kani-harness-shas.json"))
        })
        .filter(|(_, snapshot)| snapshot.exists())
        .collect();
    if snapshots.is_empty() {
        return ComplianceCheck::skip(
            name,
            format!(
                "No L4+ ticket has `kani-harness-shas.json` yet ({} eligible)",
                with_bindings.len()
            ),
        );
    }

    let mut checked_tickets = 0usize;
    let mut drift: Vec<String> = Vec::new();
    for (c, path) in &snapshots {
        match kani_sha_snapshot(path) {
            Err(fault) => drift.push(format!("  {} ({fault})", c.work_item_id)),
            Ok(snapshot) if snapshot.is_empty() => {}
            Ok(snapshot) => {
                checked_tickets += 1;
                drift.extend(kani_sha_drift(project_path, c, &snapshot));
            }
        }
    }

    if !drift.is_empty() {
        return ComplianceCheck::fail(name, listed(&drift, "Kani harness SHA drift(s)"));
    }
    if checked_tickets == 0 {
        return ComplianceCheck::skip(name, "Bind-time snapshot(s) found but all empty");
    }
    ComplianceCheck::pass(
        name,
        format!("{checked_tickets} ticket(s) — Kani harness SHAs match bind-time snapshot"),
    )
}

/// The SHA of each harness at bind time, or what is wrong with the snapshot.
fn kani_sha_snapshot(
    path: &Path,
) -> Result<std::collections::HashMap<String, String>, &'static str> {
    let body = std::fs::read_to_string(path).map_err(|_| "unreadable kani-harness-shas.json")?;
    parse_kani_harness_sha_snapshot(&body).ok_or("malformed kani-harness-shas.json")
}

/// One line for each harness of the snapshot that is gone or has another SHA.
fn kani_sha_drift(
    project_path: &Path,
    c: &WorkContract,
    snapshot: &std::collections::HashMap<String, String>,
) -> Vec<String> {
    // A harness name may be scoped to a specific binding. It is gone only if
    // no binding's YAML declares it.
    let mut current = std::collections::HashMap::new();
    for binding in &c.implements {
        let yaml = std::fs::read_to_string(project_path.join(&binding.file)).unwrap_or_default();
        for (harness, sha) in yaml_kani_harness_shas(&yaml).unwrap_or_default() {
            current.insert(harness, (sha, binding));
        }
    }

    let mut drift = Vec::new();
    for (harness, sha) in snapshot {
        match current.get(harness) {
            None => drift.push(format!(
                "  {} harness `{harness}` absent from any bound YAML (removed post-bind)",
                c.work_item_id
            )),
            Some((now, binding)) if now != sha => drift.push(format!(
                "  {} [{}/{}] harness `{harness}` SHA drifted: {}… → {}…",
                c.work_item_id,
                binding.contract,
                binding.equation,
                sha.chars().take(8).collect::<String>(),
                now.chars().take(8).collect::<String>()
            )),
            Some(_) => {}
        }
    }
    drift
}

/// Parse `.pmat-work/<ID>/kani-harness-shas.json`. Accepts either an array
/// of `{name, sha}` objects or a `{<name>: <sha>}` mapping under the
/// top-level `harnesses` key. Returns `None` on schema mismatch; empty on
/// present-but-empty.
fn parse_kani_harness_sha_snapshot(
    contents: &str,
) -> Option<std::collections::HashMap<String, String>> {
    let snapshot: serde_json::Value = serde_json::from_str(contents).ok()?;
    let harnesses = snapshot.get("harnesses")?;
    let pairs: Vec<(&str, &str)> = if let Some(list) = harnesses.as_array() {
        let pairs = list
            .iter()
            .map(|h| Some((text_of(h, "name")?, text_of(h, "sha")?)));
        pairs.flatten().collect()
    } else {
        let map = harnesses.as_object()?.iter();
        map.filter_map(|(name, sha)| Some((name.as_str(), sha.as_str()?)))
            .collect()
    };
    let is_complete = |(name, sha): &(&str, &str)| !name.is_empty() && !sha.is_empty();
    let complete = pairs.into_iter().filter(is_complete);
    Some(
        complete
            .map(|(name, sha)| (name.to_string(), sha.to_string()))
            .collect(),
    )
}

/// Scan a YAML's top-level `kani_harnesses:` block and extract
/// `{name → sha}` pairs where the list item is an object carrying both a
/// `name:` and a `sha:` key. String-form entries (`- verify_foo`) and
/// object-form entries without a `sha:` sibling are silently skipped —
/// they don't participate in drift detection because there is no bind-
/// time hash to compare against.
///
/// Returns `None` when no `kani_harnesses:` key is present at all (caller
/// skips the binding). An empty map means the section exists but declares
/// no shas.
fn yaml_kani_harness_shas(content: &str) -> Option<std::collections::HashMap<String, String>> {
    let harnesses = yaml_lines::list_items(content, "kani_harnesses")?;
    let shas = harnesses
        .iter()
        .filter_map(|harness| Some((harness.text("name")?, harness.text("sha")?)));
    Some(shas.collect())
}
