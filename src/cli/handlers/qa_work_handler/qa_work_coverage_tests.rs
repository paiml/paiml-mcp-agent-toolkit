// Fast, deterministic tests for qa_work_handler (GH-2666, Wave 1 PR-3b).
// Exercises mod.rs, impl_validation.rs, impl_epic.rs, and impl_spec.rs via QaCmdRunner.

use super::*;
use std::os::unix::process::ExitStatusExt;
use std::process::{ExitStatus, Output};

struct MockRunner {
    mode: MockMode,
}

#[derive(Clone, Copy)]
enum MockMode {
    AllPass,
    AllFail,
    AllErr,
    LongPass,
}

fn fake_output(code: i32, stdout: &str, stderr: &str) -> Output {
    Output {
        status: ExitStatus::from_raw(code << 8),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

impl QaCmdRunner for MockRunner {
    fn run(&self, program: &str, _args: &[&str], _cwd: &Path) -> std::io::Result<Output> {
        match self.mode {
            MockMode::AllPass => {
                let out = if program == "git" {
                    "abc1234 feat: implement TASK-1\n"
                } else {
                    "ok expected-token\n"
                };
                Ok(fake_output(0, out, ""))
            }
            MockMode::LongPass => Ok(fake_output(0, &"x".repeat(140), "")),
            MockMode::AllFail => Ok(fake_output(1, "bad", "err")),
            MockMode::AllErr => Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "mock missing binary",
            )),
        }
    }
}

fn write_checklist_file(dir: &Path, task_id: &str, checked_count: usize, total_count: usize) {
    let task_dir = dir.join(task_id);
    fs::create_dir_all(&task_dir).expect("mkdir task");
    let items: Vec<ChecklistItem> = (0..total_count)
        .map(|i| ChecklistItem {
            id: format!("A{}", i + 1),
            description: format!("item {i}"),
            checked: i < checked_count,
            automated: false,
            evidence: None,
        })
        .collect();
    let cl = QaChecklist {
        task_id: task_id.to_string(),
        task_type: "Feature".to_string(),
        generated: Timestamp::now(),
        categories: ChecklistCategories {
            safety_ethics: items,
            code_quality: vec![],
            testing: vec![],
            documentation: vec![],
            process: vec![],
        },
    };
    let yaml = crate::yaml::to_string(&cl).expect("yaml");
    fs::write(task_dir.join("checklist.yaml"), yaml).expect("write checklist");
}

async fn dispatch_with_mock(cmd: QaWorkCommands, runner: &dyn QaCmdRunner) -> Result<()> {
    handle_qa_work_command_with(cmd, runner, |_opts| async { Ok(()) }).await
}

#[tokio::test]
async fn test_qa_validation_all_formats_and_runner_branches() {
    let dir = tempfile::tempdir().expect("tempdir");
    // Ensure SystemQaCmdRunner works with a fast builtin command
    let sys_out = SystemQaCmdRunner
        .run("true", &[], dir.path())
        .expect("run true");
    assert!(sys_out.status.success());

    // Passing pure gate helper + failing helper
    ensure_validation_passed("TASK-1", 95.0, true).expect("pass");
    assert!(ensure_validation_passed("TASK-1", 20.0, false).is_err());

    // Without CHANGELOG.md + failing/missing runner
    for (mode, fmt, strict) in [
        (MockMode::AllPass, QaOutputFormat::Text, false),
        (MockMode::AllFail, QaOutputFormat::Json, true),
        (MockMode::AllErr, QaOutputFormat::Yaml, false),
        (MockMode::AllPass, QaOutputFormat::Markdown, true),
    ] {
        if matches!(fmt, QaOutputFormat::Json) {
            fs::write(dir.path().join("CHANGELOG.md"), "## Unreleased\n- TASK-1\n")
                .expect("write changelog");
        }
        let runner = MockRunner { mode };
        let res = dispatch_with_mock(
            QaWorkCommands::Validate {
                task_id: "TASK-1".into(),
                path: dir.path().to_path_buf(),
                strict,
                format: fmt,
            },
            &runner,
        )
        .await;
        assert!(res.is_err());
    }
}

