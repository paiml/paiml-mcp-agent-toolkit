use super::*;

/// A unified diff that adds `count` lines to `file` in one hunk.
fn added_diff(file: &str, count: usize) -> String {
    let mut out = format!(
        "diff --git a/{file} b/{file}\n--- /dev/null\n+++ b/{file}\n@@ -0,0 +1,{count} @@\n"
    );
    for i in 0..count {
        out.push_str(&format!("+line {i}\n"));
    }
    out
}

#[test]
fn review_exits_2_on_unparseable_diff() {
    assert_eq!(
        evaluate(Ok("this is not a diff\n".into()), None)
            .verdict
            .exit_code(),
        2
    );
    assert_eq!(evaluate(Ok(String::new()), None).verdict.exit_code(), 2);
    assert_eq!(
        evaluate(Err("unknown commit: abc".into()), None)
            .verdict
            .exit_code(),
        2
    );
    assert!(parse_added_lines("@@ bogus @@\n").is_err());
    assert!(parse_added_lines("@@ -0,0 +1,1 @@\n+a\n+b\n").is_err());
}

#[test]
fn review_size_cap_200_passes_201_blocks() {
    let at_cap = evaluate(Ok(added_diff("src/lib.rs", 200)), None);
    assert_eq!(at_cap.verdict.exit_code(), 0);
    assert_eq!(at_cap.added_source_lines, 200);

    let over = evaluate(Ok(added_diff("src/lib.rs", 201)), None);
    assert_eq!(over.verdict.exit_code(), 1);
    assert_eq!(over.added_source_lines, 201);
    assert!(over
        .findings
        .iter()
        .any(|f| f.class == "size-cap" && f.blocking));
}

#[test]
fn review_added_test_lines_do_not_count() {
    for file in ["tests/big.rs", "src/parser_tests.rs", "src/tests.rs"] {
        let report = evaluate(Ok(added_diff(file, 300)), None);
        assert_eq!(report.verdict.exit_code(), 0, "{file}");
        assert_eq!(report.added_source_lines, 0, "{file}");
    }
}

#[test]
fn review_lockfile_and_data_table_lines_do_not_count() {
    let mut diff = String::new();
    for file in ["Cargo.lock", "data/rows.csv", "docs/guide.md"] {
        diff.push_str(&added_diff(file, 300));
    }
    let report = evaluate(Ok(diff), None);
    assert_eq!(report.verdict.exit_code(), 0);
    assert_eq!(report.added_source_lines, 0);
}

#[test]
fn review_deletions_do_not_count() {
    let mut diff = String::from(
        "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,300 +0,0 @@\n",
    );
    for i in 0..300 {
        diff.push_str(&format!("-old {i}\n"));
    }
    let report = evaluate(Ok(diff), None);
    assert_eq!(report.verdict.exit_code(), 0);
    assert_eq!(report.added_source_lines, 0);
}

#[test]
fn review_exempt_paths_table() {
    let cases = [
        ("src/cli/handlers/review_handler/mod.rs", false),
        ("src/lib.rs", false),
        ("src/contest.rs", false),
        ("src/latest.rs", false),
        ("Cargo.toml", false),
        ("tests/integration.rs", true),
        ("src/foo/tests/bar.rs", true),
        ("benches/speed.rs", true),
        ("fixtures/sample.rs", true),
        ("src/parser_tests.rs", true),
        ("src/parser_test.rs", true),
        ("src/test_parser.rs", true),
        ("src/review/tests.rs", true),
        ("Cargo.lock", true),
        ("web/package-lock.json", true),
        ("docs/table.tsv", true),
        ("data/rows.csv", true),
        ("data/app.json", true),
        ("docs/app.yaml", true),
        ("docs/app.yml", true),
        ("docs/guide.md", true),
        (".github/workflows/ci.yml", false),
        (".github/dependabot.yml", false),
        ("config/gate.toml", false),
        ("Makefile", false),
        ("scripts/release.sh", false),
        (".gitlab-ci.yml", false),
        ("tests/gate.toml", false),
        ("scripts/tests/run.sh", false),
        ("tests/helpers/setup.bash", false),
        ("tests/Makefile", false),
        (".buildkite/pipeline.yml", false),
        ("fleet/ci/run.yaml", false),
        ("azure-pipelines.yml", false),
        (".travis.yml", false),
        ("pkg/server_test.go", true),
        ("pkg/test_app.py", true),
        ("web/app.test.ts", true),
    ];
    for (path, exempt) in cases {
        assert_eq!(exempt_category(path).is_some(), exempt, "{path}");
    }
}

