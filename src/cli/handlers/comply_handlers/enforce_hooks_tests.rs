//! CB-2113 must be caught before CI: `pmat comply enforce` installs the strict
//! commit-msg hook and a pre-push hook that runs the same judge CI runs.
//! These tests execute the installed hooks; only their exit codes are asserted.
#![cfg(unix)]
use super::{handle_enforce, ComplyOutputFormat};
use std::path::Path;
use std::process::Command;

fn run(cmd: &mut Command, dir: &Path) -> bool {
    cmd.current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("spawn")
        .status
        .success()
}

/// A repository with a roadmap holding one open ticket and no template hooks.
fn roadmap_repo() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().expect("tempdir");
    let d = tmp.path();
    assert!(run(
        Command::new("git").args(["init", "-q", "--template="]),
        d
    ));
    std::fs::create_dir_all(d.join(".git/hooks")).expect("hooks dir");
    std::fs::create_dir_all(d.join("docs/roadmaps")).expect("roadmap dir");
    std::fs::write(
        d.join("docs/roadmaps/roadmap.yaml"),
        "roadmap:\n- id: PMAT-1\n  status: planned\n",
    )
    .expect("roadmap");
    tmp
}

async fn enforce(dir: &Path, disable: bool) {
    handle_enforce(dir, true, disable, ComplyOutputFormat::Json)
        .await
        .expect("enforce");
}

fn commit_msg_accepts(dir: &Path, message: &str) -> bool {
    std::fs::write(dir.join("MSG"), message).expect("message");
    run(
        Command::new("bash").args([".git/hooks/commit-msg", "MSG"]),
        dir,
    )
}

#[tokio::test]
async fn enforce_installs_a_commit_msg_hook_that_refuses_what_cb2113_refuses() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    enforce(d, false).await;
    assert!(
        !commit_msg_accepts(d, "fix: no trailer\n"),
        "a commit without Pmat-Ticket must be refused"
    );
    assert!(
        !commit_msg_accepts(d, "fix: absent\n\nPmat-Ticket: PMAT-2\n"),
        "a ticket the roadmap does not have must be refused"
    );
    assert!(
        commit_msg_accepts(d, "fix: ok\n\nPmat-Ticket: PMAT-1\n"),
        "an open roadmap ticket must be accepted"
    );
}

#[tokio::test]
async fn enforce_leaves_a_foreign_commit_msg_hook_alone() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    let hook = d.join(".git/hooks/commit-msg");
    let foreign = "#!/bin/sh\nexit 0\n";
    std::fs::write(&hook, foreign).expect("foreign hook");
    enforce(d, false).await;
    assert_eq!(std::fs::read_to_string(&hook).expect("read"), foreign);
    enforce(d, true).await;
    assert_eq!(std::fs::read_to_string(&hook).expect("read"), foreign);
}

const OWN_HOOK: &str = "#!/bin/sh\n# our release check, runs before the PMAT one\nexit 0\n";

fn write_own(dir: &Path, hooks: &[&str]) {
    for hook in hooks {
        std::fs::write(dir.join(".git/hooks").join(hook), OWN_HOOK).expect("own hook");
    }
}

fn is_own(dir: &Path, hook: &str) -> bool {
    std::fs::read_to_string(dir.join(".git/hooks").join(hook)).is_ok_and(|text| text == OWN_HOOK)
}

#[tokio::test]
async fn enforce_and_disable_keep_the_users_pre_commit_and_pre_push_hooks() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    write_own(d, &["pre-commit", "pre-push"]);
    for disable in [false, true] {
        enforce(d, disable).await;
        assert!(is_own(d, "pre-commit"), "disable={disable}");
        assert!(is_own(d, "pre-push"), "disable={disable}");
        assert_eq!(d.join(".git/hooks/commit-msg").exists(), !disable);
    }
}

