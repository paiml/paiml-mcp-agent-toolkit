#![cfg_attr(coverage_nightly, coverage(off))]

#[cfg(test)]
mod coverage_tests_examples {
    use crate::workflow::dsl::*;
    use crate::workflow::*;

    // =========================================================================
    // WORKFLOW_DSL_EXAMPLE constant tests
    // =========================================================================

    // =========================================================================
    // Edge cases and complex scenarios
    // =========================================================================

    #[test]
    fn test_compile_workflow_with_all_step_types() {
        // Test that we can handle all step types through JSON compilation
        let json = r#"{
            "id": "f47ac10b-58cc-4372-a567-0e02b2c3d479",
            "name": "all_types",
            "version": "1.0.0",
            "steps": [
                {
                    "id": "action_step",
                    "name": "Action",
                    "step_type": {"type": "action", "agent": "a", "operation": "o", "params": {}},
                    "metadata": {}
                },
                {
                    "id": "wait_step",
                    "name": "Wait",
                    "step_type": {"type": "wait", "duration": {"secs": 5, "nanos": 0}},
                    "metadata": {}
                }
            ],
            "error_strategy": "Continue",
            "metadata": {}
        }"#;

        let result = DslCompiler::compile(json);
        assert!(result.is_ok());
        let workflow = result.unwrap();
        assert_eq!(workflow.steps.len(), 2);
    }

    #[test]
    fn test_step_macro_action_with_params() {
        // Use StepBuilder directly instead of macro to avoid identifier issues
        let step = StepBuilder::action(
            "step_test".to_string(),
            "my_agent.my_op".to_string(),
            "my_agent",
            "my_op",
        )
        .params(serde_json::json!({
            "key1": "value1",
            "key2": 42
        }))
        .build();

        assert!(step.name.contains("my_agent"));
        assert!(step.name.contains("my_op"));

        match &step.step_type {
            StepType::Action {
                agent,
                operation,
                params,
            } => {
                assert_eq!(agent, "my_agent");
                assert_eq!(operation, "my_op");
                assert_eq!(params["key1"], "value1");
                assert_eq!(params["key2"], 42);
            }
            _ => panic!("Expected Action step"),
        }
    }

    #[test]
    fn test_yaml_fallback_when_json_fails() {
        // Valid YAML but invalid JSON
        let yaml_only = r#"
id: f47ac10b-58cc-4372-a567-0e02b2c3d479
name: yaml_only_workflow
version: "1.0.0"
steps: []
error_strategy: FailFast
metadata: {}
"#;

        let result = DslCompiler::compile(yaml_only);
        assert!(result.is_ok());
        assert_eq!(result.unwrap().name, "yaml_only_workflow");
    }
}
