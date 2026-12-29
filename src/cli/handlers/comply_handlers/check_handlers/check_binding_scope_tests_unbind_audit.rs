// Tests for CB-1602 unbind audit —
// included from check_binding_scope.rs.
// Do NOT add `use` imports or `#!` attributes here.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests_unbind_audit {
    use super::*;
    use tempfile::tempdir;

    // ── CB-1602 unbind audit tests ────────────────────────────────────────

    fn write_unbind_ledger(project: &Path, text: &str) {
        crate::test_support::write_work_file(project, "ledger", "unbinds.json", text);
    }

    #[test]
    fn unbind_audit_skips_when_ledger_missing() {
        let tmp = tempdir().unwrap();
        let r = check_binding_unbind_audit(tmp.path());
        assert_eq!(r.status, CheckStatus::Skip);
        assert!(r.message.contains("No unbind ledger"));
    }

    #[test]
    fn unbind_audit_passes_when_ledger_empty_array() {
        let tmp = tempdir().unwrap();
        write_unbind_ledger(tmp.path(), "[]");
        let r = check_binding_unbind_audit(tmp.path());
        assert_eq!(r.status, CheckStatus::Pass, "{}", r.message);
        assert!(r.message.contains("empty"));
    }

    #[test]
    fn unbind_audit_passes_when_all_have_debt_ticket() {
        let tmp = tempdir().unwrap();
        write_unbind_ledger(
            tmp.path(),
            r#"[
                {"ticket":"T-1","contract":"contracts/rope.yaml","debt_ticket":"DEBT-42"},
                {"ticket":"T-2","contract":"contracts/norm.yaml","debt_ticket":"DEBT-43"}
            ]"#,
        );
        let r = check_binding_unbind_audit(tmp.path());
        assert_eq!(r.status, CheckStatus::Pass, "{}", r.message);
        assert!(r.message.contains("2 unbind"));
    }

    #[test]
    fn unbind_audit_fails_on_missing_debt_ticket() {
        let tmp = tempdir().unwrap();
        write_unbind_ledger(
            tmp.path(),
            r#"[{"ticket":"T-1","contract":"contracts/rope.yaml"}]"#,
        );
        let r = check_binding_unbind_audit(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail);
        assert!(r.message.contains("T-1"));
        assert!(r.message.contains("debt_ticket"));
    }

    #[test]
    fn unbind_audit_fails_on_empty_debt_ticket() {
        let tmp = tempdir().unwrap();
        write_unbind_ledger(
            tmp.path(),
            r#"[{"ticket":"T-1","contract":"c","debt_ticket":"  "}]"#,
        );
        let r = check_binding_unbind_audit(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail);
        assert!(r.message.contains("T-1"));
    }

    fn check_unbind_audit_fails(body: &str, part: &str) {
        let tmp = tempdir().unwrap();
        write_unbind_ledger(tmp.path(), body);
        let r = check_binding_unbind_audit(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail);
        assert!(r.message.contains(part));
    }

    #[test]
    fn unbind_audit_fails_on_malformed_json() {
        check_unbind_audit_fails("not-json", "not valid JSON");
    }

    #[test]
    fn unbind_audit_fails_when_top_level_object() {
        check_unbind_audit_fails(r#"{"ticket":"T-1","debt_ticket":"DEBT-1"}"#, "JSON array");
    }

    #[test]
    fn unbind_audit_aggregates_multiple_failures() {
        let tmp = tempdir().unwrap();
        write_unbind_ledger(
            tmp.path(),
            r#"[
                {"ticket":"T-1","contract":"c"},
                {"ticket":"T-2","contract":"c","debt_ticket":"DEBT-2"},
                {"ticket":"T-3","contract":"c","debt_ticket":""}
            ]"#,
        );
        let r = check_binding_unbind_audit(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail);
        assert!(r.message.contains("2 unbind"));
        assert!(r.message.contains("T-1"));
        assert!(r.message.contains("T-3"));
        assert!(!r.message.contains("T-2 missing"));
    }
}