#[test]
fn review_report_counts_exempt_lines_by_category() {
    let diff = [
        added_diff("tests/a.rs", 10),
        added_diff("docs/b.md", 20),
        added_diff("data/c.csv", 30),
        added_diff("Cargo.lock", 40),
    ]
    .concat();
    let report = evaluate(Ok(diff), None);
    let md = render_md(&report);
    assert!(
        md.contains("exempt: {tests: 10, docs: 20, data: 30, lockfiles: 40}"),
        "{md}"
    );
    let json: serde_json::Value = serde_json::from_str(&render_json(&report)).unwrap_or_default();
    assert_eq!(json["exempt"]["tests"], 10, "{json}");
    assert_eq!(json["exempt"]["lockfiles"], 40, "{json}");
}

#[test]
fn review_test_named_file_without_tests_is_flagged() {
    let report = evaluate(Ok(added_diff("src/foo_tests.rs", 3)), None);
    assert_eq!(report.verdict.exit_code(), 0);
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.class == "test-named-no-tests"
                && !f.blocking
                && f.file == "src/foo_tests.rs"),
        "{report:?}"
    );
    let with_test = "diff --git a/src/foo_tests.rs b/src/foo_tests.rs\n--- /dev/null\n+++ b/src/foo_tests.rs\n@@ -0,0 +1,2 @@\n+#[test]\n+fn t() {}\n";
    let report = evaluate(Ok(with_test.to_string()), None);
    assert!(!report
        .findings
        .iter()
        .any(|f| f.class == "test-named-no-tests"));
    let attr = "diff --git a/src/bar_tests.rs b/src/bar_tests.rs\n--- /dev/null\n+++ b/src/bar_tests.rs\n@@ -0,0 +1,2 @@\n+#[tokio::test]\n+async fn t() {}\n";
    let report = evaluate(Ok(attr.to_string()), None);
    assert!(!report
        .findings
        .iter()
        .any(|f| f.class == "test-named-no-tests"));
}

#[test]
fn review_md_and_json_carry_verdict_and_count() {
    let report = evaluate(Ok(added_diff("src/lib.rs", 201)), Some(42));
    let md = render_md(&report);
    assert!(
        md.contains("verdict: blocked (1 of 1 checks ran: size-cap)"),
        "{md}"
    );
    assert!(md.contains("added non-test source lines: 201"), "{md}");
    assert!(md.contains("pr: #42"), "{md}");

    let json = render_json(&report);
    assert!(json.contains("\"verdict\":\"blocked\""), "{json}");
    assert!(json.contains("\"exit_code\":1"), "{json}");
    assert!(json.contains("\"added_source_lines\":201"), "{json}");
}

#[test]
fn review_report_names_checks_and_head() {
    let report = evaluate(Ok(added_diff("src/lib.rs", 1)), None);
    let md = render_md(&report);
    assert!(
        md.contains("verdict: pass (1 of 1 checks ran: size-cap)"),
        "{md}"
    );

    let json: serde_json::Value = serde_json::from_str(&render_json(&report)).unwrap_or_default();
    assert_eq!(json["schema_version"], 1, "{json}");
    assert_eq!(
        json["checks_run"],
        serde_json::json!(["size-cap"]),
        "{json}"
    );
    assert_eq!(json["checks_skipped"], serde_json::json!([]), "{json}");
    assert!(json.get("base").is_some(), "{json}");
    assert!(json.get("head").is_some(), "{json}");
    assert!(json.get("merge_base").is_some(), "{json}");
    assert!(json.get("elapsed_ms").is_some(), "{json}");
}

