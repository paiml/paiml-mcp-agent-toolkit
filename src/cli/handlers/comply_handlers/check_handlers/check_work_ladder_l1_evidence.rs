// CB-1612: L1 test evidence — `cargo test --lib` green recorded in the
// ticket's `verification-report.json`. Included into `check_work_ladder.rs`.

// ─── CB-161x check implementations (all active, skip-if-absent) ──────────────

/// CB-1612 (L3): L1 completion requires `cargo test --lib` green. Reads the
/// evidence that the planned `work verify` writes into each ticket's
/// `.pmat-work/<ID>/verification-report.json` under the `l1_test_evidence`
/// key. Accepted shapes (all case-insensitive on status strings):
///   • `"l1_test_evidence": true`                          → pass
///   • `"l1_test_evidence": {"success": true}`             → pass
///   • `"l1_test_evidence": {"exit_code": 0}`              → pass
///   • `"l1_test_evidence": {"status": "pass"|"passed"|"ok"|"success"}`
///     → pass
/// Anything else (false, non-zero exit, `status: fail` etc.) → fail.
///
/// Skip semantics (tiered):
///   • no tickets at all                             → Skip
///   • no ticket has `verification-report.json`      → Skip
///   • reports exist but none carry
///     `l1_test_evidence` (writer pending)           → Skip
///   • any report's `l1_test_evidence` shape
///     indicates failure                             → Fail
pub(crate) fn check_ladder_l1_test_evidence(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1612: L1 Test Evidence";
    let contracts = load_active_contracts(project_path);
    if contracts.is_empty() {
        return skip_no_contracts(name);
    }

    let mut any_report = false;
    let mut checked = 0usize;
    let mut failing: Vec<String> = Vec::new();
    for c in &contracts {
        let id = &c.work_item_id;
        let Some(report) = ticket_file(project_path, id, "verification-report.json") else {
            continue;
        };
        any_report = true;
        let report: serde_json::Value =
            serde_json::from_str(&report.unwrap_or_default()).unwrap_or_default();
        let Some(evidence) = report.get("l1_test_evidence") else {
            continue;
        };
        checked += 1;
        if let L1Outcome::Fail(reason) = evaluate_l1_evidence(evidence) {
            failing.push(format!("  {id} → {reason}"));
        }
    }

    if !failing.is_empty() {
        return ComplianceCheck::fail(name, listed(&failing, "ticket(s) failed L1 test evidence"));
    }
    if !any_report {
        return ComplianceCheck::skip(name, "No ticket has `verification-report.json`. pmat has no command that writes it yet");
    }
    if checked == 0 {
        return ComplianceCheck::skip(
            name,
            "No verification-report.json carries `l1_test_evidence` yet",
        );
    }
    ComplianceCheck::pass(
        name,
        format!("{checked} ticket(s) recorded green L1 test evidence"),
    )
}

enum L1Outcome {
    Pass,
    Fail(String),
}

fn evaluate_l1_evidence(v: &serde_json::Value) -> L1Outcome {
    let judged = |is_pass: bool, reason: String| match is_pass {
        true => L1Outcome::Pass,
        false => L1Outcome::Fail(reason),
    };
    // Boolean shorthand — `true` is pass, `false` is fail.
    if let Some(is_pass) = v.as_bool() {
        return judged(is_pass, "evidence=false".into());
    }
    if let Some(success) = v.get("success").and_then(|x| x.as_bool()) {
        return judged(success, "success=false".into());
    }
    if let Some(code) = v.get("exit_code").and_then(|x| x.as_i64()) {
        return judged(code == 0, format!("exit_code={code}"));
    }
    let Some(status) = text_of(v, "status") else {
        return L1Outcome::Fail("unrecognized evidence shape".into());
    };
    let lowered = status.to_ascii_lowercase();
    let is_pass = matches!(lowered.as_str(), "pass" | "passed" | "ok" | "success");
    judged(is_pass, format!("status={status}"))
}