#[tokio::test]
async fn enforce_saves_a_hook_of_its_own_that_was_edited() {
    let tmp = roadmap_repo();
    enforce(tmp.path(), false).await;
    let hook = tmp.path().join(".git/hooks/pre-push");
    let generated = std::fs::read_to_string(&hook).expect("read");
    let edited = format!("{generated}# mine\n");
    std::fs::write(&hook, &edited).expect("edit");
    enforce(tmp.path(), false).await;
    assert_eq!(std::fs::read_to_string(&hook).expect("read"), generated);
    let copy = hook.with_extension("pmat-backup");
    assert_eq!(std::fs::read_to_string(copy).expect("copy"), edited);
}

#[tokio::test]
async fn enforce_fails_when_every_hook_is_the_users() {
    let tmp = roadmap_repo();
    write_own(tmp.path(), &["pre-commit", "pre-push", "commit-msg"]);
    let refusal = handle_enforce(tmp.path(), true, false, ComplyOutputFormat::Json)
        .await
        .expect_err("nothing is enforced");
    assert!(refusal.to_string().contains("No enforcement hook"));
}

/// A kept hook is no failed step, unless `--hooks` asks for exactly this one.
#[tokio::test]
async fn migrate_and_update_keep_the_users_hooks() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    write_own(d, &["pre-commit"]);
    for dry_run in [true, false] {
        for (hooks, config) in [(false, false), (false, true)] {
            let update = super::handle_update(d, hooks, config, dry_run).await;
            update.expect("update");
        }
        let migrate = super::handle_migrate(d, None, dry_run, true, true).await;
        migrate.expect("migrate");
        let refusal = super::handle_update(d, true, false, dry_run).await;
        let refusal = refusal.expect_err("the hooks are not updated").to_string();
        assert_eq!(refusal, "the hooks were not updated");
        assert!(is_own(d, "pre-commit"));
    }
}

/// Both called pmat's own stricter hook the user's; 3.75.0 replaced it.
#[tokio::test]
async fn migrate_keeps_the_hook_of_comply_enforce() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    enforce(d, false).await;
    let read = || std::fs::read_to_string(d.join(".git/hooks/pre-commit")).expect("hook");
    let enforced = read();
    let migrate = super::handle_migrate(d, None, false, true, true).await;
    migrate.expect("migrate");
    assert_eq!(read(), enforced);
}

#[tokio::test]
async fn a_hook_that_cannot_be_written_fails_migrate_and_update() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    write_own(d, &["pre-push"]);
    // A folder takes the place in which the new hook is prepared.
    let staged = d.join(".git/hooks/pre-commit.pmat-tmp");
    std::fs::create_dir(&staged).expect("mkdir");
    let migrate = super::handle_migrate(d, None, false, true, true).await;
    let failure = migrate.expect_err("a step failed").to_string();
    assert_eq!(failure, "1 migration step(s) failed");
    let update = super::handle_update(d, false, false, false).await;
    assert!(update.is_err());

    std::fs::remove_dir(&staged).expect("rmdir");
    let migrate = super::handle_migrate(d, None, false, true, true).await;
    migrate.expect("migrate");
    assert!(d.join(".git/hooks/pre-commit").exists());
    assert!(is_own(d, "pre-push"));
}

#[tokio::test]
async fn enforce_disable_removes_the_commit_msg_hook_it_installed() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    enforce(d, false).await;
    assert!(d.join(".git/hooks/commit-msg").exists());
    enforce(d, true).await;
    assert!(!d.join(".git/hooks/commit-msg").exists());
}

#[tokio::test]
async fn work_init_does_not_downgrade_the_enforced_commit_msg_hook() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    enforce(d, false).await;
    crate::services::hook_manager::install_commit_msg_hook(&d.to_path_buf()).expect("work init");
    assert!(
        !commit_msg_accepts(d, "fix: Refs PMAT-1\n"),
        "the trailer is still required after `pmat work init`"
    );
}

/// The pre-push hook run against a stand-in `pmat` whose CB-2113 verdict is `rc`.
fn pre_push_passes(dir: &Path, rc: i32) -> bool {
    pre_push_passes_with(dir, rc, "")
}

