// Unit tests and property tests for generator module
// Included by generator.rs - shares parent module scope

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn test_quality_requirements_default() {
        let qr = QualityRequirements::default();

        assert_eq!(qr.max_complexity, 20);
        assert_eq!(qr.min_test_coverage, 80);
        assert!(qr.required_docs);
        assert_eq!(qr.satd_allowed, 0);
        assert!(qr.lint_compliance);
    }

    #[test]
    fn test_quality_enforced_todo_creation() {
        let todo = QualityEnforcedTodo {
            id: "todo-001".to_string(),
            task_id: "PMAT-1001".to_string(),
            description: "Implement feature X".to_string(),
            implementation_spec: "Create module with tests".to_string(),
            quality_requirements: QualityRequirements::default(),
            validation_commands: vec!["cargo test".to_string()],
            success_criteria: vec!["All tests pass".to_string()],
            estimated_time: Duration::from_secs(4 * 3600),
            dependencies: vec![],
        };

        assert_eq!(todo.id, "todo-001");
        assert_eq!(todo.task_id, "PMAT-1001");
        assert!(todo.description.contains("feature X"));
        assert_eq!(todo.validation_commands.len(), 1);
        assert_eq!(todo.success_criteria.len(), 1);
    }

    #[test]
    fn test_roadmap_todo_generator_new() {
        let config = QualityGateConfig::default();
        let generator = RoadmapTodoGenerator::new(config.clone());

        // Verify generator is created properly
        assert_eq!(generator.quality_config.coverage_min, config.coverage_min);
    }

    /// `pmat roadmap todos` wrote two commands into every todo that pmat refuses.
    #[tokio::test]
    async fn the_commands_in_a_todo_are_accepted() {
        let generator = RoadmapTodoGenerator::new(QualityGateConfig::default());
        let task = Task {
            id: "PMAT-4001".to_string(),
            description: "Parse the file".to_string(),
            status: TaskStatus::Planned,
            complexity: Complexity::Medium,
            priority: Priority::P1,
            assignee: None,
            started_at: None,
            completed_at: None,
        };
        let todos = generator.generate_task_todos(&task).await.expect("todos");
        assert!(!todos.is_empty());
        for command in todos.iter().flat_map(|todo| &todo.validation_commands) {
            if command.starts_with("pmat ") {
                let refused =
                    crate::cli::readme_commands_tests::refused_commands(&format!("`{command}`"));
                assert_eq!(refused, Vec::<String>::new());
            }
        }
    }

    #[test]
    fn test_format_todos_as_markdown() {
        let config = QualityGateConfig::default();
        let generator = RoadmapTodoGenerator::new(config);

        let todos = vec![QualityEnforcedTodo {
            id: "todo-001".to_string(),
            task_id: "PMAT-7001".to_string(),
            description: "Test todo 1".to_string(),
            implementation_spec: "Implement with TDD".to_string(),
            quality_requirements: QualityRequirements::default(),
            validation_commands: vec!["cargo test".to_string()],
            success_criteria: vec!["Tests pass".to_string()],
            estimated_time: Duration::from_secs(2 * 3600),
            dependencies: vec![],
        }];

        let markdown = generator.format_todos_as_markdown(&todos);

        assert!(markdown.contains("PMAT-7001"));
        assert!(markdown.contains("Test todo 1"));
        assert!(markdown.contains("cargo test"));
        assert!(markdown.contains("Tests pass"));
    }

    #[test]
    fn test_quality_requirements_serialization() {
        let qr = QualityRequirements {
            max_complexity: 15,
            min_test_coverage: 90,
            required_docs: false,
            satd_allowed: 0,
            lint_compliance: true,
        };

        let json = serde_json::to_string(&qr).unwrap();
        let deserialized: QualityRequirements = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.max_complexity, 15);
        assert_eq!(deserialized.min_test_coverage, 90);
        assert!(!deserialized.required_docs);
        assert_eq!(deserialized.satd_allowed, 0);
        assert!(deserialized.lint_compliance);
    }
}

