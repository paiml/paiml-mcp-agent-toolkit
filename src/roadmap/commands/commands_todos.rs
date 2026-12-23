// Todo generation commands
// Included from mod.rs - shares parent module scope

async fn generate_todos(
    roadmap_path: &Path,
    sprint_id: Option<&str>,
    output_path: &Path,
    include_quality_gates: bool,
    config: &RoadmapConfig,
) -> Result<()> {
    println!("🔄 Generating PDMT todos from roadmap...");

    let roadmap = Roadmap::from_file(roadmap_path)?;

    let sprint_id = sprint_id
        .or(roadmap.current_sprint.as_deref())
        .context("No sprint specified and no current sprint found")?;

    let sprint = roadmap
        .get_sprint(sprint_id)
        .context(format!("Sprint {sprint_id} not found"))?;

    let generator = generator::RoadmapTodoGenerator::new(config.quality_gates.clone());
    let todos = generator.generate_sprint_todos(sprint).await?;

    println!(
        "📝 Generated {} todos for {} tasks",
        todos.len(),
        sprint.tasks.len()
    );

    let output = if include_quality_gates {
        generator.export_todos_markdown(&todos)
    } else {
        // Simple format without quality details
        let mut simple = String::new();
        for todo in &todos {
            simple.push_str(&format!("- [ ] {}: {}\n", todo.id, todo.description));
        }
        simple
    };

    // The default name: maybe nobody asked to replace the file that has it.
    if output_path.file_name() == Some("todos.md".as_ref()) {
        crate::services::hook_files::write_if_free(output_path, &output, |_| false)?;
    } else {
        std::fs::write(output_path, output)?;
    }
    println!(
        "{}",
        todos_written_line(output_path, todos.len(), include_quality_gates)
    );

    Ok(())
}

/// The confirmation line `roadmap todos` prints after writing its file.
///
/// Names the format and the count (PMAT-688): `--include-quality-gates`
/// changes the file, and the terminal must show which document was written.
fn todos_written_line(output_path: &Path, count: usize, include_quality_gates: bool) -> String {
    use crate::cli::colors as c;
    let format = if include_quality_gates {
        "PDMT with quality gates"
    } else {
        "simple checklist"
    };
    format!(
        "{} Todos written to: {} ({format}, {count} todos)",
        c::colored(c::GREEN, "✅"),
        output_path.display()
    )
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod todos_file_tests {
    use super::*;

    /// GH-2710: `todos.md` is the default name, so nobody asked to replace the file that has it.
    #[tokio::test]
    async fn another_todos_md_stays() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("roadmap.md");
        let sprint = Sprint {
            version: "v1".to_string(),
            title: "Sprint".to_string(),
            start_date: Utc::now(),
            end_date: Utc::now(),
            priority: Priority::P0,
            tasks: vec![],
            definition_of_done: vec![],
            quality_gates: vec![],
        };
        let roadmap = Roadmap {
            current_sprint: None,
            sprints: HashMap::from([("v1".to_string(), sprint)]),
            backlog: vec![],
            completed_sprints: vec![],
        };
        roadmap.to_file(&path).expect("roadmap");
        let config = RoadmapConfig::default();
        for (name, stays) in [("todos.md", true), ("named.md", false)] {
            let output = dir.path().join(name);
            std::fs::write(&output, "- [x] mine\n").expect("write");
            let todos = generate_todos(&path, Some("v1"), &output, false, &config).await;
            assert_eq!(todos.is_err(), stays, "{name}");
            let text = std::fs::read_to_string(&output).expect("read");
            assert_eq!(text == "- [x] mine\n", stays, "{name}");
        }
    }
}