/// The same, with `refs` as the lines git writes on the hook's stdin.
fn pre_push_passes_with(dir: &Path, rc: i32, refs: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("stub-bin");
    std::fs::create_dir_all(&bin).expect("bin");
    let pmat = bin.join("pmat");
    std::fs::write(
        &pmat,
        format!("#!/bin/sh\ncase \"$*\" in *'--checks CB-2113'*) exit {rc} ;; esac\nexit 0\n"),
    )
    .expect("stub");
    std::fs::set_permissions(&pmat, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let stdin = dir.join("refs");
    std::fs::write(&stdin, refs).expect("refs");
    run(
        Command::new("sh")
            .arg(".git/hooks/pre-push")
            .env("PATH", path)
            .stdin(std::fs::File::open(&stdin).expect("stdin")),
        dir,
    )
}

#[tokio::test]
async fn enforce_pre_push_refuses_a_push_cb2113_refuses() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    enforce(d, false).await;
    assert!(
        !pre_push_passes(d, 1),
        "a CB-2113 failure must stop the push"
    );
    assert!(
        pre_push_passes(d, 0),
        "a CB-2113 pass must not stop the push"
    );
}

#[tokio::test]
async fn enforce_pre_push_lets_a_delete_only_push_through() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    enforce(d, false).await;
    let (zero, oid) = ("0".repeat(40), "0a".repeat(20));
    let delete = format!("(delete) {zero} refs/heads/old {oid}\n");
    assert!(
        pre_push_passes_with(d, 1, &delete),
        "a delete sends no commit to judge"
    );
    let mixed = format!("{delete}refs/heads/new {oid} refs/heads/new {zero}\n");
    assert!(
        !pre_push_passes_with(d, 1, &mixed),
        "one pushed commit is enough to judge"
    );
}

#[tokio::test]
async fn enforce_keeps_a_dangling_commit_msg_symlink() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    let link = d.join(".git/hooks/commit-msg");
    std::os::unix::fs::symlink(d.join("elsewhere/commit-msg"), &link).expect("symlink");
    enforce(d, false).await;
    let meta = std::fs::symlink_metadata(&link).expect("link");
    assert!(meta.file_type().is_symlink(), "the user's link stays");
    assert!(!d.join("elsewhere/commit-msg").exists());
}

/// `git` in `dir` with an identity, running that repository's hooks.
fn git(dir: &Path, args: &[&str]) -> bool {
    run(
        Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=.git/hooks",
            ])
            .args(args),
        dir,
    )
}

fn commit(dir: &Path, message: &str) -> bool {
    git(dir, &["commit", "-q", "--allow-empty", "-m", message])
}

/// GH-2710: `comply upgrade` only said that it installs the hooks.
#[tokio::test]
async fn upgrade_installs_the_hooks_and_needs_a_commit() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    let upgrade = || super::handle_upgrade(d, "popperian", false);

    upgrade().await.expect_err("there is no commit yet");
    assert!(!d.join(".pmat-work").exists());

    assert!(commit(d, "first"));
    upgrade().await.expect("upgrade");
    assert!(d.join(".git/hooks/commit-msg").exists());
    assert!(d.join(".pmat-work/baseline-v1/contract.json").exists());
    assert!(
        !d.join(".pmat-work.toml").exists(),
        "nothing reads this file"
    );
}

