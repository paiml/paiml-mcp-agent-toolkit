// Sprint initialization commands
// Included from mod.rs - shares parent module scope

async fn init_sprint(
    roadmap_path: &Path,
    version: &str,
    title: &str,
    duration_days: u32,
    priority: &str,
) -> Result<()> {
    println!("📋 Initializing sprint {version} - {title}");

    let text = match std::fs::read_to_string(roadmap_path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            "# PMAT Development Roadmap\n\n".to_string()
        }
        text => text
            .with_context(|| format!("Failed to read roadmap from {}", roadmap_path.display()))?,
    };
    let roadmap = parser::parse_roadmap(&text)?;
    if roadmap.sprints.contains_key(version) {
        anyhow::bail!("Sprint {version} is already in {}", roadmap_path.display());
    }

    let sprint = Sprint {
        version: version.to_string(),
        title: title.to_string(),
        start_date: Timestamp::now(),
        end_date: Timestamp::now()
            .checked_add(jiff::SignedDuration::from_hours(24 * i64::from(duration_days)))
            .with_context(|| format!("A sprint of {duration_days} days is too long"))?,
        priority: Priority::from_str(priority).unwrap_or(Priority::P0),
        tasks: Vec::new(),
        definition_of_done: vec![
            "All tasks completed".to_string(),
            "Quality gates passed".to_string(),
            "Documentation updated".to_string(),
            "Tests passing".to_string(),
            "Changelog updated".to_string(),
        ],
        quality_gates: vec![
            "Complexity ≤ 20".to_string(),
            "SATD = 0".to_string(),
            "Coverage ≥ 80%".to_string(),
        ],
    };

    let text = parser::add_sprint(&text, &sprint, roadmap.current_sprint.is_none())?;
    if !parser::parse_roadmap(&text)?.sprints.contains_key(version) {
        anyhow::bail!("Invalid version '{version}'. Expected a version like v1.2.3");
    }
    if let Some(folder) = roadmap_path.parent() {
        std::fs::create_dir_all(folder)
            .with_context(|| format!("Failed to create {}", folder.display()))?;
    }
    std::fs::write(roadmap_path, text)
        .with_context(|| format!("Failed to write roadmap to {}", roadmap_path.display()))?;

    println!("✅ Sprint {version} initialized successfully");
    println!("📝 Roadmap updated at: {}", roadmap_path.display());

    Ok(())
}

