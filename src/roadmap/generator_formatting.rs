// Formatting, async generation, and quality enhancement methods for RoadmapTodoGenerator
// Included by generator.rs - shares parent module scope

impl RoadmapTodoGenerator {
    /// Format todos as markdown
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn format_todos_as_markdown(&self, todos: &[QualityEnforcedTodo]) -> String {
        let mut output = String::new();
        output.push_str("# Quality-Enforced Todo List\n\n");

        for todo in todos {
            output.push_str(&format!("## {} - {}\n\n", todo.task_id, todo.description));
            output.push_str(&format!(
                "**Implementation**: {}\n\n",
                todo.implementation_spec
            ));

            output.push_str("### Validation Commands\n");
            for cmd in &todo.validation_commands {
                output.push_str(&format!("- `{cmd}`\n"));
            }
            output.push('\n');

            output.push_str("### Success Criteria\n");
            for criterion in &todo.success_criteria {
                output.push_str(&format!("- {criterion}\n"));
            }
            output.push_str("\n---\n\n");
        }

        output
    }

    /// Generate todos for an entire sprint (async version)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn generate_sprint_todos(&self, sprint: &Sprint) -> Result<Vec<QualityEnforcedTodo>> {
        let mut todos = Vec::new();

        for task in &sprint.tasks {
            if task.status != TaskStatus::Completed {
                let task_todos = self.generate_task_todos(task).await?;
                todos.extend(task_todos);
            }
        }

        Ok(todos)
    }

    /// Generate todos for a specific task
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn generate_task_todos(&self, task: &Task) -> Result<Vec<QualityEnforcedTodo>> {
        // Generate PDMT todos with deterministic seed
        let quality_config = PdmtQualityConfig {
            enforcement_mode: crate::models::pdmt::EnforcementMode::Strict,
            coverage_threshold: f32::from(self.quality_config.coverage_min),
            max_complexity: self.quality_config.complexity_max,
            require_doctests: self.quality_config.documentation_required,
            require_property_tests: true,
            require_examples: false,
            zero_satd_tolerance: self.quality_config.satd_tolerance == 0,
        };

        let todo_list = self.pdmt_service.generate_todos(
            vec![task.description.clone()],
            Some(task.id.clone()),
            &task.complexity.to_string().to_lowercase(),
            quality_config,
        )?;

        let pdmt_todos = todo_list.todos;

        // Enhance with quality requirements
        let mut quality_todos = Vec::new();
        for (i, pdmt_todo) in pdmt_todos.into_iter().enumerate() {
            let quality_todo = self.enhance_with_quality(task, &pdmt_todo, i)?;
            quality_todos.push(quality_todo);
        }

        Ok(quality_todos)
    }

    /// Enhance a PDMT todo with quality requirements
    fn enhance_with_quality(
        &self,
        task: &Task,
        pdmt_todo: &PdmtTodo,
        index: usize,
    ) -> Result<QualityEnforcedTodo> {
        let mut success_criteria = pdmt_todo.success_criteria.clone();

        // Create validation commands list
        let mut validation_commands = vec![
            pdmt_todo.validation_commands.unit_tests.clone(),
            pdmt_todo.validation_commands.doctests.clone(),
            pdmt_todo.validation_commands.coverage_check.clone(),
            pdmt_todo.validation_commands.quality_proxy.clone(),
        ];

        // Add quality gate validation
        validation_commands.push(format!("pmat roadmap quality-check --task-id {}", task.id));
        validation_commands.push("pmat quality-gate --file-path .".to_string());

        // Add quality success criteria
        success_criteria.push("All quality gates pass".to_string());
        success_criteria.push(format!(
            "Complexity ≤ {}",
            self.quality_config.complexity_max
        ));
        success_criteria.push(format!(
            "Test coverage ≥ {}%",
            self.quality_config.coverage_min
        ));
        success_criteria.push("Zero SATD violations".to_string());

        // Add documentation requirement
        if self.quality_config.documentation_required {
            validation_commands.push("pmat roadmap check-docs".to_string());
            success_criteria.push("Documentation updated".to_string());
        }

        // Add lint compliance
        if self.quality_config.lint_compliance {
            validation_commands.push("make lint".to_string());
            success_criteria.push("Zero lint warnings".to_string());
        }

        Ok(QualityEnforcedTodo {
            id: format!("{}-{:03}", task.id, index + 1),
            task_id: task.id.clone(),
            description: pdmt_todo.content.clone(),
            implementation_spec: pdmt_todo
                .implementation_specs
                .primary_files
                .first()
                .cloned()
                .unwrap_or_default(),
            quality_requirements: QualityRequirements {
                max_complexity: self.quality_config.complexity_max,
                min_test_coverage: self.quality_config.coverage_min,
                required_docs: self.quality_config.documentation_required,
                satd_allowed: self.quality_config.satd_tolerance,
                lint_compliance: self.quality_config.lint_compliance,
            },
            validation_commands,
            success_criteria,
            estimated_time: std::time::Duration::from_secs(3600), // Default 1 hour
            dependencies: pdmt_todo.dependencies.clone(),
        })
    }

    /// Export todos to markdown format
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn export_todos_markdown(&self, todos: &[QualityEnforcedTodo]) -> String {
        let mut output = String::new();

        output.push_str("# Sprint Todos (PDMT Generated)\n\n");
        output.push_str("*Generated with deterministic seeds for reproducibility*\n\n");

        // Group by task
        let mut tasks_map: HashMap<String, Vec<&QualityEnforcedTodo>> = HashMap::new();
        for todo in todos {
            tasks_map
                .entry(todo.task_id.clone())
                .or_default()
                .push(todo);
        }

        for (task_id, task_todos) in tasks_map {
            output.push_str(&format!("## Task {task_id}\n\n"));

            for todo in task_todos {
                output.push_str(&format!("### {} - {}\n\n", todo.id, todo.description));

                if !todo.implementation_spec.is_empty() {
                    output.push_str("**Implementation:**\n");
                    output.push_str(&format!("{}\n\n", todo.implementation_spec));
                }

                output.push_str("**Quality Requirements:**\n");
                output.push_str(&format!(
                    "- Max Complexity: {}\n",
                    todo.quality_requirements.max_complexity
                ));
                output.push_str(&format!(
                    "- Min Test Coverage: {}%\n",
                    todo.quality_requirements.min_test_coverage
                ));
                output.push_str(&format!(
                    "- Documentation Required: {}\n",
                    todo.quality_requirements.required_docs
                ));
                output.push_str(&format!(
                    "- SATD Allowed: {}\n",
                    todo.quality_requirements.satd_allowed
                ));
                output.push_str(&format!(
                    "- Lint Compliance: {}\n\n",
                    todo.quality_requirements.lint_compliance
                ));

                output.push_str("**Validation Commands:**\n```bash\n");
                for cmd in &todo.validation_commands {
                    output.push_str(&format!("{cmd}\n"));
                }
                output.push_str("```\n\n");

                output.push_str("**Success Criteria:**\n");
                for criterion in &todo.success_criteria {
                    output.push_str(&format!("- [ ] {criterion}\n"));
                }
                output.push('\n');

                if !todo.dependencies.is_empty() {
                    output.push_str("**Dependencies:**\n");
                    for dep in &todo.dependencies {
                        output.push_str(&format!("- {dep}\n"));
                    }
                    output.push('\n');
                }

                output.push_str("---\n\n");
            }
        }

        output
    }
}

