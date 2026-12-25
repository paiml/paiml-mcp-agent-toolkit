//! GH-2710: `pmat hooks install` keeps the hooks the user wrote themselves.
//!
//! Every test works on a hooks directory of its own. The commands act on the current
//! directory's repository, so a test that calls [`super::handle_hooks_command`] rewrites
//! the hooks of whoever runs the tests.
use super::command_dispatch::run_hooks_command;
use super::hooks_command::HooksCommand;
use super::tdg_hooks::{install_tdg_hooks_in, settings_source};
use crate::cli::commands::HooksCommands;
use std::path::{Path, PathBuf};

const HOOKS: [&str; 3] = ["pre-commit", "pre-push", "commit-msg"];

fn own(hook: &str) -> String {
    format!("#!/bin/sh\n# our own {hook}, not PMAT's\nexit 0\n")
}

fn read(path: &Path) -> String {
    let name = path.display().to_string();
    std::fs::read_to_string(path).expect(&name)
}

/// A hooks directory that holds the user's own version of each hook in `hooks`.
fn hooks_dir_with(hooks: &[&str]) -> (tempfile::TempDir, PathBuf, HooksCommand) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = tmp.path().join(".git/hooks");
    std::fs::create_dir_all(&dir).expect("hooks dir");
    for hook in hooks {
        std::fs::write(dir.join(hook), own(hook)).expect("own hook");
    }
    let cmd = HooksCommand::new(dir.clone(), tmp.path().join("pmat.toml"));
    (tmp, dir, cmd)
}

fn install(force: bool, tdg_enforcement: bool) -> HooksCommands {
    HooksCommands::Install {
        interactive: false,
        force,
        backup: true, // the command line cannot switch it off
        tdg_enforcement,
        strict: false,
        stack: false,
        update: false,
    }
}

#[tokio::test]
async fn install_stops_at_the_users_pre_commit_hook() {
    let (_tmp, dir, cmd) = hooks_dir_with(&["pre-commit"]);
    let refusal = run_hooks_command(&cmd, &install(false, false))
        .await
        .expect_err("the pre-commit hook is the user's");
    assert!(refusal.to_string().contains("--force"), "{refusal}");
    assert_eq!(read(&dir.join("pre-commit")), own("pre-commit"));
    let files = std::fs::read_dir(&dir).expect("list").count();
    assert_eq!(files, 1, "nothing else is written");
}

#[tokio::test]
async fn install_keeps_the_users_other_hooks_and_says_so() {
    let (_tmp, dir, cmd) = hooks_dir_with(&["pre-push", "commit-msg"]);
    let result = cmd
        .install(false, true, false, false)
        .await
        .expect("install");
    assert!(result.success && !result.backup_created, "{result:?}");
    assert!(read(&dir.join("pre-commit")).contains("auto-managed by PMAT"));
    assert!(result.message.starts_with("Installed hooks: pre-commit\n"));
    for hook in ["pre-push", "commit-msg"] {
        assert_eq!(read(&dir.join(hook)), own(hook));
        let note = format!("Your own {hook} hook was kept");
        assert!(result.message.contains(&note), "{}", result.message);
    }
}

#[tokio::test]
async fn force_saves_every_hook_and_uninstall_puts_them_back() {
    let (_tmp, dir, cmd) = hooks_dir_with(&HOOKS);
    run_hooks_command(&cmd, &install(true, false))
        .await
        .expect("install --force");
    for hook in HOOKS {
        assert!(read(&dir.join(hook)).contains("auto-managed by PMAT"));
        let backup = dir.join(format!("{hook}.pmat-backup"));
        assert_eq!(read(&backup), own(hook));
    }
    let uninstall = HooksCommands::Uninstall {
        restore_backup: true,
    };
    run_hooks_command(&cmd, &uninstall)
        .await
        .expect("uninstall");
    for hook in HOOKS {
        assert_eq!(read(&dir.join(hook)), own(hook));
    }
}

/// The copy of a pmat hook came back as "yours", and a second edit was lost without a copy.
#[tokio::test]
async fn an_edited_pmat_hook_is_saved_and_never_put_back() {
    let (_tmp, dir, cmd) = hooks_dir_with(&[]);
    let hook = dir.join("pre-commit");
    let files = || std::fs::read_dir(&dir).expect("list").count();
    let again = || async {
        cmd.install(false, true, false, false)
            .await
            .expect("install")
    };
    for _ in 0..2 {
        assert!(!again().await.backup_created);
        assert_eq!(files(), HOOKS.len(), "an unchanged hook needs no copy");
    }
    for (edit, backup) in [
        ("one", "pre-commit.pmat-backup"),
        ("two", "pre-commit.pmat-backup.1"),
    ] {
        let edited = format!("{}# {edit}\n", read(&hook));
        std::fs::write(&hook, &edited).expect("edit");
        assert!(again().await.backup_created);
        assert_eq!(read(&dir.join(backup)), edited);
    }
    let removed = cmd.uninstall(true).await.expect("uninstall");
    assert!(removed.success && !removed.backup_restored, "{removed:?}");
    assert!(!hook.exists());
    assert_eq!(files(), 2, "both copies are still there");
}

