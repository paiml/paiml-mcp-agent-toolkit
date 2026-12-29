// Work Falsification Unification — roster integrity checks.
//
// Included from `check_falsification_unification.rs` — do NOT add `use`
// imports or `#!` attributes here.
//
// Contains:
//   CB-1620 — check_inherited_roster_coverage (L1): every binding has
//             ProvableContract entries matching YAML falsification_tests[].
//   CB-1623 — check_no_duplicate_provable_entries (L3): no duplicate
//             (yaml_path, test_id) across a ticket's roster.
//   CB-1626 — check_test_id_exists_in_yaml (L1): referenced test_ids still
//             exist in the current YAML source.

// ─── CB-1620: Inherited roster coverage (WARN→FAIL on cutoff date) ───────────

/// End of the 30-day migration window defined by the spec
/// (§Migration: "CB-1620 enters warn mode for 30 days, then fail"). CB-1620
/// landed 2026-04-17, so the window closes 2026-05-17 — on or after that
/// date, missing inherited entries promote from Warn to Fail.
fn cb1620_fail_mode_cutoff() -> Date {
    Date::constant(2026, 5, 17)
}

/// Returns `(status, severity)` for a CB-1620 gap finding on `today`. Broken
/// out so tests can exercise both sides of the cutoff without tampering
/// with the system clock.
fn cb1620_gap_severity(today: Date) -> (CheckStatus, Severity) {
    if today >= cb1620_fail_mode_cutoff() {
        (CheckStatus::Fail, Severity::Error)
    } else {
        (CheckStatus::Warn, Severity::Warning)
    }
}

/// CB-1620 (L1): For every `ContractBinding`, the ticket's claim roster must
/// contain a matching `ProvableContract{}` entry for each test in the bound
/// YAML's `falsification_tests[]`. Missing entries surface as **warnings**
/// during the 30-day migration window (§Migration) so users have time to run
/// add them; on or after the
/// cutoff date the same missing entries become failures.
pub(crate) fn check_inherited_roster_coverage(project_path: &Path) -> ComplianceCheck {
    check_inherited_roster_coverage_at(
        project_path,
        Timestamp::now().to_zoned_datetime(TimeZone::UTC).date(),
    )
}

fn check_inherited_roster_coverage_at(project_path: &Path, today: Date) -> ComplianceCheck {
    let name = "CB-1620: Inherited Roster Coverage";
    let contracts = load_active_contracts(project_path);
    if contracts.iter().all(|c| c.implements.is_empty()) {
        return ComplianceCheck::skip(name, "No ticket has `implements:` bindings to enforce");
    }

    let gaps = tests_without_claim(project_path, &contracts);
    if gaps.tests.is_empty() {
        return ComplianceCheck::pass(
            name,
            "All bound tickets have inherited ProvableContract entries",
        );
    }

    let (status, severity) = cb1620_gap_severity(today);
    let cutoff = cb1620_fail_mode_cutoff();
    let window = if matches!(status, CheckStatus::Fail) {
        format!("Migration window closed on {cutoff}.")
    } else {
        format!("Migration window closes {cutoff}; this is a warning until then.")
    };
    ComplianceCheck {
        name: name.into(),
        status,
        message: format!(
            "{} inherited test(s) missing from roster (e.g. {}). Add a `ProvableContract` claim for each to the ticket's contract.json. {window}",
            gaps.tests.len(),
            gaps.preview(),
        ),
        severity,
    }
}

/// The falsification tests of bound YAML files that no claim of the ticket names.
struct UnclaimedTests {
    /// Bindings whose YAML declares falsification tests.
    checked_bindings: usize,
    tests: Vec<String>,
}

impl UnclaimedTests {
    /// The first five, and how many more there are.
    fn preview(&self) -> String {
        let shown = self.tests[..self.tests.len().min(5)].join(", ");
        match self.tests.len().saturating_sub(5) {
            0 => shown,
            more => format!("{shown}, +{more} more"),
        }
    }
}

