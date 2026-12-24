//! GH-2710: kaizen undoes and commits its own changes, never the user's.
//!
//! The repositories are real. Shell scripts stand in for `cargo` and `claude`.
#![cfg(unix)]
use super::scanning::{scan_clippy, scan_rustfmt};
use super::{fix_crate, FindingSource, Fixed, KaizenConfig, KaizenFinding};
use crate::cli::commands::KaizenOutputFormat;
use crate::services::agent_context::function_index::GIT_DISCOVERY_ENV;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(program: &str, dir: &Path, args: &[&str]) -> std::process::Output {
    let mut cmd = Command::new(program);
    for var in GIT_DISCOVERY_ENV {
        cmd.env_remove(var);
    }
    cmd.args(args).current_dir(dir).output().expect("spawn")
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = run("git", dir, args);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?}: {stderr}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn write(path: &Path, text: &str) {
    let name = path.display().to_string();
    std::fs::write(path, text).expect(&name);
}

/// A project with uncommitted work, and the folder with the stand-ins for the tools.
struct Project {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    tools: PathBuf,
}

/// `git status` for the user's work in a new [`Project`].
const USERS_WORK: &str = "A  notes.txt\n M src/b.rs\n?? src/c.rs\n";

impl Project {
    fn new() -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (dir, tools) = (tmp.path().join("repo"), tmp.path().join("tools"));
        std::fs::create_dir_all(dir.join("src")).expect("src");
        std::fs::create_dir_all(&tools).expect("tools");
        git(&dir, &["init", "-q", "--template="]);
        for (key, value) in [
            ("user.name", "test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            git(&dir, &["config", key, value]);
        }
        for file in ["a", "b", "gone"] {
            write(&dir.join(format!("src/{file}.rs")), "committed\n");
        }
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "init"]);
        let project = Self {
            _tmp: tmp,
            dir,
            tools,
        };
        project.add_users_work();
        project
    }

    fn add_users_work(&self) {
        write(&self.dir.join("src/b.rs"), "committed\nmine\n");
        write(&self.dir.join("src/c.rs"), "mine\n");
        write(&self.dir.join("notes.txt"), "mine\n");
        git(&self.dir, &["add", "notes.txt"]);
        assert_eq!(self.status(), USERS_WORK);
    }

    /// `-unormal`: the user's git configuration can hide new files.
    fn status(&self) -> String {
        git(&self.dir, &["status", "--porcelain", "-unormal"])
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.dir.join(file)).unwrap_or_default()
    }

    /// The message and the files of the last commit.
    fn last_commit(&self) -> String {
        git(&self.dir, &["show", "--name-only", "--format=%s", "HEAD"])
    }

    /// clippy warns once for each file in `files`.
    fn warn_about(&self, files: &[&str]) {
        let warnings: Vec<_> = files
            .iter()
            .map(|file| {
                serde_json::json!({"reason": "compiler-message", "message": {
                    "level": "warning", "code": {"code": "dead_code"},
                    "rendered": "warning: unused\n", "spans": [{"file_name": file}],
                }})
                .to_string()
            })
            .collect();
        write(&self.tools.join("warnings"), &warnings.join("\n"));
    }

    /// Stand-ins: `$T` is their folder, and an emptied `$T/warnings` a project without any.
    fn tool(&self, name: &str, script: &str) {
        let tools = self.tools.display();
        write(&self.tools.join(name), &format!("T='{tools}'\n{script}\n"));
    }

    fn cargo(&self, fix: &str, check: &str) {
        let script = format!(
            "case \"$*\" in\n\
             'clippy --fix'*) {fix} ;;\n\
             clippy*) cat \"$T/warnings\" ;;\n\
             check*) {check} ;;\n\
             esac"
        );
        self.tool("cargo", &script);
    }

    fn started(&self, name: &str) -> Command {
        let mut cmd = Command::new("sh");
        for var in GIT_DISCOVERY_ENV {
            cmd.env_remove(var);
        }
        cmd.arg(self.tools.join(name));
        cmd
    }

    fn scan(&self) -> Vec<KaizenFinding> {
        scan_clippy(&self.dir, &|name| self.started(name)).expect("clippy")
    }

    fn fix(&self, findings: &mut [KaizenFinding], auto_agent: bool) -> Fixed {
        let config = KaizenConfig {
            path: self.dir.clone(),
            dry_run: false,
            commit: true,
            create_issues: false,
            push: false,
            auto_agent,
            max_agents: 3,
            format: KaizenOutputFormat::Text,
            output: None,
            skip_clippy: false,
            skip_fmt: true,
            skip_comply: true,
            skip_github: true,
            skip_defects: true,
            cross_stack: false,
        };
        let tools = |name: &str| self.started(name);
        fix_crate(&self.dir, None, findings, &config, &tools).expect("fix")
    }
}

