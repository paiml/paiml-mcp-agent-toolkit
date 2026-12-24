#![cfg_attr(coverage_nightly, coverage(off))]
use crate::models::pdmt::{
    PdmtTodo, PdmtTodoList, QualityResults, QualityValidationResult, ValidationOutcome,
};
use crate::models::proxy::{ProxyMode, ProxyOperation, ProxyRequest, ProxyResponse};
use crate::services::quality_proxy::QualityProxyService;
use anyhow::{Context, Result};
use tracing::{debug, info, warn};

/// Quality enforcement pipeline for PDMT-generated todos
pub struct PdmtQualityEnforcer {
    _quality_proxy: QualityProxyService,
}

impl PdmtQualityEnforcer {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            _quality_proxy: QualityProxyService::new(),
        }
    }

    /// Execute full quality enforcement pipeline for a todo list
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn enforce_quality_standards(
        &self,
        todo_list: &PdmtTodoList,
    ) -> Result<QualityValidationResult> {
        info!(
            "Starting quality enforcement for {} todos",
            todo_list.todos.len()
        );

        let mut all_results = Vec::new();
        let mut recommendations = Vec::new();

        for todo in &todo_list.todos {
            let validation_result = self.validate_single_todo(todo)?;

            if !validation_result.overall_passed {
                recommendations.push(format!(
                    "Todo '{}' failed quality validation. Review violations and fix.",
                    todo.content
                ));
            }

            all_results.push(validation_result);
        }

        // Aggregate all results
        let overall_passed = all_results.iter().all(|r| r.overall_passed);

        // Combine detailed results from all todos
        let detailed_results = self.aggregate_results(&all_results);

        Ok(QualityValidationResult {
            overall_passed,
            detailed_results,
            recommendations,
        })
    }

    /// Validate a single todo against quality standards
    fn validate_single_todo(&self, todo: &PdmtTodo) -> Result<QualityValidationResult> {
        debug!("Validating todo: {}", todo.content);

        // Phase 1: Structure validation
        let structure_result = self.validate_todo_structure(todo)?;

        // Phase 2: Coverage requirements
        let coverage_result = self.validate_coverage_requirements(todo)?;

        // Phase 3: Doctest requirements
        let doctest_result = self.validate_doctest_requirements(todo)?;

        // Phase 4: Property test requirements
        let property_result = self.validate_property_test_requirements(todo)?;

        // Phase 5: Example requirements
        let example_result = self.validate_example_requirements(todo)?;

        // Phase 6: SATD detection
        let satd_result = self.validate_satd_compliance(todo)?;

        // Phase 7: the limit for the quality proxy
        let proxy_result = self.validate_complexity_limit(todo);

        let overall_passed = [
            &structure_result,
            &coverage_result,
            &doctest_result,
            &property_result,
            &example_result,
            &satd_result,
            &proxy_result,
        ]
        .iter()
        .all(|r| r.passed);

        Ok(QualityValidationResult {
            overall_passed,
            detailed_results: QualityResults {
                structure_result,
                coverage_result,
                doctest_result,
                property_result,
                example_result,
                satd_result,
                proxy_result,
            },
            recommendations: self.generate_recommendations(todo, overall_passed),
        })
    }

    /// Validate todo structure and content
    fn validate_todo_structure(&self, todo: &PdmtTodo) -> Result<ValidationOutcome> {
        let mut violations = Vec::new();

        // Check content length
        if todo.content.len() < 15 {
            violations.push("Todo content too short (min 15 chars)".to_string());
        }
        if todo.content.len() > 80 {
            violations.push("Todo content too long (max 80 chars)".to_string());
        }

        // Check for action verb
        let action_verbs = [
            "implement",
            "create",
            "build",
            "fix",
            "refactor",
            "add",
            "update",
            "write",
            "document",
        ];
        let has_action_verb = action_verbs
            .iter()
            .any(|verb| todo.content.to_lowercase().starts_with(verb));

        if !has_action_verb {
            violations.push("Todo must start with an action verb".to_string());
        }

        // Check time estimate
        if todo.estimated_hours < 0.5 || todo.estimated_hours > 8.0 {
            violations.push("Time estimate must be between 0.5 and 8.0 hours".to_string());
        }

        if violations.is_empty() {
            Ok(ValidationOutcome::success(
                "Todo structure validation passed".to_string(),
            ))
        } else {
            Ok(ValidationOutcome::failure(
                "Todo structure validation failed".to_string(),
                violations,
            ))
        }
    }

    /// Validate coverage requirements
    fn validate_coverage_requirements(&self, todo: &PdmtTodo) -> Result<ValidationOutcome> {
        let coverage_req = todo.quality_gates.coverage_requirement;

        if coverage_req < 80.0 {
            Ok(ValidationOutcome::failure(
                "Coverage requirement too low".to_string(),
                vec![format!(
                    "Coverage requirement {}% is below minimum 80%",
                    coverage_req
                )],
            ))
        } else {
            Ok(ValidationOutcome::success(format!(
                "Coverage requirement {coverage_req}% meets standards"
            )))
        }
    }

    /// Validate doctest requirements
    fn validate_doctest_requirements(&self, todo: &PdmtTodo) -> Result<ValidationOutcome> {
        if todo.quality_gates.doctest_requirement {
            Ok(ValidationOutcome::success(
                "Doctest requirement enabled".to_string(),
            ))
        } else {
            Ok(ValidationOutcome::failure(
                "Doctests are mandatory".to_string(),
                vec!["Doctest requirement must be enabled".to_string()],
            ))
        }
    }

    /// Validate property test requirements
    fn validate_property_test_requirements(&self, todo: &PdmtTodo) -> Result<ValidationOutcome> {
        if !todo.quality_gates.property_test_requirement {
            warn!("Property tests not required for todo: {}", todo.content);
        }
        Ok(ValidationOutcome::success(
            "Property test requirements validated".to_string(),
        ))
    }

    /// Validate example requirements
    fn validate_example_requirements(&self, todo: &PdmtTodo) -> Result<ValidationOutcome> {
        if !todo.quality_gates.example_requirement {
            warn!("Examples not required for todo: {}", todo.content);
        }
        Ok(ValidationOutcome::success(
            "Example requirements validated".to_string(),
        ))
    }

    /// Validate SATD compliance (zero tolerance)
    fn validate_satd_compliance(&self, todo: &PdmtTodo) -> Result<ValidationOutcome> {
        if todo.quality_gates.satd_tolerance {
            Ok(ValidationOutcome::failure(
                "SATD tolerance must be zero".to_string(),
                vec!["Project enforces zero SATD tolerance".to_string()],
            ))
        } else {
            Ok(ValidationOutcome::success(
                "Zero SATD tolerance enforced".to_string(),
            ))
        }
    }

    /// Check the limit that the quality proxy will get. The proxy itself checks code, and a
    /// todo has none yet, so it does not run here.
    fn validate_complexity_limit(&self, todo: &PdmtTodo) -> ValidationOutcome {
        let limit = todo.quality_gates.complexity_limit;
        if limit > 20 {
            return ValidationOutcome::failure(
                "Complexity limit is too high".to_string(),
                vec![format!(
                    "Complexity limit {limit} exceeds maximum allowed 20"
                )],
            );
        }
        ValidationOutcome::success(format!(
            "Complexity limit {limit} is within 20. The quality proxy did not run: there is no code yet"
        ))
    }

    /// Generate improvement recommendations
    fn generate_recommendations(&self, todo: &PdmtTodo, passed: bool) -> Vec<String> {
        let mut recommendations = Vec::new();

        if !passed {
            recommendations.push(format!(
                "Review and fix quality violations for: {}",
                todo.content
            ));

            if todo.quality_gates.coverage_requirement < 80.0 {
                recommendations.push("Increase coverage requirement to at least 80%".to_string());
            }

            if todo.quality_gates.complexity_limit > 8 {
                recommendations.push("Reduce complexity limit to 8 or lower".to_string());
            }
        }

        recommendations
    }

    /// One outcome per check: it passed only if every todo passed it. Only the first todo's
    /// outcomes were reported, so the failures of the others were invisible.
    fn aggregate_results(&self, results: &[QualityValidationResult]) -> QualityResults {
        let merge = |outcome: fn(&QualityResults) -> &ValidationOutcome| {
            let outcomes: Vec<_> = results
                .iter()
                .map(|result| outcome(&result.detailed_results))
                .collect();
            let failed: Vec<_> = outcomes.iter().filter(|outcome| !outcome.passed).collect();
            match (outcomes.first(), failed.first()) {
                (None, _) => ValidationOutcome::success("No todos to validate".to_string()),
                (Some(first), None) => (*first).clone(),
                (_, Some(failure)) => ValidationOutcome::failure(
                    format!(
                        "{} of {} todos: {}",
                        failed.len(),
                        outcomes.len(),
                        failure.message
                    ),
                    failed
                        .iter()
                        .flat_map(|outcome| outcome.violations.clone())
                        .collect(),
                ),
            }
        };
        QualityResults {
            structure_result: merge(|results| &results.structure_result),
            coverage_result: merge(|results| &results.coverage_result),
            doctest_result: merge(|results| &results.doctest_result),
            property_result: merge(|results| &results.property_result),
            example_result: merge(|results| &results.example_result),
            satd_result: merge(|results| &results.satd_result),
            proxy_result: merge(|results| &results.proxy_result),
        }
    }
}