fn tests_without_claim(project_path: &Path, contracts: &[WorkContract]) -> UnclaimedTests {
    let mut found = UnclaimedTests {
        checked_bindings: 0,
        tests: Vec::new(),
    };
    for c in contracts {
        let claims = provable_contract_entries(c);
        for binding in &c.implements {
            let yaml = std::fs::read_to_string(project_path.join(&binding.file));
            let declared = yaml_falsification_test_ids(&yaml.unwrap_or_default());
            found.checked_bindings += usize::from(!declared.is_empty());
            let is_claimed = |id: &String| {
                claims.iter().any(|(path, equation, test_id)| {
                    path == &binding.file && equation == &binding.equation && test_id == id
                })
            };
            let unclaimed = declared.iter().filter(|id| !is_claimed(id));
            found.tests.extend(unclaimed.map(|id| {
                format!(
                    "{} → {}/{}#{id}",
                    c.work_item_id, binding.contract, binding.equation
                )
            }));
        }
    }
    found
}

// ─── CB-1623: No duplicate (yaml_path, test_id) across a ticket's roster ─────

/// CB-1623 (L3): `FalsificationMethod::ProvableContract` entries with the
/// same `(yaml_path, test_id)` pair count as double-coverage and inflate
/// passing claim counts. The check walks every ticket's claim roster and
/// fails on the first duplicate found.
pub(crate) fn check_no_duplicate_provable_entries(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1623: No Duplicate ProvableContract Entries";
    let contracts = load_active_contracts(project_path);
    if !has_any_provable_contract_entries(&contracts) {
        return ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Skip,
            message: "No ProvableContract entries in any ticket yet".into(),
            severity: Severity::Info,
        };
    }
    let mut dupes: Vec<String> = Vec::new();
    for c in &contracts {
        let entries = provable_contract_entries(c);
        let mut seen: Vec<(PathBuf, String)> = Vec::new();
        for (path, _eq, test_id) in entries {
            let key = (path.clone(), test_id.clone());
            if seen.contains(&key) {
                dupes.push(format!(
                    "{} → {}#{}",
                    c.work_item_id,
                    path.display(),
                    test_id
                ));
            } else {
                seen.push(key);
            }
        }
    }
    if dupes.is_empty() {
        ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Pass,
            message: "No duplicate (yaml_path, test_id) pairs in any ticket roster".into(),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Fail,
            message: format!("Duplicate ProvableContract entries: {}", dupes.join("; ")),
            severity: Severity::Error,
        }
    }
}

// ─── CB-1626: Referenced test_id exists in YAML ──────────────────────────────

/// CB-1626 (L1): Each `ProvableContract.test_id` must exist in the bound
/// YAML's `falsification_tests[]` at scan time. A stale reference means the
/// YAML removed the test post-bind and the ticket's claim is unanchored.
pub(crate) fn check_test_id_exists_in_yaml(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1626: Referenced test_id Exists in YAML";
    let contracts = load_active_contracts(project_path);
    if !has_any_provable_contract_entries(&contracts) {
        return ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Skip,
            message: "No ProvableContract entries in any ticket yet".into(),
            severity: Severity::Info,
        };
    }
    let mut stale: Vec<String> = Vec::new();
    for c in &contracts {
        for (yaml_path, _eq, test_id) in provable_contract_entries(c) {
            let file = if yaml_path.is_absolute() {
                yaml_path.clone()
            } else {
                project_path.join(&yaml_path)
            };
            let Ok(yaml) = std::fs::read_to_string(&file) else {
                stale.push(format!(
                    "{} → {} (YAML missing)",
                    c.work_item_id,
                    yaml_path.display()
                ));
                continue;
            };
            let ids = yaml_falsification_test_ids(&yaml);
            if !ids.iter().any(|i| i == &test_id) {
                stale.push(format!(
                    "{} → {}#{}",
                    c.work_item_id,
                    yaml_path.display(),
                    test_id
                ));
            }
        }
    }
    if stale.is_empty() {
        ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Pass,
            message: "All referenced test_ids exist in their YAML sources".into(),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Fail,
            message: format!("Stale test_id references: {}", stale.join("; ")),
            severity: Severity::Error,
        }
    }
}
