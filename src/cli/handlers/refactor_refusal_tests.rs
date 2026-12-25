//! The refactor commands that do nothing say so, and touch no file.
use super::*;
use crate::cli::commands::Cli;
use clap::Parser;
use std::path::PathBuf;

fn refactor_command(args: &[&str]) -> RefactorCommands {
    let command = [&["pmat", "refactor"], args].concat();
    let cli = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn({
            let command: Vec<String> = command.iter().map(ToString::to_string).collect();
            move || Cli::try_parse_from(command)
        })
        .expect("thread")
        .join()
        .expect("parser");
    match cli.expect("the options are still accepted").command {
        crate::cli::commands::Commands::Refactor(command) => command,
        _ => unreachable!("`refactor` was given"),
    }
}

fn files_in(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let entries = walkdir::WalkDir::new(folder).sort_by_file_name();
    let files = entries.into_iter().flatten().filter(|e| e.path().is_file());
    files
        .map(|e| {
            (
                e.path().to_path_buf(),
                std::fs::read(e.path()).expect("file"),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_refactor_command_that_does_nothing_is_refused_and_leaves_the_folder_alone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("lib.rs");
    std::fs::write(&source, "pub fn a(x: u8) -> u8 {\n    x // TODO\n}\n").expect("source");
    std::fs::write(dir.path().join("state.json"), "{}").expect("state");
    let before = files_in(dir.path());
    let folder = dir.path().to_string_lossy();
    let state = dir.path().join("state.json");
    let (state, source) = (state.to_string_lossy(), source.to_string_lossy());

    for args in [
        &[
            "serve",
            "--project",
            &folder,
            "--auto-commit",
            "refactor: {files}",
        ][..],
        &["interactive", "--project-path", &folder, "--steps", "1"],
        &["status", "--checkpoint", &state],
        &["resume", "--checkpoint", &state],
        &["auto", "--project-path", &folder, "--max-iterations", "1"],
        &["auto", "--project-path", &folder, "--file", &source],
        &["auto", "--github-issue", "https://github.com/o/r/issues/1"],
        &["auto", "--test", &source],
    ] {
        let result = route_refactor_command(refactor_command(args)).await;
        let error = result.expect_err(args[0]);
        assert_eq!(crate::cli_exit::code_for(&error) as i32, 2, "{args:?}");
        let message = error.to_string();
        let name = format!("`pmat refactor {}` is not implemented", args[0]);
        assert!(message.contains(&name), "{message}");
        assert_eq!(files_in(dir.path()), before, "{args:?}");
    }
}

/// The only part of `refactor auto` that exists.
#[tokio::test]
async fn refactor_auto_checks_one_markdown_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let doc = dir.path().join("a.md");
    std::fs::write(&doc, "# A\n").expect("doc");
    let doc = doc.to_string_lossy();
    for option in ["--file", "--bug-report-path"] {
        let command = refactor_command(&[
            "auto",
            option,
            &doc,
            "--format",
            "json",
            "--dry-run",
            "--single-file-mode",
        ]);
        route_refactor_command(command).await.expect(option);
    }
    for more in [
        &["--test-name", "a"][..],
        &["--bug-report-path", "b.md"],
        &["--project-path", "sub"],
        &["--max-iterations", "5"],
        &["--quality-profile", "strict"],
        &["--skip-compilation"],
        &["--skip-tests"],
        &["--verbose"],
        &["--checkpoint", "a.json"],
        &["--exclude", "a"],
        &["--include", "a"],
        &["--ignore-file", "a"],
    ] {
        let args = [&["auto", "--file", &doc][..], more].concat();
        let result = route_refactor_command(refactor_command(&args)).await;
        let error = result.expect_err(more[0]);
        assert_eq!(crate::cli_exit::code_for(&error) as i32, 2, "{more:?}");
    }
}