impl Default for PdmtQualityEnforcer {
    fn default() -> Self {
        Self::new()
    }
}

/// Integration with existing quality proxy for code validation
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn validate_generated_code_with_proxy(
    proxy: &QualityProxyService,
    code: &str,
    file_path: &str,
    todo: &PdmtTodo,
) -> Result<ProxyResponse> {
    let request = ProxyRequest {
        operation: ProxyOperation::Write,
        file_path: file_path.to_string(),
        content: Some(code.to_string()),
        old_content: None,
        new_content: None,
        mode: ProxyMode::Strict,
        quality_config: crate::models::proxy::QualityConfig {
            max_complexity: todo.quality_gates.complexity_limit,
            allow_satd: todo.quality_gates.satd_tolerance,
            require_docs: todo.quality_gates.doctest_requirement,
            auto_format: true,
        },
    };

    proxy
        .proxy_operation(request)
        .await
        .context("Failed to validate generated code with quality proxy")
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::pdmt::{PdmtQualityConfig, TodoPriority};

    #[tokio::test]
    async fn test_quality_enforcement_basic() {
        let enforcer = PdmtQualityEnforcer::new();
        let todo = PdmtTodo::new(
            "Implement user authentication".to_string(),
            TodoPriority::High,
        );
        let todo_list = PdmtTodoList {
            project_name: "test".to_string(),
            todos: vec![todo],
            quality_config: PdmtQualityConfig::default(),
            generated_at: "2024-01-01".to_string(),
            deterministic_seed: 42,
        };

        let result = enforcer
            .enforce_quality_standards(&todo_list)
            .await
            .unwrap();
        assert!(result.overall_passed);
    }

    /// The outcomes of the first todo hid the failures of all others.
    #[tokio::test]
    async fn test_every_todo_counts_and_the_proxy_is_not_said_to_have_run() {
        let todo = |content: &str| PdmtTodo::new(content.to_string(), TodoPriority::High);
        let good = "Implement user authentication";
        let mut list = PdmtTodoList {
            project_name: "test".to_string(),
            todos: vec![todo(good), todo(good)],
            quality_config: PdmtQualityConfig::default(),
            generated_at: "2024-01-01".to_string(),
            deterministic_seed: 42,
        };
        let enforcer = PdmtQualityEnforcer::new();
        let results = enforcer.enforce_quality_standards(&list).await;
        let results = results.expect("results").detailed_results;
        let message = &results.proxy_result.message;
        assert!(
            message.contains("The quality proxy did not run"),
            "{message}"
        );

        list.todos[1].quality_gates.complexity_limit = 50;
        let results = enforcer.enforce_quality_standards(&list).await;
        let results = results.expect("results").detailed_results;
        assert!(!results.proxy_result.passed);
        assert_eq!(results.proxy_result.violations.len(), 1);
        assert!(results.structure_result.passed);
    }

    #[test]
    fn test_structure_validation() {
        let enforcer = PdmtQualityEnforcer::new();
        let mut todo = PdmtTodo::new("Do something".to_string(), TodoPriority::Low);
        todo.content = "x".to_string(); // Too short

        let result = enforcer.validate_todo_structure(&todo).unwrap();
        assert!(!result.passed);
        assert!(!result.violations.is_empty());
    }
}