/// B1 and B2 passed for every project in which `pmat analyze complexity` ran.
#[test]
fn complexity_limits_are_compared_with_the_report() {
    struct Pmat(i32, &'static str);
    impl QaCmdRunner for Pmat {
        fn run(&self, _: &str, args: &[&str], _: &Path) -> std::io::Result<Output> {
            assert!(args.ends_with(&["--max-cyclomatic", "10", "--max-cognitive", "15"]));
            Ok(fake_output(self.0, self.1, "no such directory"))
        }
    }
    let check = |pmat: Pmat| {
        let violations = complexity_violations(Path::new("."), &pmat);
        let cyclomatic = complexity_item("B1", "Cyclomatic", 10, &violations);
        let cognitive = complexity_item("B2", "Cognitive", 15, &violations);
        assert_eq!(cognitive.description, "Cognitive complexity <= 15");
        [cyclomatic, cognitive]
    };

    let report = r#"{"violations": [
        {"rule": "cyclomatic-complexity", "value": 12, "function": "big"},
        {"rule": "cyclomatic-complexity", "value": 31, "function": "huge"}]}"#;
    let [cyclomatic, cognitive] = check(Pmat(0, report));
    assert_eq!(cyclomatic.status, ValidationStatus::Failed);
    assert_eq!(cyclomatic.value.as_deref(), Some("31"));
    let evidence = cyclomatic.evidence.expect("evidence");
    assert_eq!(evidence, "2 function(s) above 10, worst: huge");
    assert_eq!(cognitive.status, ValidationStatus::Passed);

    for not_measured in [Pmat(5, ""), Pmat(0, "{}"), Pmat(0, "text")] {
        for item in check(not_measured) {
            assert_eq!(item.status, ValidationStatus::Skipped);
            assert!(item.evidence.expect("why").starts_with("not measured: "));
        }
    }
}

#[tokio::test]
async fn test_qa_epic_summary_and_generate_examples_all_branches() {
    let dir = tempfile::tempdir().expect("tempdir");
    let qa_dir = dir.path().join(".pmat-qa");
    fs::create_dir_all(&qa_dir).expect("mkdir qa");

    // Empty qa_dir -> No tasks found
    handle_epic_summary("EPIC-1", &qa_dir).expect("empty epic");

    // Non-dir entry + dir without checklist + 3 tasks (0%, 50%, 100%)
    fs::write(qa_dir.join("notes.txt"), "ignore").expect("notes");
    fs::create_dir_all(qa_dir.join("NO-CL")).expect("no cl dir");
    write_checklist_file(&qa_dir, "T-ZERO", 0, 2);
    write_checklist_file(&qa_dir, "T-HALF", 1, 2);
    write_checklist_file(&qa_dir, "T-FULL", 2, 2);
    write_checklist_file(&qa_dir, "T-EMPTY", 0, 0);

    handle_epic_summary("EPIC-1", &qa_dir).expect("populated epic");
    print_task_status("T-ZERO", &qa_dir.join("T-ZERO")).expect("zero");
    print_task_status("T-HALF", &qa_dir.join("T-HALF")).expect("half");
    print_task_status("T-FULL", &qa_dir.join("T-FULL")).expect("full");
    print_task_status("T-EMPTY", &qa_dir.join("T-EMPTY")).expect("empty");
    print_task_status("NO-CL", &qa_dir.join("NO-CL")).expect("no cl");

    // calculate_epic_summary status variants
    assert_eq!(calculate_epic_summary("E", &[]).status, EpicStatus::Pending);
    assert_eq!(
        calculate_epic_summary("E", &[("a".into(), 0, 0)]).status,
        EpicStatus::Complete
    );
    assert_eq!(
        calculate_epic_summary("E", &[("a".into(), 0, 2)]).status,
        EpicStatus::Pending
    );
    assert_eq!(
        calculate_epic_summary("E", &[("a".into(), 1, 2)]).status,
        EpicStatus::InProgress
    );

    // Generate examples (default path + custom path) via command dispatch
    let runner = MockRunner {
        mode: MockMode::AllPass,
    };
    dispatch_with_mock(
        QaWorkCommands::GenerateExamples {
            task_id: "TASK-1".into(),
            feature_name: "my-feat".into(),
            path: dir.path().to_path_buf(),
            output: None,
        },
        &runner,
    )
    .await
    .expect("default examples");
    let custom_out = dir.path().join("custom-examples");
    handle_generate_examples("TASK-1", "my-feat", dir.path(), Some(&custom_out))
        .await
        .expect("custom examples");
    assert!(custom_out.join("my_feat_basic.sh").exists());
}