#[tokio::test]
async fn verify_fix_does_not_count_a_refusal_as_a_fix() {
    let (_tmp, dir, cmd) = hooks_dir_with(&["pre-push"]);
    let verified = cmd.verify(true).await.expect("verify --fix");
    assert!(verified.is_valid, "{verified:?}");
    assert_eq!(read(&dir.join("pre-push")), own("pre-push"));

    // A dangling link: no hook git could run, and still the user's.
    #[cfg(unix)]
    {
        let (_tmp, dir, cmd) = hooks_dir_with(&[]);
        std::os::unix::fs::symlink("missing", dir.join("pre-commit")).expect("link");
        let verified = cmd.verify(true).await.expect("verify --fix");
        assert!(!verified.is_valid && verified.fixes_applied.is_empty());
        assert!(dir.join("pre-commit").symlink_metadata().is_ok());
    }
}

#[tokio::test]
async fn tdg_enforcement_replaces_the_users_hooks_only_when_forced() {
    let (tmp, dir, _cmd) = hooks_dir_with(&["pre-commit", "post-commit"]);
    let refusal = install_tdg_hooks_in(tmp.path(), &dir, false)
        .await
        .expect_err("the pre-commit hook is the user's");
    assert!(refusal.to_string().contains("--force"), "{refusal}");
    for hook in ["pre-commit", "post-commit"] {
        assert_eq!(read(&dir.join(hook)), own(hook));
    }

    std::fs::remove_file(dir.join("pre-commit")).expect("free the pre-commit hook");
    install_tdg_hooks_in(tmp.path(), &dir, false)
        .await
        .expect("post-commit alone does not stop it");
    assert!(read(&dir.join("pre-commit")).contains("PMAT TDG Enforcement"));
    assert_eq!(read(&dir.join("post-commit")), own("post-commit"));

    install_tdg_hooks_in(tmp.path(), &dir, true)
        .await
        .expect("--force");
    assert!(read(&dir.join("post-commit")).contains("PMAT TDG Baseline"));
    let backup = dir.join("post-commit.pmat-backup");
    assert_eq!(read(&backup), own("post-commit"));
}

/// The message named `.pmat/tdg-rules.toml` as the configuration, which no command writes.
#[tokio::test]
async fn tdg_enforcement_says_where_its_settings_come_from() {
    let (tmp, dir, _cmd) = hooks_dir_with(&[]);
    let install = || install_tdg_hooks_in(tmp.path(), &dir, false);
    install().await.expect("install");
    assert!(read(&dir.join("pre-commit")).contains("MODE=\"strict\""));
    assert!(settings_source(tmp.path()).starts_with("the defaults"));

    let settings = tmp.path().join(".pmat/tdg-rules.toml");
    std::fs::create_dir_all(tmp.path().join(".pmat")).expect(".pmat");
    std::fs::write(&settings, "[quality_gates]\nmode = \"warning\"\n").expect("settings");
    install().await.expect("install again");
    assert!(read(&dir.join("pre-commit")).contains("MODE=\"warning\""));
    assert_eq!(settings_source(tmp.path()), ".pmat/tdg-rules.toml");

    std::fs::write(&settings, "mode = ").expect("settings");
    let refusal = install().await.expect_err("nobody can read these settings");
    assert!(refusal.to_string().contains("tdg-rules.toml"), "{refusal}");
}

/// `hooks uninstall` did not know the hooks of `--tdg-enforcement`, so nothing put the
/// user's own hooks back.
#[tokio::test]
async fn uninstall_removes_the_tdg_hooks_and_puts_the_users_back() {
    let hooks = ["pre-commit", "post-commit"];
    let (tmp, dir, cmd) = hooks_dir_with(&hooks);
    install_tdg_hooks_in(tmp.path(), &dir, true)
        .await
        .expect("--force");
    for hook in hooks {
        assert!(read(&dir.join(hook)).contains("# PMAT TDG "));
    }
    let removed = cmd.uninstall(true).await.expect("uninstall");
    assert!(removed.success && removed.backup_restored, "{removed:?}");
    assert_eq!(
        removed.message,
        "Uninstalled hooks: pre-commit, post-commit"
    );
    for hook in hooks {
        assert_eq!(read(&dir.join(hook)), own(hook));
    }
}

#[tokio::test]
async fn uninstall_keeps_the_hook_of_another_command_and_says_what_removes_it() {
    let (_tmp, dir, cmd) = hooks_dir_with(&[]);
    let hook = include_str!("../../templates/pre_commit_hook.sh");
    std::fs::write(dir.join("pre-commit"), hook).expect("write");
    let kept = cmd.uninstall(true).await.expect("uninstall");
    assert!(!kept.success && !kept.hook_removed, "{kept:?}");
    let message = "comply enforce --disable";
    assert!(kept.message.contains(message), "{kept:?}");
    assert_eq!(read(&dir.join("pre-commit")), hook);
}

