// Task lifecycle commands (start, complete)
// Included from mod.rs - shares parent module scope

async fn start_task(
    roadmap_path: &Path,
    task_id: &str,
    create_branch: bool,
    config: &RoadmapConfig,
) -> Result<()> {
    println!("🚀 Starting task {task_id}");

    let mut roadmap = Roadmap::from_file(roadmap_path)?;

    // Update task status
    roadmap.update_task_status(task_id, TaskStatus::InProgress)?;
    roadmap.to_file(roadmap_path)?;

    println!("✅ Task {task_id} status updated to: 🚧 In Progress");

    // Create git branch if requested
    if create_branch && config.git.create_branches {
        let branch_name = config
            .git
            .branch_pattern
            .replace("{task_id}", &task_id.to_lowercase());

        println!("🌿 Creating branch: {branch_name}");
        std::process::Command::new("git")
            .args(["checkout", "-b", &branch_name])
            .output()
            .context("Failed to create git branch")?;

        println!("✅ Branch created and checked out: {branch_name}");
    }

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

    let mut roadmap = Roadmap::from_file(roadmap_path)?;

    // Update task status
    roadmap.update_task_status(task_id, TaskStatus::Completed)?;
    roadmap.to_file(roadmap_path)?;

    println!("✅ Task {task_id} completed successfully");

    // Create completion commit if configured
    if config.git.require_quality_check {
        let message = config
            .git
            .commit_pattern
            .replace("{task_id}", task_id)
            .replace("{message}", "Complete implementation");
        // PMAT-900001: commit_pattern is user config; never let it mint a close.
        let message = crate::services::closing_keywords::neutralise(&message);

        println!("📝 Creating commit: {message}");
        std::process::Command::new("git")
            .args(["add", "-A"])
            .output()?;

        std::process::Command::new("git")
            .args(["commit", "-m", &message])
            .output()?;

        println!("✅ Changes committed");
    }

    Ok(())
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
}