/// What the stand-ins do when they break something.
const DAMAGE: &str = "for f in a b c; do echo broken > src/$f.rs; done; \
                      rm src/gone.rs; echo made > src/made.rs";

#[test]
fn a_failed_fix_is_undone_and_uncommitted_work_stays() {
    for (fix, check) in [
        (format!("{DAMAGE}; exit 1"), "exit 0"),
        (DAMAGE.to_string(), "exit 1"),
        // clippy reports the same warning again: nothing is fixed.
        (DAMAGE.to_string(), "exit 0"),
    ] {
        let mut project = Project::new();
        project.warn_about(&["src/a.rs"]);
        project.cargo(&fix, check);
        let mut findings = project.scan();
        let fixed = project.fix(&mut findings, false);
        assert_eq!((fixed.auto, fixed.commit), (0, None), "{fix} / {check}");
        assert!(!findings[0].fix_applied);
        for file in ["src/a.rs", "src/gone.rs"] {
            assert_eq!(project.read(file), "committed\n", "{file}");
        }
        assert_eq!(project.read("src/b.rs"), "committed\nmine\n");
        assert_eq!(project.read("src/c.rs"), "mine\n");
        // A new file could be the user's too, so it is not deleted.
        assert_eq!(project.status(), format!("{USERS_WORK}?? src/made.rs\n"));
        assert_eq!(project.last_commit().lines().next(), Some("init"));

        // The same in a linked worktree, whose index is elsewhere.
        let linked = project.dir.with_file_name("linked");
        let linked_dir = linked.to_string_lossy();
        git(
            &project.dir,
            &["worktree", "add", "-q", "--detach", &linked_dir],
        );
        project.dir = linked;
        project.add_users_work();
        project.fix(&mut findings, false);
        assert_eq!(project.status(), format!("{USERS_WORK}?? src/made.rs\n"));
        assert_eq!(project.read("src/b.rs"), "committed\nmine\n");
    }
}

#[test]
fn a_commit_holds_the_fixes_and_none_of_the_users_changes() {
    let project = Project::new();
    project.warn_about(&["src/a.rs", "src/b.rs"]);
    project.cargo(
        ": > \"$T/warnings\"; for f in a b; do echo fixed >> src/$f.rs; done",
        "exit 0",
    );
    let mut findings = project.scan();
    let fixed = project.fix(&mut findings, false);
    assert_eq!(fixed.auto, 2);
    assert!(fixed.commit.is_some());
    assert_eq!(
        project.last_commit(),
        "kaizen: auto-fix 2 issues\n\nsrc/a.rs\n"
    );
    // b.rs had uncommitted changes, so the fix in it waits for the user's commit.
    assert_eq!(project.status(), USERS_WORK);
    assert_eq!(project.read("src/b.rs"), "committed\nmine\nfixed\n");
    let left: Vec<_> = std::fs::read_dir(project.dir.join(".git"))
        .expect("git dir")
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .filter(|name| name.contains("pmat"))
        .collect();
    assert!(left.is_empty(), "left behind: {left:?}");
}

