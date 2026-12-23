// Task lifecycle commands (start, complete)
// Included from mod.rs - shares parent module scope

async fn start_task(
    roadmap_path: &Path,
    task_id: &str,
    create_branch: bool,
    config: &RoadmapConfig,
) -> Result<()> {
    println!("🚀 Starting task {task_id}");

    let text = read_with_status(roadmap_path, task_id, TaskStatus::InProgress)?;

    // Before the roadmap changes: git may refuse the branch
    if create_branch {
        let branch_name = config
            .git
            .branch_pattern
            .replace("{task_id}", &task_id.to_lowercase());

        println!("🌿 Creating branch: {branch_name}");
        let git = crate::services::git_snapshot::git_command(folder_of(roadmap_path))
            .args(["checkout", "-b", &branch_name])
            .output()
            .context("Failed to run git")?;
        if !git.status.success() {
            anyhow::bail!(
                "Failed to create branch {branch_name}: {}",
                String::from_utf8_lossy(&git.stderr).trim()
            );
        }

        println!("✅ Branch created and checked out: {branch_name}");
    }

    write_roadmap(roadmap_path, &text)?;
    println!("✅ Task {task_id} status updated to: 🚧 In Progress");
    let roadmap = parser::parse_roadmap(&text)?;

    // Show task details
    if let Some(task) = roadmap.get_task(task_id) {
        println!("\n📋 Task Details:");
        println!("  ID: {}", task.id);
        println!("  Description: {}", task.description);
        println!("  Complexity: {:?}", task.complexity);
        println!("  Priority: {:?}", task.priority);
    }

    Ok(())
}

async fn complete_task(
    roadmap_path: &Path,
    task_id: &str,
    skip_quality_check: bool,
    config: &RoadmapConfig,
) -> Result<()> {
    println!("🏁 Completing task {task_id}");

    // Run quality checks unless skipped
    if !skip_quality_check && config.enforce_quality_gates {
        println!("🔍 Running quality checks...");
        quality_check(task_id, config).await?;
    }

    let text = read_with_status(roadmap_path, task_id, TaskStatus::Completed)?;
    // Before the roadmap changes: the commit holds what differs from here on
    let before = (config.git.require_quality_check)
        .then(|| Snapshot::take(folder_of(roadmap_path), ALL_FILES));
    write_roadmap(roadmap_path, &text)?;

    println!("✅ Task {task_id} is marked as completed");

    // Create completion commit if configured
    match before {
        None => Ok(()),
        Some(Err(reason)) => {
            println!("⚠️  Not committed: {reason}");
            Ok(())
        }
        Some(Ok(before)) => {
            let message = (config.git.commit_pattern)
                .replace("{task_id}", task_id)
                .replace("{message}", "Mark as completed");
            commit_roadmap(&before, &message)
                .with_context(|| format!("{} is updated, but not committed", roadmap_path.display()))
        }
    }
}

/// Commit the roadmap. Your other changes are not in the commit.
fn commit_roadmap(before: &Snapshot, message: &str) -> Result<()> {
    if let Some(commit) = before.commit(message)? {
        println!("✅ Committed the roadmap as {commit}: {message}");
        println!("   Other changes in the working tree are left for you to commit");
    }
    Ok(())
}

/// The roadmap file with a new status for a task.
fn read_with_status(roadmap_path: &Path, task_id: &str, status: TaskStatus) -> Result<String> {
    let text = std::fs::read_to_string(roadmap_path)
        .with_context(|| format!("Failed to read roadmap from {}", roadmap_path.display()))?;
    parser::set_task_status(&text, task_id, status)
}

fn write_roadmap(roadmap_path: &Path, text: &str) -> Result<()> {
    std::fs::write(roadmap_path, text)
        .with_context(|| format!("Failed to write roadmap to {}", roadmap_path.display()))
}

fn folder_of(file: &Path) -> &Path {
    match file.parent() {
        Some(folder) if folder != Path::new("") => folder,
        _ => Path::new("."),
    }
}

