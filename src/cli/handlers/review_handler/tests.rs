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
fn review_lockfile_lines_do_not_count() {
    let report = evaluate(Ok(added_diff("Cargo.lock", 300)), None);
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
        ("docs/table.tsv", false),
        ("data/rows.csv", false),
        ("config/app.json", false),
        ("config/app.yaml", false),
        ("config/app.yml", false),
        ("docs/guide.md", false),
        ("docs/.github/workflows/ci.yml", false),
        ("data/.buildkite/pipeline.yml", false),
        ("tests/azure-pipelines.yml", false),
        ("fixtures/fleet/ci/run.yaml", false),
        (".github/workflows/ci.yml", false),
        (".GITHUB/Workflows/ci.yml", false),
        (".github/dependabot.yml", false),
        (".circleci/config.yml", false),
        (".gitlab-ci.yml", false),
        (".travis.yml", false),
        ("Jenkinsfile", false),
        ("tests/helpers/setup.bash", false),
        ("tests/Makefile", false),
        ("tests/Makefile.inc", false),
        ("tests/.circleci/config.yml", false),
        ("tests/.gitlab-ci.yml", false),
        ("src/test.rs", true),
        ("go.sum", true),
        ("tests/SETUP.SH", false),
        ("tests/Setup.TOML", false),
        ("tests/run.BASH", false),
        ("tests/GNUmakefile", false),
        ("tests/.drone.yml", false),
        ("tests/bitbucket-pipelines.yml", false),
        ("tests/appveyor.yml", false),
        ("tests/cloudbuild.yaml", false),
        ("tests/.github/x.rs", false),
        ("tests/.GITHUB/Workflows/x.rs", false),
        ("tests/.buildkite/x.rs", false),
        ("tests/ci/x.rs", false),
        ("tests/.ci/x.rs", false),
        ("tests/workflows/x.rs", false),
        ("tests/.travis.yml", false),
        ("tests/Jenkinsfile", false),
        ("tests/Dockerfile", false),
        ("scripts/tests/run.sh", false),
    ];
    for (path, exempt) in cases {
        assert_eq!(is_exempt_path(path), exempt, "{path}");
    }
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
    let report = review_in(&dir, "HEAD~1", "HEAD", None, 600, None);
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
fn review_false_claim_blocks() {
    let diff = added_diff("src/lib.rs", 3);
    let report = evaluate_with_claims(Ok(diff), Some("adds test `foo`"), None);
    assert_eq!(report.verdict.exit_code(), 1);
    assert!(report
        .findings
        .iter()
        .any(|f| f.class == "claim-test-name" && f.blocking));
}

#[test]
fn review_unreadable_claims_file_exits_2() {
    let missing = std::path::Path::new("/nonexistent/pmat-review-claims.txt");
    assert_eq!(
        run_review("HEAD", "HEAD", None, "md", 300, Some(missing)),
        2
    );
}

#[test]
fn review_without_claims_file_reports_claim_check_skipped() {
    let report = evaluate_with_claims(Ok(added_diff("src/lib.rs", 3)), None, None);
    assert_eq!(report.verdict.exit_code(), 0);
    assert!(report
        .findings
        .iter()
        .any(|f| f.class == "claim-check-skipped" && !f.blocking));
}

#[test]
fn review_git_call_is_killed_at_the_budget() {
    let started = Instant::now();
    let deadline = started + std::time::Duration::from_millis(200);
    let result = run_until(
        std::process::Command::new("sleep").arg("30"),
        "sleep",
        deadline,
    );
    assert!(result.is_err(), "{result:?}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "a hung git call ran {:?} past a 200ms budget",
        started.elapsed()
    );
}