#[test]
fn only_a_warning_that_is_gone_counts_as_fixed() {
    let project = Project::new();
    project.warn_about(&["src/a.rs", "src/a.rs", "src/b.rs"]);
    project.cargo(
        "echo fixed >> src/a.rs; cp \"$T/left\" \"$T/warnings\"",
        "exit 0",
    );
    let mut findings = project.scan();
    project.warn_about(&["src/a.rs"]);
    std::fs::rename(project.tools.join("warnings"), project.tools.join("left")).expect("left");
    let fixed = project.fix(&mut findings, false);
    assert_eq!(fixed.auto, 2);
    let open: Vec<_> = findings.iter().filter(|f| !f.fix_applied).collect();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].file.as_deref(), Some("src/a.rs"));
}

#[test]
fn a_refused_commit_keeps_the_fixes_and_the_index() {
    let project = Project::new();
    let hooks = project.dir.join(".git/hooks");
    std::fs::create_dir_all(&hooks).expect("hooks");
    write(
        &hooks.join("pre-commit"),
        "#!/bin/sh\necho not today\nexit 1\n",
    );
    run("chmod", &hooks, &["+x", "pre-commit"]);
    project.warn_about(&["src/a.rs"]);
    project.cargo(
        ": > \"$T/warnings\"; echo fixed >> src/a.rs; echo made > src/made.rs",
        "exit 0",
    );
    let mut findings = project.scan();
    let fixed = project.fix(&mut findings, false);
    assert_eq!((fixed.auto, fixed.commit), (1, None));
    assert!(fixed.commit_failed);
    assert_eq!(project.read("src/a.rs"), "committed\nfixed\n");
    let status = "A  notes.txt\n M src/a.rs\n M src/b.rs\n?? src/c.rs\n?? src/made.rs\n";
    assert_eq!(project.status(), status);
}

fn work_for_an_agent() -> [KaizenFinding; 1] {
    [KaizenFinding {
        source: FindingSource::Defects,
        severity: super::FindingSeverity::High,
        category: "defect::X".to_string(),
        message: "a defect".to_string(),
        file: None,
        auto_fixable: false,
        agent_fixable: true,
        fix_applied: false,
        agent_prompt: Some("fix it".to_string()),
        suspiciousness_score: None,
        crate_name: None,
    }]
}

#[test]
fn an_agent_fixed_something_only_if_it_worked_and_changed_files() {
    for (agent, check) in [
        (
            format!("{DAMAGE}; echo broken > notes.txt; exit 1"),
            "exit 0",
        ),
        (format!("{DAMAGE}; echo broken > notes.txt"), "exit 1"),
        ("exit 0".to_string(), "exit 0"),
    ] {
        let project = Project::new();
        project.tool("claude", &agent);
        project.cargo("exit 1", check);
        let mut findings = work_for_an_agent();
        let fixed = project.fix(&mut findings, true);
        assert_eq!((fixed.agent, fixed.commit), (0, None), "{agent} / {check}");
        assert!(!findings[0].fix_applied);
        assert_eq!(project.status().replace("?? src/made.rs\n", ""), USERS_WORK);
        assert_eq!(project.read("notes.txt"), "mine\n");
        assert_eq!(project.read("src/b.rs"), "committed\nmine\n");
    }
}

/// The commit of the safe fixes hid that the next one was refused.
#[test]
fn a_refused_commit_after_another_one_is_known() {
    let project = Project::new();
    let hooks = project.dir.join(".git/hooks");
    std::fs::create_dir_all(&hooks).expect("hooks");
    write(
        &hooks.join("commit-msg"),
        "#!/bin/sh\n! grep -q agent \"$1\"\n",
    );
    run("chmod", &hooks, &["+x", "commit-msg"]);
    project.warn_about(&["src/a.rs"]);
    project.cargo(": > \"$T/warnings\"; echo fixed >> src/a.rs", "exit 0");
    project.tool("claude", "echo made > src/made.rs");
    let mut findings = project.scan();
    findings.extend(work_for_an_agent());
    let fixed = project.fix(&mut findings, true);
    assert_eq!((fixed.auto, fixed.agent), (1, 1));
    assert!(fixed.commit.is_some() && fixed.commit_failed);
    assert_eq!(
        project.last_commit(),
        "kaizen: auto-fix 1 issues\n\nsrc/a.rs\n"
    );
}