/// Start working on a task
fn handle_start(task_id: String, create_branch: bool) -> Result<()> {
    // Validate task ID format (basic check)
    if !task_id.starts_with("PMAT-") {
        anyhow::bail!("Invalid task ID format. Expected PMAT-XXXX");
    }

    println!("🚀 Starting work on task: {task_id}");

    if create_branch {
        create_task_branch(&task_id);
    }

    println!("✅ Task {task_id} is now active");
    Ok(())
}

/// Create the `feature/<task>` branch; git failures are reported, not returned.
fn create_task_branch(task_id: &str) {
    let branch_name = format!("feature/{}", task_id.to_lowercase());
    println!("🌿 Creating branch: {branch_name}");

    // Attempt to create git branch (may fail in test environment)
    let result = std::process::Command::new("git")
        .args(["checkout", "-b", &branch_name])
        .output();

    match result {
        Ok(output) if output.status.success() => {
            println!("✅ Branch created successfully");
        }
        Ok(_) => {
            println!("⚠️ Branch creation attempted but may have failed");
        }
        Err(_) => {
            println!("⚠️ Git not available or branch creation failed");
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod roadmap_commands_tasks_wave2_tests {
    use super::*;

    #[tokio::test]
    async fn test_start_and_complete_task_and_handle_start_validation() {
        assert!(handle_start("INVALID-1".to_string(), false).is_err());
        handle_start("PMAT-9001".to_string(), false).expect("valid PMAT id succeeds");

        let dir = tempfile::tempdir().expect("tempdir");
        let roadmap_path = dir.path().join("roadmap.md");
        let now = chrono::Utc::now();
        let sprint = crate::roadmap::Sprint {
            version: "v3.75.0".to_string(),
            title: "Wave 2".to_string(),
            start_date: now,
            end_date: now,
            priority: crate::roadmap::Priority::P1,
            tasks: vec![crate::roadmap::Task {
                id: "PMAT-9001".to_string(),
                description: "Cover roadmap task commands".to_string(),
                status: TaskStatus::Planned,
                complexity: crate::roadmap::Complexity::Low,
                priority: crate::roadmap::Priority::P1,
                assignee: None,
                started_at: None,
                completed_at: None,
            }],
            definition_of_done: vec![],
            quality_gates: vec![],
        };
        let mut sprints = std::collections::HashMap::new();
        sprints.insert("v3.75.0".to_string(), sprint);
        let roadmap = Roadmap {
            current_sprint: Some("v3.75.0".to_string()),
            sprints,
            backlog: vec![],
            completed_sprints: vec![],
        };
        roadmap.to_file(&roadmap_path).expect("write roadmap");

        let mut cfg = RoadmapConfig::default();
        cfg.git.create_branches = false;
        cfg.git.require_quality_check = false;
        cfg.enforce_quality_gates = false;

        start_task(&roadmap_path, "PMAT-9001", false, &cfg)
            .await
            .expect("start_task succeeds");
        let after_start = Roadmap::from_file(&roadmap_path).expect("reload roadmap");
        assert_eq!(
            after_start.get_task("PMAT-9001").expect("task").status,
            TaskStatus::InProgress
        );

        complete_task(&roadmap_path, "PMAT-9001", true, &cfg)
            .await
            .expect("complete_task succeeds");
        let after_done = Roadmap::from_file(&roadmap_path).expect("reload roadmap");
        assert_eq!(
            after_done.get_task("PMAT-9001").expect("task").status,
            TaskStatus::Completed
        );
    }

    const FILE: &str = "# Ours\n\n## Current Sprint: v1.2.0 First\n\n\
        | ID | Description | Status | Complexity | Priority |\n\
        |----|-------------|--------|------------|----------|\n\
        | PMAT-1001 | One | \u{1f4cb} | Low | P1 |\n\nOur notes.\n";

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = crate::services::git_snapshot::git_command(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A repository with a committed roadmap, no template hooks and an identity.
    fn repository() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        git(dir.path(), &["init", "-q", "--template="]);
        git(dir.path(), &["config", "user.name", "t"]);
        git(dir.path(), &["config", "user.email", "t@example.invalid"]);
        git(dir.path(), &["config", "commit.gpgsign", "false"]);
        git(dir.path(), &["config", "core.hooksPath", ".git/hooks"]);
        let path = dir.path().join("roadmap.md");
        std::fs::write(&path, FILE).expect("write roadmap");
        std::fs::write(dir.path().join("mine.txt"), "1").expect("write");
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-q", "-m", "first"]);
        (dir, path)
    }

    /// GH-2710: `git add -A` put everything into the commit, and its failure was not seen.
    #[tokio::test]
    async fn complete_commits_the_roadmap_and_nothing_else() {
        let (dir, path) = repository();
        std::fs::write(dir.path().join("mine.txt"), "2").expect("write");
        std::fs::write(dir.path().join("new.txt"), "3").expect("write");

        complete_task(&path, "PMAT-1001", true, &RoadmapConfig::default())
            .await
            .expect("complete");

        let done = FILE.replace('\u{1f4cb}', "\u{2705}");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), done);
        let files = git(dir.path(), &["show", "--name-only", "--format=%s", "HEAD"]);
        assert!(files.starts_with("PMAT-1001"), "{files}");
        assert!(files.ends_with("\n\nroadmap.md"), "{files}");
        // `-unormal`: the user's git configuration can hide new files.
        let status = git(dir.path(), &["status", "--porcelain", "-unormal"]);
        assert_eq!(status, "M mine.txt\n?? new.txt");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_commit_is_an_error() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, path) = repository();
        let hook = dir.path().join(".git/hooks/pre-commit");
        std::fs::create_dir_all(dir.path().join(".git/hooks")).expect("hooks");
        std::fs::write(&hook, "#!/bin/sh\necho not today\nexit 1\n").expect("hook");
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("mode");

        let refused = complete_task(&path, "PMAT-1001", true, &RoadmapConfig::default())
            .await
            .expect_err("the hook refuses");
        assert!(format!("{refused:#}").contains("not today"), "{refused:#}");
        assert_eq!(git(dir.path(), &["log", "--format=%s"]), "first");
    }

    /// `roadmap start --create-branch` made no branch, and said nothing.
    #[tokio::test]
    async fn start_creates_the_branch_or_changes_nothing() {
        let (dir, path) = repository();
        let config = RoadmapConfig::default();
        start_task(&path, "PMAT-1001", true, &config).await.expect("start");
        let branch = git(dir.path(), &["symbolic-ref", "--short", "HEAD"]);
        assert_eq!(branch, "feature/pmat-1001");
        let started = FILE.replace('\u{1f4cb}', "\u{1f6a7}");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), started);

        std::fs::write(&path, FILE).expect("write");
        let twice = start_task(&path, "PMAT-1001", true, &config).await;
        assert!(twice.is_err(), "the branch exists already");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), FILE);
    }

    /// GH-2710: a second sprint replaced the notes, and the same one its own tasks.
    #[tokio::test]
    async fn init_adds_a_sprint_and_keeps_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("docs/roadmap.md");
        init_sprint(&path, "v1.0.0", "First", 14, "P1").await.expect("a new file");
        std::fs::write(&path, FILE).expect("write");

        init_sprint(&path, "v1.3.0", "Second", 14, "P1").await.expect("init");
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.starts_with(FILE), "{text}");
        assert!(text.contains("## Next Sprint: v1.3.0 Second\n"), "{text}");
        for version in ["v1.2.0", "1.4"] {
            assert!(init_sprint(&path, version, "Again", 14, "P1").await.is_err());
        }
        assert_eq!(std::fs::read_to_string(&path).expect("read"), text);
    }
}