/// Only `hooks install` saved an edited hook, and only the pre-commit one.
#[tokio::test]
async fn every_command_that_replaces_an_edited_hook_saves_it() {
    let edit = |hook: PathBuf| {
        let edited = format!("{}# mine\n", read(&hook));
        std::fs::write(&hook, &edited).expect("edit");
        edited
    };
    let is_saved = |dir: &Path, hook: &str, edited: &str| {
        assert!(!read(&dir.join(hook)).contains("# mine"), "{hook}");
        assert_eq!(read(&dir.join(format!("{hook}.pmat-backup"))), edited);
    };
    for (hook, command) in [
        ("pre-commit", HooksCommands::Verify { fix: true }),
        ("pre-commit", HooksCommands::Refresh),
        ("pre-push", install(false, false)),
        ("commit-msg", install(false, false)),
    ] {
        let (_tmp, dir, cmd) = hooks_dir_with(&[]);
        run_hooks_command(&cmd, &install(false, false))
            .await
            .expect("install");
        let edited = edit(dir.join(hook));
        run_hooks_command(&cmd, &command).await.expect(hook);
        is_saved(&dir, hook, &edited);
    }

    let (tmp, dir, _cmd) = hooks_dir_with(&[]);
    let tdg = || async { install_tdg_hooks_in(tmp.path(), &dir, false).await };
    tdg().await.expect("install");
    let hooks = ["pre-commit", "post-commit"].map(|hook| (hook, edit(dir.join(hook))));
    tdg().await.expect("install again");
    for (hook, edited) in hooks {
        is_saved(&dir, hook, &edited);
    }
}

/// The life of a hook through the command line's own entry point.
#[tokio::test]
async fn the_commands_install_check_run_and_remove_the_hooks() {
    let (_tmp, dir, cmd) = hooks_dir_with(&[]);
    let verify = HooksCommands::Verify { fix: false };
    let run = HooksCommands::Run {
        all_files: true,
        verbose: true,
        cache: false,
    };
    assert!(run_hooks_command(&cmd, &verify).await.is_err());
    assert!(run_hooks_command(&cmd, &run).await.is_err());
    assert!(run_hooks_command(&cmd, &HooksCommands::Refresh)
        .await
        .is_err());

    let init = HooksCommands::Init {
        interactive: false,
        force: false,
        backup: false,
        tdg_enforcement: false,
        strict: false,
    };
    let status = HooksCommands::Status {
        stack: false,
        format: crate::cli::enums::OutputFormat::Table,
    };
    for command in [&init, &status, &verify, &HooksCommands::Refresh] {
        run_hooks_command(&cmd, command).await.expect("installed");
    }
    // The real hook runs every gate of the current directory; a stand-in is enough here.
    // The first is a hook of an older pmat: it cannot check all files.
    let stand_in = |text: &str| std::fs::write(dir.join("pre-commit"), text).expect("stand-in");
    stand_in("# auto-managed by PMAT, DO NOT EDIT\n");
    assert!(run_hooks_command(&cmd, &run).await.is_err());
    stand_in("# auto-managed by PMAT, DO NOT EDIT\ntest \"$PMAT_HOOKS_ALL_FILES\" = 1\n");
    run_hooks_command(&cmd, &run)
        .await
        .expect("the hook passes");

    let uninstall = HooksCommands::Uninstall {
        restore_backup: false,
    };
    run_hooks_command(&cmd, &uninstall)
        .await
        .expect("uninstall");
    for hook in HOOKS {
        assert!(!dir.join(hook).exists(), "{hook} is still there");
    }
}

/// GH-2729: `hooks uninstall` deleted a hook that had been edited, without a copy.
#[tokio::test]
async fn uninstall_saves_an_edited_hook_and_says_where() {
    for tdg in [false, true] {
        let (tmp, dir, cmd) = hooks_dir_with(&["pre-commit"]);
        let edited_hook = if tdg {
            install_tdg_hooks_in(tmp.path(), &dir, true)
                .await
                .expect("--force");
            "post-commit"
        } else {
            run_hooks_command(&cmd, &install(true, false))
                .await
                .expect("--force");
            "pre-push"
        };
        let edited = format!("{}# mine\n", read(&dir.join(edited_hook)));
        std::fs::write(dir.join(edited_hook), &edited).expect("edit");

        let removed = cmd.uninstall(true).await.expect("uninstall");
        assert!(removed.success && removed.backup_restored, "{removed:?}");
        let copy = dir.join(format!("{edited_hook}.pmat-backup"));
        assert_eq!(read(&copy), edited);
        let copy = copy.display().to_string();
        assert!(removed.message.contains(&copy), "{removed:?}");
        assert_eq!(read(&dir.join("pre-commit")), own("pre-commit"));
        // The hooks nobody edited leave nothing behind.
        assert_eq!(std::fs::read_dir(&dir).expect("list").count(), 2);
    }
}
