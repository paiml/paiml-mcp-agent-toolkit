// CB-1605 Kani Harness Execution — included from check_binding_scope.rs.
// Do NOT add `use` imports or `#!` attributes here.

/// Parse a kani-report.json into a map of harness-name → success bool.
///
/// Accepts two shapes the Component 29 runner is likely to emit:
///
/// 1. `harnesses: [{name, success}]` — canonical
/// 2. `results:   [{name, success}]` — alternate naming
///
/// For each item, `success` may be a bool OR a status string (`"proved"`,
/// `"failed"`, etc.) so this reader coerces to bool conservatively.
fn parse_kani_harness_results(contents: &str) -> Option<Vec<(String, bool)>> {
    let v: serde_json::Value = serde_json::from_str(contents).ok()?;
    let array = v
        .get("harnesses")
        .or_else(|| v.get("results"))
        .and_then(|v| v.as_array())?;
    let mut out = Vec::new();
    for item in array {
        let Some(name) = item.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        // Prefer `success: bool`; fall back to `status: "proved"` ≈ true.
        let success = if let Some(b) = item.get("success").and_then(|v| v.as_bool()) {
            b
        } else if let Some(s) = item.get("status").and_then(|v| v.as_str()) {
            matches!(s, "proved" | "success" | "pass" | "passed")
        } else {
            false
        };
        out.push((name.to_string(), success));
    }
    Some(out)
}

/// CB-1605 (L4): when a bound YAML declares `kani_harnesses[]`, every named
/// harness must appear in the ticket's `.pmat-work/<ID>/kani-report.json`
/// with a success result. This complements CB-1614's top-level report gate
/// with per-harness granularity.
///
/// Tiered skip semantics:
///   - no contracts with `implements:`                  → Skip
///   - no binding's YAML declares kani_harnesses[]      → Skip
///   - no eligible ticket has a kani-report.json yet    → Skip
///   - else                                             → Pass/Fail
pub(crate) fn check_binding_kani_harnesses(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1605: Kani Harness Execution";
    let contracts = load_active_contracts(project_path);
    if iter_bindings(&contracts).next().is_none() {
        return skip_no_bindings(name);
    }

    let mut bindings_with_harnesses = 0usize;
    let mut found = HarnessOutcomes::default();
    for (ticket, binding) in iter_bindings(&contracts) {
        let yaml = std::fs::read_to_string(project_path.join(&binding.file)).unwrap_or_default();
        let declared = yaml_lines::kani_harness_names(&yaml).unwrap_or_default();
        if declared.is_empty() {
            continue;
        }
        bindings_with_harnesses += 1;

        let report = project_path
            .join(".pmat-work")
            .join(ticket)
            .join("kani-report.json");
        // Without a report: in-progress L4 ticket — overall presence owned by CB-1614
        if report.exists() {
            found.add(&format!("{ticket} [{}]", binding.key()), &declared, &report);
        }
    }

    if bindings_with_harnesses == 0 {
        return ComplianceCheck::skip(name, "No bound YAML declares `kani_harnesses:`");
    }
    if found.reports_seen == 0 && found.malformed.is_empty() {
        return ComplianceCheck::skip(
            name,
            format!(
                "{bindings_with_harnesses} binding(s) declare kani_harnesses — no `.pmat-work/<ID>/kani-report.json` yet"
            ),
        );
    }

    let faults = [
        listed(
            &found.missing,
            "declared harness(es) absent from kani-report.json",
        ),
        listed(&found.failed, "harness(es) failed in kani-report.json"),
        listed(&found.malformed, "malformed kani-report.json file(s)"),
    ]
    .concat();
    if faults.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!(
                "{bindings_with_harnesses} binding(s) — all declared kani_harnesses succeeded in kani-report.json"
            ),
        );
    }
    ComplianceCheck::fail(name, faults)
}

/// What the Kani reports say about the declared harnesses.
#[derive(Default)]
struct HarnessOutcomes {
    reports_seen: usize,
    missing: Vec<String>,
    failed: Vec<String>,
    malformed: Vec<String>,
}

impl HarnessOutcomes {
    /// Compare the harnesses that one binding declares with its report.
    fn add(&mut self, owner: &str, declared: &[String], report: &Path) {
        let Ok(contents) = std::fs::read_to_string(report) else {
            let fault = format!("  {owner} unreadable kani-report.json");
            return self.malformed.push(fault);
        };
        let Some(results) = parse_kani_harness_results(&contents) else {
            let fault = format!("  {owner} kani-report.json missing `harnesses`/`results` array");
            return self.malformed.push(fault);
        };
        self.reports_seen += 1;

        for harness in declared {
            match results.iter().find(|(n, _)| n == harness) {
                None => self
                    .missing
                    .push(format!("  {owner} '{harness}' not in kani-report.json")),
                Some((_, false)) => self
                    .failed
                    .push(format!("  {owner} '{harness}' success=false")),
                Some((_, true)) => {}
            }
        }
    }
}
