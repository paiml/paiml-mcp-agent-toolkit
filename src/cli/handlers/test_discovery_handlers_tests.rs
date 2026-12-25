#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_categorize_failure_timeout() {
        let category = categorize_failure("test timed out after 60 seconds");
        assert_eq!(category, FailureCategory::Timeout);

        let category = categorize_failure("Timeout waiting for response");
        assert_eq!(category, FailureCategory::Timeout);
    }

    #[test]
    fn test_categorize_failure_compile_error() {
        let category = categorize_failure("failed to compile: unresolved import `foo`");
        assert_eq!(category, FailureCategory::CompileError);

        let category = categorize_failure("error: unresolved import `bar::baz`");
        assert_eq!(category, FailureCategory::CompileError);
    }

    #[test]
    fn test_categorize_failure_runtime_error() {
        let category = categorize_failure("thread 'main' panicked at 'oops'");
        assert_eq!(category, FailureCategory::RuntimeError);

        let category = categorize_failure("thread panicked while executing test");
        assert_eq!(category, FailureCategory::RuntimeError);
    }

    #[test]
    fn test_categorize_failure_assertion() {
        let category = categorize_failure("assertion failed: expected 1, got 2");
        assert_eq!(category, FailureCategory::AssertionFailure);

        let category = categorize_failure("expected value to be true");
        assert_eq!(category, FailureCategory::AssertionFailure);
    }

    #[test]
    fn test_categorize_failure_unknown() {
        let category = categorize_failure("something weird happened");
        assert_eq!(category, FailureCategory::Unknown);
    }

    #[test]
    fn test_extract_pattern_panic() {
        let pattern = extract_pattern("thread 'test' panicked at 'message here'\nmore stuff");
        assert_eq!(pattern, "panicked at 'message here'");
    }

    #[test]
    fn test_extract_pattern_assertion() {
        let pattern = extract_pattern("assertion failed: x != y");
        assert_eq!(pattern, "assertion failed");
    }

    #[test]
    fn test_extract_pattern_timeout() {
        let pattern = extract_pattern("test timed out after 60s");
        assert_eq!(pattern, "test timeout");
    }

    #[test]
    fn test_extract_pattern_default() {
        let pattern = extract_pattern("some random error message that is quite long");
        assert_eq!(pattern, "some random error message that is quite long");
    }

    #[test]
    fn test_extract_number_passed() {
        let line = "test result: ok. 42 passed; 3 failed; 10 ignored; 5 filtered out";
        assert_eq!(extract_number(line, "passed"), Some(42));
    }

    #[test]
    fn test_extract_number_failed() {
        let line = "test result: ok. 42 passed; 3 failed; 10 ignored; 5 filtered out";
        assert_eq!(extract_number(line, "failed"), Some(3));
    }

    #[test]
    fn test_extract_number_ignored() {
        let line = "test result: ok. 42 passed; 3 failed; 10 ignored; 5 filtered out";
        assert_eq!(extract_number(line, "ignored"), Some(10));
    }

    #[test]
    fn test_extract_number_not_found() {
        let line = "no numbers here";
        assert_eq!(extract_number(line, "passed"), None);
    }

    #[test]
    fn test_parse_test_summary() {
        let stdout = "test result: ok. 100 passed; 5 failed; 20 ignored; 10 filtered out\n\
                      running 0 tests\n\
                      test result: ok. 1 passed; 0 failed; 2 ignored; 0 filtered out";
        assert_eq!(parse_test_summary(stdout, ""), (101, 5, 22));
    }

    #[test]
    fn test_verify_needs_a_complete_test_run() {
        use std::process::Command;
        let exit = |code: &str| Command::new("sh").args(["-c", code]).status().expect("sh");
        let (ok, failed) = (exit("exit 0"), exit("exit 101"));
        let summary = "test result: ok. 3 passed; 0 failed; 0 ignored; 0 filtered out";
        let none = "test result: ok. 0 passed; 0 failed; 0 ignored; 0 filtered out";

        check_all_tests_ran(&ok, summary, "").expect("all passed");
        check_all_tests_ran(&failed, "", "error: could not compile").expect_err("not built");
        check_all_tests_ran(&failed, summary, "signal: 11").expect_err("one program crashed");
        check_all_tests_ran(&ok, none, "").expect_err("no tests");
    }

    #[test]
    fn test_categorize_failures_groups() {
        let failures = vec![
            TestFailure {
                name: "test1".to_string(),
                file: PathBuf::from("test.rs"),
                line: Some(10),
                reason: "test timed out".to_string(),
                category: FailureCategory::Timeout,
                duration_ms: Some(60000),
            },
            TestFailure {
                name: "test2".to_string(),
                file: PathBuf::from("test.rs"),
                line: Some(20),
                reason: "test timed out".to_string(),
                category: FailureCategory::Timeout,
                duration_ms: Some(60000),
            },
            TestFailure {
                name: "test3".to_string(),
                file: PathBuf::from("test.rs"),
                line: Some(30),
                reason: "assertion failed".to_string(),
                category: FailureCategory::AssertionFailure,
                duration_ms: Some(100),
            },
        ];

        let groups = categorize_failures(&failures);

        // Should have 2 groups: timeout and assertion
        assert_eq!(groups.len(), 2);

        // Find timeout group
        let timeout_group = groups.iter().find(|g| g.root_cause.contains("Timeout"));
        assert!(timeout_group.is_some());
        assert_eq!(timeout_group.unwrap().tests.len(), 2);

        // Find assertion group
        let assertion_group = groups.iter().find(|g| g.root_cause.contains("Assertion"));
        assert!(assertion_group.is_some());
        assert_eq!(assertion_group.unwrap().tests.len(), 1);
    }

    #[test]
    fn test_failure_group_priority() {
        let failures = vec![TestFailure {
            name: "test1".to_string(),
            file: PathBuf::from("test.rs"),
            line: Some(10),
            reason: "assertion failed".to_string(),
            category: FailureCategory::AssertionFailure,
            duration_ms: None,
        }];

        let groups = categorize_failures(&failures);
        assert_eq!(groups.len(), 1);
        // Assertion failures should be priority 1 (fix now)
        assert_eq!(groups[0].priority, 1);
    }

    #[test]
    fn test_discovery_report_serialization() {
        let report = DiscoveryReport {
            total_tests: 100,
            failures: 5,
            test_failures: vec![],
            timestamp: "2025-01-01T00:00:00Z".to_string(),
            command: "cargo test".to_string(),
        };

        let json = serde_json::to_string(&report).unwrap();
        let parsed: DiscoveryReport = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.total_tests, 100);
        assert_eq!(parsed.failures, 5);
    }

    #[test]
    fn test_categorization_report_serialization() {
        let report = CategorizationReport {
            total_failures: 10,
            groups: vec![],
            timestamp: "2025-01-01T00:00:00Z".to_string(),
        };

        let json = serde_json::to_string(&report).unwrap();
        let parsed: CategorizationReport = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.total_failures, 10);
    }

    // Phase 5: CreateTickets tests (V2 feature)

    /// Without a repository, and when GitHub refused every issue, this passed.
    #[cfg(unix)]
    #[tokio::test]
    async fn issues_that_were_not_created_are_a_failure() {
        let folder = tempfile::tempdir().expect("folder");
        let input = folder.path().join("categories.json");
        let group = |cause: &str| {
            format!("{{\"root_cause\":\"{cause}\",\"ignore_reason\":\"\",\"priority\":1,\"tests\":[]}}")
        };
        let groups = format!("{},{}", group("Timeout"), group("Panic"));
        let report = format!("{{\"total_failures\":2,\"groups\":[{groups}],\"timestamp\":\"\"}}");
        std::fs::write(&input, report).expect("write");

        let refuse = |_: &str| Command::new("false");
        let result = handle_create_tickets(&input, true, None, None, None, &refuse).await;
        let error = result.expect_err("no repository");
        assert_eq!(crate::cli_exit::code_for(&error) as i32, 2, "{error}");

        // GH-2734: `gh` refuses, and the command has to fail.
        let result = handle_create_tickets(&input, true, None, Some("o/r"), None, &refuse).await;
        let error = result.expect_err("refused").to_string();
        assert_eq!(error, "2 of 2 issues were not created");
        let accept = |_: &str| Command::new("true");
        let result = handle_create_tickets(&input, true, None, Some("o/r"), None, &accept).await;
        assert!(result.is_ok(), "{result:?}");
        let result = handle_create_tickets(&input, false, None, Some("o/r"), None, &refuse).await;
        assert!(result.is_ok(), "a dry run asks nobody: {result:?}");
    }

    #[test]
    fn test_generate_issue_templates_creates_tickets() {
        let report = CategorizationReport {
            total_failures: 5,
            groups: vec![FailureGroup {
                root_cause: "Timeout: slow tests".to_string(),
                ignore_reason: "GH-98: Slow test".to_string(),
                priority: 3,
                tests: vec![
                    TestFailure {
                        name: "test_slow_1".to_string(),
                        file: PathBuf::from("test.rs"),
                        line: Some(10),
                        reason: "timed out".to_string(),
                        category: FailureCategory::Timeout,
                        duration_ms: Some(60000),
                    },
                    TestFailure {
                        name: "test_slow_2".to_string(),
                        file: PathBuf::from("test.rs"),
                        line: Some(20),
                        reason: "timed out".to_string(),
                        category: FailureCategory::Timeout,
                        duration_ms: Some(60000),
                    },
                ],
            }],
            timestamp: "2025-01-01T00:00:00Z".to_string(),
        };

        let tickets = generate_issue_templates(&report, None);

        assert_eq!(tickets.len(), 1);
        assert!(tickets[0].title.contains("Timeout"));
        assert_eq!(tickets[0].test_count, 2);
        assert!(tickets[0].body.contains("test_slow_1"));
        assert!(tickets[0].body.contains("test_slow_2"));
    }

    #[test]
    fn test_generate_issue_templates_applies_labels() {
        let report = CategorizationReport {
            total_failures: 1,
            groups: vec![FailureGroup {
                root_cause: "Assertion failure".to_string(),
                ignore_reason: "Fix needed".to_string(),
                priority: 1,
                tests: vec![TestFailure {
                    name: "test_assert".to_string(),
                    file: PathBuf::from("test.rs"),
                    line: None,
                    reason: "assertion failed".to_string(),
                    category: FailureCategory::AssertionFailure,
                    duration_ms: None,
                }],
            }],
            timestamp: "2025-01-01T00:00:00Z".to_string(),
        };

        let custom_labels = vec!["bug".to_string(), "urgent".to_string()];
        let tickets = generate_issue_templates(&report, Some(custom_labels));

        assert!(tickets[0].labels.contains(&"test-quality".to_string()));
        assert!(tickets[0].labels.contains(&"bug".to_string()));
        assert!(tickets[0].labels.contains(&"urgent".to_string()));
        assert!(tickets[0].labels.contains(&"priority-1".to_string()));
    }

    #[test]
    fn test_generate_issue_templates_limits_test_list() {
        let tests: Vec<TestFailure> = (0..30)
            .map(|i| TestFailure {
                name: format!("test_{}", i),
                file: PathBuf::from("test.rs"),
                line: Some(i as u32),
                reason: "failed".to_string(),
                category: FailureCategory::Unknown,
                duration_ms: None,
            })
            .collect();

        let report = CategorizationReport {
            total_failures: 30,
            groups: vec![FailureGroup {
                root_cause: "Many failures".to_string(),
                ignore_reason: "Investigate".to_string(),
                priority: 4,
                tests,
            }],
            timestamp: "2025-01-01T00:00:00Z".to_string(),
        };

        let tickets = generate_issue_templates(&report, None);

        // Should limit to 20 tests in body
        assert!(tickets[0].body.contains("test_0"));
        assert!(tickets[0].body.contains("test_19"));
        assert!(!tickets[0].body.contains("test_20")); // This one should be cut off
        assert!(tickets[0].body.contains("... and 10 more tests"));
    }

    #[test]
    fn test_tickets_report_serialization() {
        let report = TicketsReport {
            tickets: vec![TestIssueTemplate {
                title: "Test Issue".to_string(),
                body: "Body".to_string(),
                labels: vec!["bug".to_string()],
                category: "Category".to_string(),
                test_count: 5,
            }],
            total_tests: 5,
            timestamp: "2025-01-01T00:00:00Z".to_string(),
        };

        let json = serde_json::to_string(&report).unwrap();
        let parsed: TicketsReport = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.tickets.len(), 1);
        assert_eq!(parsed.tickets[0].title, "Test Issue");
        assert_eq!(parsed.total_tests, 5);
    }

    // Path resolution tests

    /// GH-2736: only a line that begins with `fn ` was a function, and the last file won.
    #[test]
    fn a_test_is_resolved_to_the_file_that_has_it() {
        let folder = tempfile::tempdir().expect("folder");
        for (file, text) in [
            ("src/a.rs", "mod tests {\n    #[tokio::test]\n    async fn works() {}\n    #[test]\n    pub fn alone() {}\n}\nfn helper() {}\n"),
            ("src/b/mod.rs", "mod tests { #[test] fn works() {} }"),
            ("tests/one.rs", "#[test]\nfn same() {}\n"),
            ("tests/two.rs", "#[test]\nfn same() {}\n"),
            ("target/package/src/a.rs", "#[test]\nfn alone() {}\n"),
        ] {
            let path = folder.path().join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("folder");
            std::fs::write(path, text).expect("write");
        }
        let map = build_test_file_map(folder.path()).expect("map");
        let files = |name: &str| -> Vec<String> {
            let found = resolve_test_path(name, &map).into_iter();
            let inside = found.map(|path| path.strip_prefix(folder.path()).expect("inside"));
            inside.map(|path| path.to_string_lossy().replace('\\', "/")).collect()
        };
        assert_eq!(files("a::tests::works"), ["src/a.rs"]);
        assert_eq!(files("b::tests::works"), ["src/b/mod.rs"]);
        assert_eq!(files("some::other::place::alone"), ["src/a.rs"]);
        assert_eq!(files("same"), ["tests/one.rs", "tests/two.rs"]);
        assert!(files("helper").is_empty() && files("nonexistent_test").is_empty());
    }

    /// GH-2736: the lines above a function were read as text.
    #[test]
    fn a_test_is_marked_whatever_its_attributes_are() {
        let source = "#[quickcheck]\nfn quick(x: u8) -> bool { x == x }\n\
            #[cfg_attr(all(unix, test), test)]\nfn on_unix() {}\n\
            #[cfg_attr(all(unix, test), inline)]\nfn no_test() {}\n\
            #[test_case(\n    \"{\";\n    \"a name\"\n)]\npub(crate) async fn long(_: &str) {}\n\
            #[test] fn one() { let _ = \"// #[ignore]\"; }\n#[test]\nfn below() {}\n\
            proptest! {\n    #[test]\n    fn random(x in 0..5) { assert!(x < 5); }\n}\n\
            mod a {\n    #[test]\n    #[ignore]\n    fn done() {}\n    #[test] fn two() {}\n}\n\
            mod b {\n    #[test] fn two() {}\n}\n";
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("lib.rs");
        std::fs::write(&file, source).expect("write");
        let names = ["quick", "on_unix", "no_test", "long", "one", "below", "random", "a::done"];
        let edits = names.map(|name| TestEdit {
            file: file.clone(),
            test_name: name.to_string(),
            line: None,
            reason: "a \"slow\" test".to_string(),
        });
        let result = mark_tests_in_file(&file, &edits, true).expect("marked");
        assert_eq!(result, (6, 1), "all but `done`, which is marked, and `no_test`");
        assert!(find_test(&test_functions(source), "two").is_err());

        let mark = r##"#[ignore = "a \"slow\" test"]"##;
        let mut expected = source.to_string();
        for function in ["fn quick", "fn on_unix", "pub(crate) async fn long", "fn below"] {
            expected = expected.replace(function, &format!("{mark}\n{function}"));
        }
        expected = expected.replace("fn one", &format!("{mark} fn one"));
        expected = expected.replace("fn random", &format!("{mark}\n    fn random"));
        assert_eq!(std::fs::read_to_string(&file).expect("read"), expected);
    }

    /// GH-2736: the time was printed and never applied.
    #[cfg(unix)]
    #[test]
    fn the_test_run_ends_when_its_time_is_up() {
        let started = std::time::Instant::now();
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 60 & wait"]);
        let error = run_tests(&mut command, 0).expect_err("stopped");
        assert!(error.to_string().contains("--timeout"), "{error}");
        assert!(started.elapsed().as_secs() < 30);
        assert!(run_tests(Command::new("sh").args(["-c", "true"]), 60).is_ok());
    }
}