#[test]
fn an_agents_work_is_committed_unless_it_did_that_itself() {
    let project = Project::new();
    let big = std::fs::File::create(project.dir.join("big.bin")).expect("big.bin");
    big.set_len(11 * 1024 * 1024).expect("size");
    project.cargo("exit 1", "exit 0");
    project.tool(
        "claude",
        "echo made > src/made.rs; echo x >> big.bin; rm src/gone.rs",
    );
    let fixed = project.fix(&mut work_for_an_agent(), true);
    assert_eq!(fixed.agent, 1);
    assert!(fixed.commit.is_some());
    let expected = "kaizen(agent): fix defect::X\n\nsrc/gone.rs\nsrc/made.rs\n";
    assert_eq!(project.last_commit(), expected);
    let status = USERS_WORK.replace("?? src", "?? big.bin\n?? src");
    assert_eq!(project.status(), status);

    project.tool(
        "claude",
        "echo own >> src/a.rs; git commit -q -m own src/a.rs",
    );
    let fixed = project.fix(&mut work_for_an_agent(), true);
    assert_eq!((fixed.agent, fixed.commit), (1, None));
    assert_eq!(project.last_commit(), "own\n\nsrc/a.rs\n");
    assert_eq!(project.status(), status);
}

/// Without git kaizen could not undo a failed fix, so it does not start one.
#[test]
fn nothing_is_changed_where_git_cannot_undo_it() {
    let mut project = Project::new();
    project.warn_about(&["src/a.rs"]);
    project.cargo("echo started > \"$T/started\"", "exit 0");
    project.tool("claude", "echo started > \"$T/started\"");
    let mut findings = project.scan();
    write(&project.dir.join(".gitignore"), "/ignored/\n");
    let ignored = project.dir.join("ignored");
    let outside = project.dir.with_file_name("outside");
    for dir in [ignored, outside] {
        std::fs::create_dir_all(&dir).expect("project dir");
        project.dir = dir;
        for (findings, agent) in [(&mut findings[..], false), (&mut work_for_an_agent(), true)] {
            let fixed = project.fix(findings, agent);
            assert_eq!((fixed.auto, fixed.agent, fixed.commit), (0, 0, None));
        }
    }
    assert!(!project.tools.join("started").exists());
}

#[test]
fn a_project_the_tools_cannot_check_is_an_error_not_a_clean_scan() {
    let project = Project::new();
    let tools = |name: &str| project.started(name);
    let error = r#"{"reason":"compiler-message","message":{"level":"error","rendered":"error[E0432]: unresolved import\n --> src/a.rs"}}"#;
    project.tool("cargo", &format!("printf '%s\\n' '{error}'; exit 101"));
    let failure = scan_clippy(&project.dir, &tools).expect_err("does not compile");
    let message = failure.to_string();
    assert!(
        message.contains("error[E0432]: unresolved import"),
        "{message}"
    );
    assert!(message.contains("--skip-clippy"), "{message}");

    project.tool("cargo", "echo 'no such command: clippy' >&2; exit 101");
    let failure = scan_clippy(&project.dir, &tools).expect_err("no clippy");
    assert!(failure.to_string().contains("no such command"), "{failure}");
    let failure = scan_rustfmt(&project.dir, &tools).expect_err("no rustfmt");
    assert!(failure.to_string().contains("--skip-fmt"), "{failure}");

    // Exit status 1 with a list is how rustfmt names the files it would change.
    project.tool("cargo", "echo src/a.rs; exit 1");
    let findings = scan_rustfmt(&project.dir, &tools).expect("a list of files");
    assert_eq!(findings[0].file.as_deref(), Some("src/a.rs"));
}
