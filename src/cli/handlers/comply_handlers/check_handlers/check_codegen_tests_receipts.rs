// Tests for CB-1630 codegen-CLI-succeeds, CB-1635 binds_to modified, and
// CB-1636 macros-compile receipts.
// Included from check_codegen.rs — do NOT add `use` imports or `#!` attributes here.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests_receipts {
    use super::*;
    use tempfile::tempdir;

    // ── CB-1630 codegen-CLI-succeeds tests ───────────────────────────────

    fn write_codegen_receipt(project: &Path, text: &str) {
        crate::test_support::write_work_file(project, "codegen", "last-run.json", text);
    }

    #[test]
    fn cb1630_skips_when_codegen_dir_missing() {
        let tmp = tempdir().unwrap();
        let r = check_codegen_cli_succeeds(tmp.path());
        assert_eq!(r.status, CheckStatus::Skip);
        assert!(r.message.contains("No `.pmat-work/codegen/` directory"));
    }

    #[test]
    fn cb1630_skips_when_receipt_missing() {
        let tmp = tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join(".pmat-work").join("codegen")).unwrap();
        let r = check_codegen_cli_succeeds(tmp.path());
        assert_eq!(r.status, CheckStatus::Skip);
        assert!(r.message.contains("last-run.json"));
    }

    fn check_cb1630(body: &str) {
        let tmp = tempdir().unwrap();
        write_codegen_receipt(tmp.path(), body);
        let r = check_codegen_cli_succeeds(tmp.path());
        assert_eq!(r.status, CheckStatus::Pass, "{}", r.message);
    }

    #[test]
    fn cb1630_passes_on_success_true() {
        check_cb1630(r#"{"success": true}"#);
    }

    fn check_cb1630_fails_on(body: &str, part: &str) {
        let tmp = tempdir().unwrap();
        write_codegen_receipt(tmp.path(), body);
        let r = check_codegen_cli_succeeds(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail, "{}", r.message);
        assert!(r.message.contains(part));
    }

    #[test]
    fn cb1630_fails_on_success_false() {
        check_cb1630_fails_on(r#"{"success": false}"#, "success=false");
    }

    #[test]
    fn cb1630_passes_on_exit_code_zero() {
        check_cb1630(r#"{"exit_code": 0}"#);
    }

    #[test]
    fn cb1630_fails_on_exit_code_nonzero() {
        check_cb1630_fails_on(r#"{"exit_code": 1}"#, "exit_code=1");
    }

    #[test]
    fn cb1630_passes_on_status_pass() {
        check_cb1630(r#"{"status": "pass"}"#);
    }

    #[test]
    fn cb1630_passes_on_status_ok_or_success() {
        let tmp = tempdir().unwrap();
        write_codegen_receipt(tmp.path(), r#"{"status": "ok"}"#);
        let r1 = check_codegen_cli_succeeds(tmp.path());
        assert_eq!(r1.status, CheckStatus::Pass, "{}", r1.message);

        let tmp2 = tempdir().unwrap();
        write_codegen_receipt(tmp2.path(), r#"{"status": "success"}"#);
        let r2 = check_codegen_cli_succeeds(tmp2.path());
        assert_eq!(r2.status, CheckStatus::Pass, "{}", r2.message);
    }

    #[test]
    fn cb1630_fails_on_status_fail() {
        check_cb1630_fails_on(r#"{"status": "fail"}"#, "status=\"fail\"");
    }

    #[test]
    fn cb1630_skips_on_unknown_schema() {
        let tmp = tempdir().unwrap();
        write_codegen_receipt(tmp.path(), r#"{"unexpected_field": 42}"#);
        let r = check_codegen_cli_succeeds(tmp.path());
        assert_eq!(r.status, CheckStatus::Skip, "{}", r.message);
        assert!(r.message.contains("schema not settled"));
    }

    #[test]
    fn cb1630_fails_on_malformed_json() {
        check_cb1630_fails_on("not-json", "Malformed JSON");
    }

    #[test]
    fn cb1630_success_takes_precedence_over_exit_code() {
        // If both keys exist, `success` wins because it's the most explicit.
        check_cb1630(r#"{"success": true, "exit_code": 99}"#);
    }

    // ── CB-1635 binds_to-function-modified tests ─────────────────────────

    fn write_ticket_contract(project: &Path, ticket: &str, text: &str) {
        crate::test_support::write_work_file(project, ticket, "contract.json", text);
    }

    fn write_modified_files(project: &Path, ticket: &str, text: &str) {
        crate::test_support::write_work_file(project, ticket, "modified-files.json", text);
    }

    #[test]
    fn cb1635_resolves_binds_to_candidates() {
        let c = resolve_binds_to_candidates("crate::a::b::c::func");
        // Most specific first
        assert!(c[0] == "src/a/b/c.rs");
        assert!(c.iter().any(|s| s == "src/a/b/c/mod.rs"));
        assert!(c.iter().any(|s| s == "src/a/b.rs"));
        assert!(c.iter().any(|s| s == "src/a.rs"));
        assert!(c.iter().any(|s| s == "src/lib.rs"));
    }

    #[test]
    fn cb1635_resolves_bare_ident() {
        // `crate::func` has no module prefix — pop leaves parts empty,
        // so only crate-root fallbacks remain.
        let c = resolve_binds_to_candidates("crate::top_level_fn");
        assert!(c.iter().any(|s| s == "src/lib.rs"));
        assert!(c.iter().any(|s| s == "src/main.rs"));
    }

    #[test]
    fn cb1635_skips_when_no_work_dir() {
        let tmp = tempdir().unwrap();
        let r = check_binds_to_function_modified(tmp.path());
        assert_eq!(r.status, CheckStatus::Skip);
        assert!(r.message.contains("No `.pmat-work/`"));
    }

    fn check_cb1635_skips_when_no(body: &str, part: &str) {
        let tmp = tempdir().unwrap();
        write_ticket_contract(tmp.path(), "T-1", body);
        let r = check_binds_to_function_modified(tmp.path());
        assert_eq!(r.status, CheckStatus::Skip, "{}", r.message);
        assert!(r.message.contains(part));
    }

    #[test]
    fn cb1635_skips_when_no_ticket_has_binds_to() {
        check_cb1635_skips_when_no(
            r#"{"require":[{"id":"R1","expr":"x > 0"}]}"#,
            "No ticket has a clause with `binds_to`",
        );
    }

    #[test]
    fn cb1635_skips_when_no_modified_files_artifact() {
        // no modified-files.json
        check_cb1635_skips_when_no(
            r#"{"require":[{"id":"R1","binds_to":"crate::a::f"}]}"#,
            "modified-files.json",
        );
    }

    #[test]
    fn cb1635_passes_when_binds_to_matches_modified_file() {
        let tmp = tempdir().unwrap();
        write_ticket_contract(
            tmp.path(),
            "T-1",
            r#"{"require":[{"id":"R1","binds_to":"crate::a::b::f"}]}"#,
        );
        write_modified_files(
            tmp.path(),
            "T-1",
            r#"{"files":["src/a/b.rs","src/other.rs"]}"#,
        );
        let r = check_binds_to_function_modified(tmp.path());
        assert_eq!(r.status, CheckStatus::Pass, "{}", r.message);
    }

    #[test]
    fn cb1635_fails_when_binds_to_target_untouched() {
        let tmp = tempdir().unwrap();
        write_ticket_contract(
            tmp.path(),
            "T-1",
            r#"{"require":[{"id":"R1","binds_to":"crate::a::b::f"}]}"#,
        );
        write_modified_files(tmp.path(), "T-1", r#"{"files":["src/elsewhere.rs"]}"#);
        let r = check_binds_to_function_modified(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail, "{}", r.message);
        assert!(r.message.contains("T-1"));
        assert!(r.message.contains("R1"));
    }

    fn check_cb1635(body: &str, body_2: &str) {
        let tmp = tempdir().unwrap();
        write_ticket_contract(tmp.path(), "T-1", body);
        write_modified_files(tmp.path(), "T-1", body_2);
        let r = check_binds_to_function_modified(tmp.path());
        assert_eq!(r.status, CheckStatus::Pass, "{}", r.message);
    }

    #[test]
    fn cb1635_accepts_mod_rs_candidate() {
        // File is at src/a/b/mod.rs not src/a/b.rs — resolver should find it
        check_cb1635(
            r#"{"require":[{"id":"R1","binds_to":"crate::a::b::f"}]}"#,
            r#"{"files":["src/a/b/mod.rs"]}"#,
        );
    }

    #[test]
    fn cb1635_accepts_top_level_array_shape() {
        // Plain array shape
        check_cb1635(
            r#"{"require":[{"id":"R1","binds_to":"crate::a::f"}]}"#,
            r#"["src/a.rs"]"#,
        );
    }

    #[test]
    fn cb1635_accepts_modified_key_shape() {
        check_cb1635(
            r#"{"require":[{"id":"R1","binds_to":"crate::a::f"}]}"#,
            r#"{"modified":["src/a.rs"]}"#,
        );
    }

    #[test]
    fn cb1635_aggregates_across_clauses_and_tickets() {
        let tmp = tempdir().unwrap();
        // T-GOOD: binds_to target matches modified file
        write_ticket_contract(
            tmp.path(),
            "T-GOOD",
            r#"{"require":[{"id":"R1","binds_to":"crate::a::f"}]}"#,
        );
        write_modified_files(tmp.path(), "T-GOOD", r#"{"files":["src/a.rs"]}"#);

        // T-BAD: binds_to target untouched
        write_ticket_contract(
            tmp.path(),
            "T-BAD",
            r#"{"ensure":[{"id":"E1","binds_to":"crate::x::f"}]}"#,
        );
        write_modified_files(tmp.path(), "T-BAD", r#"{"files":["src/a.rs"]}"#);

        let r = check_binds_to_function_modified(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail, "{}", r.message);
        assert!(r.message.contains("T-BAD"));
        assert!(!r.message.contains("T-GOOD"), "{}", r.message);
    }

    #[test]
    fn cb1635_binds_to_in_ensure_and_invariant_sections() {
        check_cb1635(
            r#"{"ensure":[{"id":"E1","binds_to":"crate::a::f"}],"invariant":[{"id":"I1","binds_to":"crate::b::g"}]}"#,
            r#"{"files":["src/a.rs","src/b.rs"]}"#,
        );
    }

    // ── CB-1636 macros-compile tests ─────────────────────────────────────

    fn write_compile_status(project: &Path, text: &str) {
        crate::test_support::write_work_file(project, "codegen", "compile-status.json", text);
    }

    #[test]
    fn cb1636_skips_when_codegen_dir_missing() {
        let tmp = tempdir().unwrap();
        let r = check_macros_compile_debug_and_release(tmp.path());
        assert_eq!(r.status, CheckStatus::Skip);
        assert!(r.message.contains("No `.pmat-work/codegen/`"));
    }

    #[test]
    fn cb1636_skips_when_receipt_missing() {
        let tmp = tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join(".pmat-work").join("codegen")).unwrap();
        let r = check_macros_compile_debug_and_release(tmp.path());
        assert_eq!(r.status, CheckStatus::Skip);
        assert!(r.message.contains("compile-status.json"));
    }

    fn check_cb1636_passes_on(body: &str) {
        let tmp = tempdir().unwrap();
        write_compile_status(tmp.path(), body);
        let r = check_macros_compile_debug_and_release(tmp.path());
        assert_eq!(r.status, CheckStatus::Pass, "{}", r.message);
    }

    #[test]
    fn cb1636_passes_on_nested_object_both_success() {
        check_cb1636_passes_on(r#"{"debug":{"success":true},"release":{"success":true}}"#);
    }

    fn check_cb1636_fails(body: &str, part: &str) {
        let tmp = tempdir().unwrap();
        write_compile_status(tmp.path(), body);
        let r = check_macros_compile_debug_and_release(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail, "{}", r.message);
        assert!(r.message.contains(part));
    }

    #[test]
    fn cb1636_fails_when_debug_fails() {
        check_cb1636_fails(
            r#"{"debug":{"success":false},"release":{"success":true}}"#,
            "debug",
        );
    }

    #[test]
    fn cb1636_fails_when_release_fails() {
        check_cb1636_fails(
            r#"{"debug":{"success":true},"release":{"success":false}}"#,
            "release",
        );
    }

    #[test]
    fn cb1636_passes_on_exit_code_shape() {
        let tmp = tempdir().unwrap();
        write_compile_status(tmp.path(), r#"{"debug":0,"release":0}"#);
        let r = check_macros_compile_debug_and_release(tmp.path());
        assert_eq!(r.status, CheckStatus::Pass, "{}", r.message);
    }

    fn check_cb1636_fails_2(body: &str, part: &str) {
        let tmp = tempdir().unwrap();
        write_compile_status(tmp.path(), body);
        let r = check_macros_compile_debug_and_release(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail, "{}", r.message);
        assert!(r.message.contains("release"));
        assert!(r.message.contains(part));
    }

    #[test]
    fn cb1636_fails_on_nonzero_exit_code() {
        check_cb1636_fails_2(r#"{"debug":0,"release":1}"#, "exit_code=1");
    }

    #[test]
    fn cb1636_passes_on_flat_success_shape() {
        check_cb1636_passes_on(r#"{"debug_success":true,"release_success":true}"#);
    }

    #[test]
    fn cb1636_fails_on_flat_failure() {
        check_cb1636_fails(
            r#"{"debug_success":true,"release_success":false}"#,
            "release",
        );
    }

    #[test]
    fn cb1636_passes_on_status_strings() {
        check_cb1636_passes_on(r#"{"debug":{"status":"pass"},"release":{"status":"ok"}}"#);
    }

    #[test]
    fn cb1636_fails_when_missing_one_profile() {
        // release key is absent → "no evidence" for release → Fail because
        // we cannot attest to both profiles.
        check_cb1636_fails_2(r#"{"debug":{"success":true}}"#, "no evidence");
    }

    #[test]
    fn cb1636_skips_when_schema_unknown() {
        let tmp = tempdir().unwrap();
        write_compile_status(tmp.path(), r#"{"foo":1,"bar":2}"#);
        let r = check_macros_compile_debug_and_release(tmp.path());
        assert_eq!(r.status, CheckStatus::Skip, "{}", r.message);
        assert!(r.message.contains("schema not settled"));
    }

    #[test]
    fn cb1636_fails_on_malformed_json() {
        let tmp = tempdir().unwrap();
        write_compile_status(tmp.path(), "definitely-not-json");
        let r = check_macros_compile_debug_and_release(tmp.path());
        assert_eq!(r.status, CheckStatus::Fail, "{}", r.message);
        assert!(r.message.contains("Malformed JSON"));
    }
}
