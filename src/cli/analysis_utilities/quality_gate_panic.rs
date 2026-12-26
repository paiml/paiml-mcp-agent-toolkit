// A check of the quality gate that crashes (#2780).
//
// Before, the crash ended pmat with code 101 and without a report, and the list
// `caught` that `--strict-exits` and the JSON output read was always empty.

/// `check_type` of the finding for a check that crashed.
pub(crate) const PANIC_CHECK_TYPE: &str = "panic";

/// The reason of `not_measured` for a check that crashed.
pub(crate) const CHECK_CRASHED: &str = "the check crashed; `caught` has the message";

/// Names one check, spelled as in `--checks`, that shall crash. The tests need it to
/// crash a check of the real program. It can only make a verdict worse.
const PLANT_PANIC_ENV: &str = "PMAT_PLANT_PANIC_IN_CHECK";

/// Run one check, and record its panic instead of passing it on. `None`: it crashed.
async fn catch_check<T>(
    check: &QualityCheckType,
    run: impl std::future::Future<Output = T>,
) -> Option<T> {
    let site = format!("quality-gate/{check}");
    crate::utils::verdict_hygiene::run_catching_panic_async(&site, async {
        if std::env::var(PLANT_PANIC_ENV).is_ok_and(|name| name == check.to_string()) {
            std::panic::panic_any(format!("planted by {PLANT_PANIC_ENV}"));
        }
        run.await
    })
    .await
}

/// The result of [`catch_check`] in the report. A check that crashed measured nothing, so
/// it is `not_measured`, and the gate does not pass.
fn settle_check(
    check: &QualityCheckType,
    path: &Path,
    outcome: Option<Result<()>>,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
) -> Result<()> {
    let Some(outcome) = outcome else {
        crate::status_eprintln!(" NOT MEASURED ({CHECK_CRASHED})");
        let name = match check {
            QualityCheckType::DeadCode => DEAD_CODE_CHECK.to_string(),
            _ => check.to_string(),
        };
        let row = UnmeasuredCheck {
            check: name,
            path: path.display().to_string(),
            reason: CHECK_CRASHED.to_string(),
        };
        violations.push(QualityViolation {
            check_type: PANIC_CHECK_TYPE.to_string(),
            severity: "error".to_string(),
            file: row.path.clone(),
            line: None,
            message: format!(
                "the check `{check}` crashed, so its result is unknown; this is a defect of pmat"
            ),
            details: None,
        });
        results.not_measured.push(row);
        return Ok(());
    };
    outcome
}

/// `--strict-exits` after the checks: a panic that was caught since the first look, in
/// [`validate_quality_gate_path`], counts too.
fn enforce_strict_exit_after_checks(project_path: &Path) -> Result<()> {
    use crate::utils::verdict_hygiene as hygiene;
    let could_not_tell = hygiene::collect_could_not_tell(project_path);
    hygiene::enforce_strict_exit(hygiene::strict_exits_enabled(), &could_not_tell)
}