/// In a linked worktree `.git` is a file, and `git init --template=` makes no hooks folder.
#[tokio::test]
async fn the_hooks_of_a_linked_worktree_are_those_of_the_repository() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    let hooks = d.join(".git/hooks");
    let count = || std::fs::read_dir(&hooks).expect("hooks").count();
    std::fs::remove_dir(&hooks).expect("an empty folder");
    assert!(commit(d, "first"));
    assert!(git(d, &["worktree", "add", "-q", "-b", "other", "linked"]));

    let linked = d.join("linked");
    let upgrade = super::handle_upgrade(&linked, "popperian", false);
    upgrade.await.expect("upgrade");
    assert_eq!(count(), 3);
    // It said "Hooks already up to date" and had not looked at any.
    let update = |dir| super::handle_update(dir, true, false, false);
    let kept = update(&linked).await.expect_err("the stricter hook");
    assert!(kept.to_string().contains("not updated"), "{kept}");
    enforce(&linked, true).await;
    assert_eq!(count(), 0);
    crate::services::hook_manager::install_commit_msg_hook(&linked).expect("work init");
    assert_eq!(count(), 1);
    std::fs::remove_file(hooks.join("commit-msg")).expect("remove");
    update(&linked).await.expect("update --hooks");
    assert_eq!(count(), 3);
    let linted = super::super::comply_cb_detect::detect_cb400_git_hooks_quality(&linked);
    assert!(linted
        .iter()
        .any(|row| row.description.contains("linted 3 of")));
    assert_eq!(
        super::check_hooks_installed(&linked).message,
        "PMAT hooks installed"
    );
    let triage = "#!/bin/sh\ngh issue list\n";
    std::fs::write(hooks.join("post-merge"), triage).expect("post-merge");
    let policy = super::check_github_triage::check_agent_rule_parity_and_hooks(&linked).message;
    assert!(policy.contains("post-merge"), "{policy}");
    std::fs::remove_file(hooks.join("post-merge")).expect("remove");
    for check in [
        super::check_hook_determinism(&linked),
        super::check_hook_performance(&linked),
    ] {
        assert_ne!(check.status, super::CheckStatus::Skip, "{}", check.message);
    }

    let folder = d.join("docs");
    let none = handle_enforce(&folder, true, false, ComplyOutputFormat::Json);
    let refusal = none.await.expect_err("no repository").to_string();
    assert!(refusal.contains("root of a git repository"), "{refusal}");
    update(&folder).await.expect_err("no hooks were updated");
    super::handle_migrate(&folder, None, false, true, true)
        .await
        .expect("a project needs no repository");
}

/// The hook asked `pmat work status --active`, which also succeeds without a ticket.
#[tokio::test]
async fn the_enforced_pre_commit_hook_needs_a_ticket_in_progress() {
    let tmp = roadmap_repo();
    let d = tmp.path();
    enforce(d, false).await;
    let pmat = r#"#!/bin/sh
[ "$*" = "work list --status inprogress --count" ] || exit 2
eval "$ANSWER"
"#;
    std::fs::write(d.join("pmat.sh"), pmat).expect("pmat.sh");
    // A child makes the program: one that this process wrote can be "busy" for a moment.
    let install = "mkdir bin && cp pmat.sh bin/pmat && chmod +x bin/pmat";
    assert!(run(Command::new("sh").args(["-c", install]), d));
    let accepts = |branch: &str, answer: &str| {
        let head = format!("refs/heads/{branch}");
        assert!(git(d, &["symbolic-ref", "HEAD", &head]));
        let hook = r#"PATH="$PWD/bin:$PATH" sh .git/hooks/pre-commit"#;
        run(
            Command::new("sh").args(["-c", hook]).env("ANSWER", answer),
            d,
        )
    };
    assert!(accepts("main", "echo 1"));
    assert!(accepts("main", "echo 12"));
    assert!(accepts("work/PMAT-12", "echo 0"), "the branch is a ticket");
    for branch in ["main", "12", "work/PMAT-", "work/PMAT-1-x", "PMAT-1"] {
        assert!(!accepts(branch, "echo 0"), "{branch}");
    }
    assert!(!accepts("main", "exit 1"), "there is no roadmap");
    assert!(!accepts("main", "echo unexpected"));
}

/// `main` and `feat`, each one commit past their base, `feat` checked out under
/// the enforced hooks. The pre-commit hook is removed: it asks a live `pmat` for
/// an active ticket and is not under test.
async fn diverged_repo() -> tempfile::TempDir {
    let tmp = roadmap_repo();
    let d = tmp.path();
    assert!(git(d, &["symbolic-ref", "HEAD", "refs/heads/main"]));
    assert!(commit(d, "base"));
    assert!(git(d, &["checkout", "-q", "-b", "feat"]));
    assert!(commit(d, "feature"));
    assert!(git(d, &["checkout", "-q", "main"]));
    assert!(commit(d, "mainline"));
    assert!(git(d, &["checkout", "-q", "feat"]));
    enforce(d, false).await;
    std::fs::remove_file(d.join(".git/hooks/pre-commit")).expect("pre-commit");
    tmp
}

