// Roadmap impl methods: file I/O, sprint/task lookup, and status updates.

impl Roadmap {
    /// Load roadmap from a markdown file
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn from_file(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read roadmap from {}", path.display()))?;
        parser::parse_roadmap(&content)
    }

    /// Get a specific sprint
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn get_sprint(&self, sprint_id: &str) -> Option<&Sprint> {
        self.sprints.get(sprint_id)
    }

    /// Get a specific task across all sprints
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn get_task(&self, task_id: &str) -> Option<&Task> {
        for sprint in self.sprints.values() {
            if let Some(task) = sprint.tasks.iter().find(|t| t.id == task_id) {
                return Some(task);
            }
        }
        self.backlog.iter().find(|t| t.id == task_id)
    }

}