/// Trimmed stdout of git in `dir` when it succeeds, with a fixed test identity.
fn git_in(dir: &std::path::Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[test]
fn review_receipt_head_is_resolved_commit() {
    let dir = std::env::temp_dir().join(format!("pmat-review-receipt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let commit = |msg: &str| git_in(&dir, &["commit", "-q", "--allow-empty", "-m", msg]).is_some();
    assert!(git_in(&dir, &["init", "-q"]).is_some());
    assert!(commit("base"));
    assert!(std::fs::write(dir.join("a.rs"), "fn a() {}\n").is_ok());
    assert!(git_in(&dir, &["add", "a.rs"]).is_some());
    assert!(commit("head"));

    let head_sha = git_in(&dir, &["rev-parse", "HEAD^{commit}"]).unwrap_or_default();
    let base_sha = git_in(&dir, &["rev-parse", "HEAD~1^{commit}"]).unwrap_or_default();
    let report = review_in(&dir, "HEAD~1", "HEAD", None, 600);
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(report.verdict, Verdict::Pass, "{report:?}");
    assert_eq!(report.receipt.head.as_deref(), Some(head_sha.as_str()));
    assert_eq!(report.receipt.base.as_deref(), Some(base_sha.as_str()));
    assert_eq!(
        report.receipt.merge_base.as_deref(),
        Some(base_sha.as_str())
    );
    let json: serde_json::Value = serde_json::from_str(&render_json(&report)).unwrap_or_default();
    assert_eq!(json["head"], head_sha.as_str(), "{json}");
}

#[test]
fn review_parses_added_lines_with_new_side_numbers() {
    // Context line 5, then an added line 6 whose text starts with "++".
    let diff = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -5,1 +5,2 @@\n a\n+++x\n";
    let added = parse_added_lines(diff).unwrap_or_default();
    assert_eq!(
        added,
        vec![AddedLine {
            file: "src/a.rs".to_string(),
            line: 6,
            text: "++x".to_string(),
        }]
    );
}

#[test]
fn review_quoted_non_ascii_new_path_is_unquoted() {
    // git quotes paths with non-ASCII bytes (core.quotePath is true by default).
    // "tests/naïve.rs" is quoted as "b/tests/na\303\257ve.rs" with the quotes kept.
    let body: String = (0..300).map(|i| format!("+line {i}\n")).collect();
    let diff = format!(
        "diff --git \"a/tests/na\\303\\257ve.rs\" \"b/tests/na\\303\\257ve.rs\"\n--- \"a/tests/na\\303\\257ve.rs\"\n+++ \"b/tests/na\\303\\257ve.rs\"\n@@ -0,0 +1,300 @@\n{body}"
    );
    let added = parse_added_lines(&diff).unwrap_or_default();
    assert_eq!(added.len(), 300);
    assert!(added.iter().all(|l| l.file == "tests/na\u{ef}ve.rs"));
    assert_eq!(evaluate(Ok(diff), None).added_source_lines, 0);
}

#[test]
fn review_quoted_docs_path_keeps_data_table_exemption() {
    // "docs/café.md" is quoted by git; its extension must still read as md.
    let body: String = (0..300).map(|i| format!("+row {i}\n")).collect();
    let diff = format!(
        "diff --git \"a/docs/caf\\303\\251.md\" \"b/docs/caf\\303\\251.md\"\n--- \"a/docs/caf\\303\\251.md\"\n+++ \"b/docs/caf\\303\\251.md\"\n@@ -0,0 +1,300 @@\n{body}"
    );
    let report = evaluate(Ok(diff), None);
    assert_eq!(report.verdict.exit_code(), 0);
    assert_eq!(report.added_source_lines, 0);
}