#[test]
fn review_size_cap_counts_the_branch_change_not_base_drift() {
    // The base removes a 300-line file after the branch point; the branch adds
    // one line. Only the merge-base diff sees the branch change alone.
    let dir = std::env::temp_dir().join(format!("pmat-review-mergebase-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(std::fs::create_dir_all(dir.join("src")).is_ok());
    assert!(git_in(&dir, &["init", "-q"]).is_some());
    let body: String = (0..300).map(|i| format!("fn l{i}() {{}}\n")).collect();
    assert!(std::fs::write(dir.join("src/old.rs"), body).is_ok());
    assert!(git_in(&dir, &["add", "src/old.rs"]).is_some());
    assert!(git_in(&dir, &["commit", "-q", "-m", "fork"]).is_some());
    let fork = git_in(&dir, &["rev-parse", "HEAD^{commit}"]).unwrap_or_default();
    assert!(git_in(&dir, &["checkout", "-q", "-b", "feature"]).is_some());
    assert!(std::fs::write(dir.join("src/lib.rs"), "fn a() {}\n").is_ok());
    assert!(git_in(&dir, &["add", "src/lib.rs"]).is_some());
    assert!(git_in(&dir, &["commit", "-q", "-m", "branch"]).is_some());
    let head = git_in(&dir, &["rev-parse", "HEAD^{commit}"]).unwrap_or_default();
    assert!(git_in(&dir, &["checkout", "-q", &fork]).is_some());
    assert!(git_in(&dir, &["rm", "-q", "src/old.rs"]).is_some());
    assert!(git_in(&dir, &["commit", "-q", "-m", "base drift"]).is_some());
    let base = git_in(&dir, &["rev-parse", "HEAD^{commit}"]).unwrap_or_default();

    let report = review_in(&dir, &base, &head, None, 600, None);
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(report.verdict, Verdict::Pass, "{report:?}");
    assert_eq!(report.added_source_lines, 1);
    assert_eq!(report.receipt.merge_base.as_deref(), Some(fork.as_str()));
}

#[test]
fn review_quoted_docs_path_counts() {
    // "docs/café.md" is quoted by git; with no data exemption it must count in full.
    let body: String = (0..300).map(|i| format!("+row {i}\n")).collect();
    let diff = format!(
        "diff --git \"a/docs/caf\\303\\251.md\" \"b/docs/caf\\303\\251.md\"\n--- \"a/docs/caf\\303\\251.md\"\n+++ \"b/docs/caf\\303\\251.md\"\n@@ -0,0 +1,300 @@\n{body}"
    );
    assert_eq!(evaluate(Ok(diff), None).added_source_lines, 300);
}

/// The size-cap finding's message, or an empty string when there is none.
fn size_cap_message(report: &Report) -> String {
    report
        .findings
        .iter()
        .find(|f| f.class == "size-cap")
        .map(|f| f.message.clone())
        .unwrap_or_default()
}

#[test]
fn review_md_prints_file_and_line() {
    let mut report = evaluate(Ok(added_diff("src/a.rs", 1)), None);
    report.findings.push(Finding {
        class: "claim-test-name",
        file: "src/a.rs".to_string(),
        line: 6,
        message: "claims test `foo`".to_string(),
        blocking: true,
    });
    let md = render_md(&report);
    assert!(md.contains("src/a.rs:6: claims test"), "{md}");

    // A finding that names no file prints no location: no ":0" anywhere.
    let capped = render_md(&evaluate(Ok(added_diff("src/lib.rs", 201)), None));
    assert!(
        capped.contains("- [blocking] size-cap: 201 added"),
        "{capped}"
    );
    assert!(!capped.contains(":0"), "{capped}");
}

#[test]
fn review_size_cap_names_largest_files() {
    // b.rs comes first in the diff, so only the sort can put a.rs first.
    let diff = format!(
        "{}{}",
        added_diff("src/b.rs", 60),
        added_diff("src/a.rs", 150)
    );
    let report = evaluate(Ok(diff), None);
    let message = size_cap_message(&report);
    let a = message.find("src/a.rs");
    let b = message.find("src/b.rs");
    assert!(a.is_some() && b.is_some() && a < b, "{message}");

    let json: serde_json::Value = serde_json::from_str(&render_json(&report)).unwrap_or_default();
    assert_eq!(
        json["by_file"],
        serde_json::json!([
            {"file": "src/a.rs", "added": 150},
            {"file": "src/b.rs", "added": 60}
        ]),
        "{json}"
    );
}

#[test]
fn review_size_cap_lists_five_largest_counted_files() {
    // Diff order is not size order. Exempt test lines and the sixth file stay out.
    let diff = [
        added_diff("src/e.rs", 5),
        added_diff("src/f.rs", 3),
        added_diff("src/d.rs", 5),
        added_diff("src/c.rs", 10),
        added_diff("src/b.rs", 60),
        added_diff("src/a.rs", 150),
        added_diff("tests/big.rs", 300),
    ]
    .concat();
    let report = evaluate(Ok(diff), None);
    let message = size_cap_message(&report);
    assert!(message.contains("largest files: src/a.rs (150), src/b.rs (60), src/c.rs (10), src/d.rs (5), src/e.rs (5)"), "{message}");
    assert!(
        !message.contains("src/f.rs") && !message.contains("big.rs"),
        "{message}"
    );

    let json: serde_json::Value = serde_json::from_str(&render_json(&report)).unwrap_or_default();
    assert_eq!(json["by_file"].as_array().map(Vec::len), Some(5), "{json}");
    assert_eq!(
        json["by_file"][4],
        serde_json::json!({"file": "src/e.rs", "added": 5}),
        "{json}"
    );
}

#[test]
fn review_report_counts_exempt_lines_by_category() {
    let diff = [
        added_diff("src/lib.rs", 10),
        added_diff("tests/big.rs", 300),
        added_diff("Cargo.lock", 40),
        added_diff("docs/guide.md", 5),
        added_diff(".github/workflows/ci.yml", 7),
    ]
    .concat();
    let report = evaluate(Ok(diff), None);

    // Docs and data are counted in full, so their exempt counts stay at zero.
    let md = render_md(&report);
    assert!(
        md.contains("exempt: {tests: 300, docs: 0, data: 0, lockfiles: 40}"),
        "{md}"
    );
    assert!(md.contains("added non-test source lines: 22"), "{md}");

    let json: serde_json::Value = serde_json::from_str(&render_json(&report)).unwrap_or_default();
    assert_eq!(
        json["exempt"],
        serde_json::json!({"tests": 300, "docs": 0, "data": 0, "lockfiles": 40}),
        "{json}"
    );
}

#[test]
fn review_test_named_file_without_tests_is_flagged() {
    let header = "diff --git a/src/parser_tests.rs b/src/parser_tests.rs\n--- /dev/null\n+++ b/src/parser_tests.rs\n";

    // A test-named file under src/ with no #[test] on its added lines: flagged, not blocking.
    let no_test_fn = format!("{header}@@ -0,0 +1,2 @@\n+fn helper() {{}}\n+fn other() {{}}\n");
    let report = evaluate(Ok(no_test_fn), None);
    assert_eq!(report.verdict.exit_code(), 0, "{report:?}");
    let flagged: Vec<&Finding> = report
        .findings
        .iter()
        .filter(|f| f.class == "test-file-without-tests")
        .collect();
    assert_eq!(flagged.len(), 1, "{report:?}");
    assert_eq!(flagged[0].file, "src/parser_tests.rs");
    assert!(!flagged[0].blocking, "{report:?}");

    // The same file with a #[test] on an added line is not flagged.
    let with_test = format!("{header}@@ -0,0 +1,2 @@\n+#[test]\n+fn parses() {{}}\n");
    let report = evaluate(Ok(with_test), None);
    assert!(
        !report
            .findings
            .iter()
            .any(|f| f.class == "test-file-without-tests"),
        "{report:?}"
    );

    // Files outside src/ are exempt by their directory, not their name: not flagged.
    let outside = added_diff("tests/x.rs", 3);
    let report = evaluate(Ok(outside), None);
    assert!(
        !report
            .findings
            .iter()
            .any(|f| f.class == "test-file-without-tests"),
        "{report:?}"
    );
}