#[tokio::test]
async fn the_enforced_hook_passes_the_merges_cb2113_does_not_judge() {
    let tmp = diverged_repo().await;
    let d = tmp.path();
    assert!(!commit(d, "no trailer"), "a normal commit is still judged");
    assert!(git(d, &["merge", "--no-edit", "main"]), "git merge");
    assert!(git(d, &["reset", "-q", "--hard", "HEAD^1"]));
    assert!(git(d, &["merge", "--no-commit", "main"]));
    assert!(
        git(d, &["commit", "--no-edit"]),
        "git commit ending a merge"
    );
    assert!(git(d, &["checkout", "-q", "-b", "topic"]));
    assert!(commit(d, "topic\n\nPmat-Ticket: PMAT-1"));
    assert!(git(d, &["checkout", "-q", "feat"]));
    assert!(
        git(d, &["merge", "--no-ff", "--no-edit", "topic"]),
        "a --no-ff merge of a branch that could fast-forward"
    );
}

#[tokio::test]
async fn a_merge_head_that_adds_no_parent_does_not_exempt_a_commit() {
    let tmp = diverged_repo().await;
    let d = tmp.path();
    assert!(git(d, &["checkout", "-q", "-b", "ahead"]));
    assert!(commit(d, "ahead\n\nPmat-Ticket: PMAT-1"));
    assert!(git(d, &["checkout", "-q", "feat"]));
    // git drops a parent that is an ancestor or descendant of the other
    for rev in ["HEAD~1", "HEAD", "ahead"] {
        let oid = Command::new("git")
            .args(["rev-parse", rev])
            .current_dir(d)
            .output()
            .expect("rev-parse");
        std::fs::write(d.join(".git/MERGE_HEAD"), oid.stdout).expect("MERGE_HEAD");
        assert!(!commit(d, "no trailer"), "MERGE_HEAD={rev}");
    }
    for junk in ["", "not-an-object\n"] {
        std::fs::write(d.join(".git/MERGE_HEAD"), junk).expect("MERGE_HEAD");
        assert!(
            !commit_msg_accepts(d, "no trailer\n"),
            "MERGE_HEAD={junk:?}"
        );
    }
}

#[tokio::test]
async fn a_forged_no_ff_state_naming_no_other_commit_is_refused() {
    let tmp = diverged_repo().await;
    let d = tmp.path();
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(d)
        .output()
        .expect("rev-parse");
    std::fs::write(d.join(".git/MERGE_MODE"), "no-ff").expect("MERGE_MODE");
    for forged in [head.stdout.as_slice(), b"not-an-object\n"] {
        std::fs::write(d.join(".git/MERGE_HEAD"), forged).expect("MERGE_HEAD");
        assert!(!commit_msg_accepts(d, "no trailer\n"));
    }
}

/// GH-2729: `comply enforce --disable` deleted a hook that had been edited, without a copy.
#[tokio::test]
async fn disable_saves_an_edited_hook() {
    let tmp = roadmap_repo();
    enforce(tmp.path(), false).await;
    let hooks = tmp.path().join(".git/hooks");
    let edited = std::fs::read_to_string(hooks.join("pre-push")).expect("read") + "# mine\n";
    std::fs::write(hooks.join("pre-push"), &edited).expect("edit");
    enforce(tmp.path(), true).await;
    let copy = hooks.join("pre-push.pmat-backup");
    assert_eq!(std::fs::read_to_string(copy).expect("copy"), edited);
    let left = std::fs::read_dir(&hooks).expect("list").count();
    assert_eq!(left, 1, "the hooks nobody edited leave nothing behind");
}

/// `hooks install` writes a commit-msg hook without `--strict`. It is as generated, so no copy.
#[tokio::test]
async fn disable_knows_the_commit_msg_hook_of_hooks_install() {
    use crate::cli::handlers::hooks_command_handlers::HooksCommand;
    let tmp = roadmap_repo();
    let hooks = tmp.path().join(".git/hooks");
    std::fs::write(
        hooks.join("commit-msg"),
        HooksCommand::commit_msg_hook(false),
    )
    .expect("hook");
    enforce(tmp.path(), true).await;
    let left = std::fs::read_dir(&hooks).expect("list").count();
    assert_eq!(left, 0, "the hook is gone and left no copy");
}