/// GH-2710: a second run replaced the checklist somebody had filled in, and edited examples.
#[tokio::test]
async fn test_generated_files_that_were_edited_stay() {
    let dir = tempfile::tempdir().expect("tempdir");
    let checklist = dir.path().join(".pmat-qa/T-1/checklist.yaml");
    let example = dir.path().join("examples/feat/feat_basic.sh");
    let named = dir.path().join("mine.yaml");
    for file in [&checklist, &example, &named] {
        fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
        fs::write(file, "edited\n").expect("write");
    }
    let generate =
        |output| handle_generate_checklist("T-1", QaTaskType::Feature, dir.path(), output);
    assert!(generate(None).await.is_err());
    let examples = handle_generate_examples("T-1", "feat", dir.path(), None);
    assert!(examples.await.is_err());
    for file in [&checklist, &example] {
        assert_eq!(fs::read_to_string(file).expect("read"), "edited\n");
    }
    // `--output` names the file, so it is replaced.
    generate(Some(&named)).await.expect("named");
    assert_ne!(fs::read_to_string(&named).expect("read"), "edited\n");
}

#[tokio::test]
async fn test_qa_command_dispatch_checklist_report_summary_and_spec_paths() {
    let dir = tempfile::tempdir().expect("tempdir");

    // Top-level public dispatch via GenerateChecklist (default & custom output)
    handle_qa_work_command(QaWorkCommands::GenerateChecklist {
        task_id: "TASK-9".into(),
        task_type: QaTaskType::Feature,
        path: dir.path().to_path_buf(),
        output: None,
    })
    .await
    .expect("gen checklist");
    let custom_cl = dir.path().join("custom-checklist.yaml");
    handle_generate_checklist("TASK-9", QaTaskType::Bugfix, dir.path(), Some(&custom_cl))
        .await
        .expect("custom checklist");
    assert!(custom_cl.exists());

    // Report and Summary subcommands through dispatch
    let runner = MockRunner {
        mode: MockMode::AllPass,
    };
    assert!(dispatch_with_mock(
        QaWorkCommands::Report {
            task_id: "TASK-9".into(),
            path: dir.path().to_path_buf(),
            with_evidence: false,
            output: None,
            format: QaOutputFormat::Text,
        },
        &runner,
    )
    .await
    .is_err());
    dispatch_with_mock(
        QaWorkCommands::Summary {
            task_id: Some("TASK-9".into()),
            path: dir.path().to_path_buf(),
            epic: None,
        },
        &runner,
    )
    .await
    .expect("summary");
    for fmt in [QaOutputFormat::Json, QaOutputFormat::Text] {
        dispatch_with_mock(
            QaWorkCommands::McpSweep {
                concurrency: 1,
                format: fmt,
                path: dir.path().to_path_buf(),
            },
            &runner,
        )
        .await
        .expect("mcp sweep");
    }

    // resolve_spec_path branches: direct .md, project-relative, docs/specifications exact,
    // hyphen-normalized, partial match, GH-XXX / #XXX (existing & missing), and not-found error
    let specs_dir = dir.path().join("docs/specifications");
    fs::create_dir_all(&specs_dir).expect("mkdir specs");
    fs::write(specs_dir.join("notes.txt"), "skip").expect("write");
    let direct = dir.path().join("direct.md");
    fs::write(&direct, "# Direct\n").expect("write");
    assert_eq!(
        resolve_spec_path(&direct.to_string_lossy(), dir.path()).expect("direct"),
        direct
    );
    assert_eq!(
        resolve_spec_path("direct.md", dir.path()).expect("rel"),
        direct
    );
    fs::write(specs_dir.join("alpha-beta.md"), "# AB\n").expect("write");
    assert!(resolve_spec_path("alpha-beta", dir.path()).is_ok());
    assert!(resolve_spec_path("alpha_beta", dir.path()).is_ok());
    assert!(resolve_spec_path("beta", dir.path()).is_ok());
    fs::write(specs_dir.join("gh-42.md"), "# GH42\n").expect("write");
    assert!(resolve_spec_path("GH-42", dir.path()).is_ok());
    assert!(resolve_spec_path("#42", dir.path()).is_ok());
    assert!(resolve_spec_path("#999", dir.path()).is_err());
    assert!(resolve_spec_path("does-not-exist-xyz", dir.path()).is_err());
}