#[cfg(test)]
mod generator_formatting_coverage_tests {
    use super::*;
    use crate::roadmap::{Complexity, Priority};

    #[tokio::test]
    async fn test_roadmap_todo_generator_formatting_and_async_generation() {
        let gen = RoadmapTodoGenerator::new(QualityGateConfig {
            complexity_max: 15,
            coverage_min: 85,
            documentation_required: true,
            satd_tolerance: 0,
            lint_compliance: true,
        });

        let sprint = Sprint {
            version: "v1.0.0".into(),
            title: "Sprint 1".into(),
            start_date: chrono::Utc::now(),
            end_date: chrono::Utc::now(),
            priority: Priority::P0,
            tasks: vec![
                Task {
                    id: "PMAT-1".into(),
                    description: "Implement parser".into(),
                    status: TaskStatus::InProgress,
                    complexity: Complexity::Medium,
                    priority: Priority::P0,
                    assignee: None,
                    phases: vec![],
                    subtasks: vec![],
                    estimated_hours: Some(2.0),
                    actual_hours: None,
                },
                Task {
                    id: "PMAT-2".into(),
                    description: "Already done".into(),
                    status: TaskStatus::Completed,
                    complexity: Complexity::Low,
                    priority: Priority::P1,
                    assignee: None,
                    phases: vec![],
                    subtasks: vec![],
                    estimated_hours: None,
                    actual_hours: None,
                },
            ],
            definition_of_done: vec![],
            quality_gates: vec![],
        };

        let mut todos = gen.generate_sprint_todos(&sprint).await.expect("sprint todos");
        assert!(!todos.is_empty());
        // Ensure implementation_spec and dependencies branches are both covered
        todos[0].implementation_spec = "src/lib.rs".into();
        todos[0].dependencies = vec!["PMAT-0".into()];

        let md1 = gen.format_todos_as_markdown(&todos);
        assert!(md1.contains("# Quality-Enforced Todo List"));
        let md2 = gen.export_todos_markdown(&todos);
        assert!(md2.contains("# Sprint Todos (PDMT Generated)"));
        assert!(md2.contains("**Dependencies:**"));

        // Also cover documentation_required=false and lint_compliance=false
        let gen_min = RoadmapTodoGenerator::new(QualityGateConfig {
            complexity_max: 20,
            coverage_min: 80,
            documentation_required: false,
            satd_tolerance: 1,
            lint_compliance: false,
        });
        let min_todos = gen_min
            .generate_task_todos(&sprint.tasks[0])
            .await
            .expect("min todos");
        assert!(!min_todos.is_empty());
    }
}