#[tokio::test]
async fn test_qa_spec_validation_all_outcomes_and_formats() {
    let dir = tempfile::tempdir().expect("tempdir");
    let spec_file = dir.path().join("demo-spec.md");
    // Craft a spec with automatable MUST claims (with and without validation_cmd) + manual claims
    let spec_md = r#"# Demo Spec (#42)

## Falsifiability
- The system MUST pass `cargo test` with zero failures
- The system MUST stay < 10ms latency
- The system MUST achieve 95% coverage

## Implementation
- [ ] Must implement feature cleanly
- The system SHALL run `pmat analyze complexity`

## Acceptance Criteria
- [ ] Works end-to-end
"#;
    fs::write(&spec_file, spec_md).expect("write spec");

    // evaluate_command_output & format_spec_status cover all match arms
    use crate::services::spec_parser::ValidationStatus as S;
    assert_eq!(
        evaluate_command_output("ok".into(), Some("ok")).0,
        S::Proven
    );
    assert_eq!(
        evaluate_command_output("ok".into(), Some("miss")).0,
        S::Falsified
    );
    assert_eq!(evaluate_command_output("ok".into(), None).0, S::Proven);
    for st in [
        S::Proven,
        S::Falsified,
        S::Unfalsified,
        S::ManualRequired,
        S::Skipped,
    ] {
        assert!(!format_spec_status(&st).is_empty());
    }

    // run_validation_command edge cases: empty, pass, fail, err
    let pass_runner = MockRunner {
        mode: MockMode::AllPass,
    };
    let fail_runner = MockRunner {
        mode: MockMode::AllFail,
    };
    let err_runner = MockRunner {
        mode: MockMode::AllErr,
    };
    let long_runner = MockRunner {
        mode: MockMode::LongPass,
    };
    assert!(run_validation_command("   ", dir.path(), &pass_runner)
        .await
        .is_err());
    assert!(run_validation_command("echo ok", dir.path(), &pass_runner)
        .await
        .expect("ok")
        .contains("expected-token"));
    let failed = run_validation_command("echo fail", dir.path(), &fail_runner).await;
    let failed = failed
        .expect_err("a failed command proves nothing")
        .to_string();
    assert!(failed.contains("bad"), "{failed}");
    assert!(run_validation_command("echo err", dir.path(), &err_runner)
        .await
        .is_err());

    // handle_spec across all 4 output formats + full=true/false + pass/fail gateway
    for (idx, (fmt, full, runner, thresh, gw)) in [
        (QaOutputFormat::Json, false, &pass_runner, 0u32, 0u32),
        (QaOutputFormat::Yaml, true, &long_runner, 99u32, 25u32),
        (QaOutputFormat::Markdown, false, &fail_runner, 80u32, 15u32),
        (QaOutputFormat::Text, false, &err_runner, 80u32, 15u32),
    ]
    .into_iter()
    .enumerate()
    {
        let out_file = dir.path().join(format!("spec-out-{idx}.txt"));
        let res = dispatch_with_mock(
            QaWorkCommands::Spec {
                target: spec_file.to_string_lossy().to_string(),
                path: dir.path().to_path_buf(),
                full,
                format: fmt,
                output: Some(out_file.clone()),
                threshold: thresh,
                gateway_threshold: gw,
            },
            runner,
        )
        .await;
        if idx == 0 {
            res.expect("passing spec should return Ok");
        }
        assert!(out_file.exists());
    }

    // Also exercise output: None branch in handle_spec
    dispatch_with_mock(
        QaWorkCommands::Spec {
            target: spec_file.to_string_lossy().to_string(),
            path: dir.path().to_path_buf(),
            full: false,
            format: QaOutputFormat::Text,
            output: None,
            threshold: 0,
            gateway_threshold: 0,
        },
        &pass_runner,
    )
    .await
    .expect("spec with no output file");
}
