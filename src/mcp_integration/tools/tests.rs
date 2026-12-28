#![cfg_attr(coverage_nightly, coverage(off))]

#[cfg(test)]
mod tests {
    use crate::agents::analyzer_actor::AnalyzerActor;
    use crate::agents::registry::AgentRegistry;
    use crate::agents::transformer_actor::TransformerActor;
    use crate::agents::validator_actor::ValidatorActor;
    use crate::mcp_integration::tools::{
        AnalyzeTool, OrchestrateTool, TransformTool, ValidateTool,
    };
    use crate::mcp_integration::McpTool;
    use actix::Actor;
    use serde_json::json;
    use std::sync::Arc;

    #[actix::test]
    async fn test_analyze_tool_metadata() {
        let tool = AnalyzeTool::new(AnalyzerActor::default().start());
        let metadata = tool.metadata();

        assert_eq!(metadata.name, "analyze");
        assert!(metadata.description.contains("quality metrics"));
    }

    #[actix::test]
    async fn test_transform_tool_metadata() {
        let tool = TransformTool::new(TransformerActor::default().start());
        let metadata = tool.metadata();

        assert_eq!(metadata.name, "transform");
        assert!(metadata.description.contains("AST manipulation"));
    }

    #[actix::test]
    async fn test_validate_tool_metadata() {
        let tool = ValidateTool::new(
            AnalyzerActor::default().start(),
            ValidatorActor::default().start(),
        );
        let metadata = tool.metadata();

        assert_eq!(metadata.name, "validate");
        assert!(metadata.description.contains("quality standards"));
    }

    #[test]
    fn test_orchestrate_tool_metadata() {
        let registry = Arc::new(AgentRegistry::new());
        let tool = OrchestrateTool::new(registry);
        let metadata = tool.metadata();

        assert_eq!(metadata.name, "orchestrate");
        assert!(!metadata.description.is_empty());
    }

    #[test]
    fn test_orchestrate_tool_new() {
        let registry = Arc::new(AgentRegistry::new());
        let tool = OrchestrateTool::new(registry);
        // Just verify construction works
        assert!(!tool.metadata().name.is_empty());
    }

    #[actix::test]
    async fn test_analyze_tool_schema_has_required_fields() {
        let tool = AnalyzeTool::new(AnalyzerActor::default().start());
        let metadata = tool.metadata();
        let schema = &metadata.input_schema;

        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["code"].is_object());
        assert!(schema["properties"]["language"].is_object());
        assert_eq!(schema["required"], json!(["code", "language"]));
    }

    #[actix::test]
    async fn test_transform_tool_schema_has_required_fields() {
        let tool = TransformTool::new(TransformerActor::default().start());
        let metadata = tool.metadata();
        let schema = &metadata.input_schema;

        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["code"].is_object());
        assert!(schema["properties"]["transformation"].is_object());
    }

    #[actix::test]
    async fn test_validate_tool_schema_has_required_fields() {
        let tool = ValidateTool::new(
            AnalyzerActor::default().start(),
            ValidatorActor::default().start(),
        );
        let metadata = tool.metadata();
        let schema = &metadata.input_schema;

        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["code"].is_object());
    }

    #[test]
    fn test_orchestrate_tool_schema() {
        let registry = Arc::new(AgentRegistry::new());
        let tool = OrchestrateTool::new(registry);
        let metadata = tool.metadata();
        let schema = &metadata.input_schema;

        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["workflow"].is_object());
    }

    #[actix::test]
    async fn test_analyze_tool_missing_code() {
        let tool = AnalyzeTool::new(AnalyzerActor::default().start());

        let result = tool.execute(json!({ "language": "rust" })).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message.contains("code"));
    }

    #[actix::test]
    async fn test_analyze_tool_missing_language() {
        let tool = AnalyzeTool::new(AnalyzerActor::default().start());

        let result = tool.execute(json!({ "code": "async fn main() {}" })).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message.contains("language"));
    }

    #[actix::test]
    async fn test_transform_tool_missing_code() {
        let tool = TransformTool::new(TransformerActor::default().start());

        let result = tool.execute(json!({ "transform": "refactor" })).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message.contains("code"));
    }

    #[actix::test]
    async fn test_transform_tool_missing_transform() {
        let tool = TransformTool::new(TransformerActor::default().start());

        let result = tool.execute(json!({ "code": "async fn main() {}" })).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message.contains("transform"));
    }

    #[actix::test]
    async fn test_validate_tool_missing_code() {
        let tool = ValidateTool::new(
            AnalyzerActor::default().start(),
            ValidatorActor::default().start(),
        );

        let result = tool.execute(json!({})).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message.contains("code"));
    }

    #[actix_rt::test]
    async fn test_orchestrate_tool_missing_workflow() {
        let registry = Arc::new(AgentRegistry::new());
        let tool = OrchestrateTool::new(registry);

        let result = tool.execute(json!({})).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message.contains("workflow"));
    }

    #[actix::test]
    async fn test_analyze_tool_answers_from_its_actor() {
        let tool = AnalyzeTool::new(AnalyzerActor::default().start());

        let result = tool
            .execute(json!({
                "code": "async fn main() {}",
                "language": "rust"
            }))
            .await;

        let answer = result.expect("the actor answers");
        assert_eq!(answer["type"], "text", "{answer}");
        assert!(!answer["text"].as_str().unwrap_or_default().is_empty());
    }

    #[actix::test]
    async fn test_transform_tool_answers_from_its_actor() {
        let tool = TransformTool::new(TransformerActor::default().start());

        let result = tool
            .execute(json!({
                "code": "async fn main() {}",
                "transformation": "refactor"
            }))
            .await;

        let answer = result.expect("the actor answers");
        assert_eq!(answer["type"], "text", "{answer}");
        assert!(!answer["text"].as_str().unwrap_or_default().is_empty());
    }

    #[actix::test]
    async fn test_validate_tool_answers_from_its_actor() {
        let tool = ValidateTool::new(
            AnalyzerActor::default().start(),
            ValidatorActor::default().start(),
        );

        let result = tool.execute(json!({ "code": "async fn main() {}" })).await;

        let answer = result.expect("the actor answers");
        assert_eq!(answer["type"], "text", "{answer}");
        assert!(!answer["text"].as_str().unwrap_or_default().is_empty());
    }

    #[actix_rt::test]
    async fn test_orchestrate_tool_missing_workflow_name() {
        let registry = Arc::new(AgentRegistry::new());
        let tool = OrchestrateTool::new(registry);

        // Workflow without name should still work (uses default)
        let result = tool
            .execute(json!({
                "workflow": {
                    "steps": []
                }
            }))
            .await;

        // Should either succeed or fail with workflow-related error
        // The orchestrator doesn't check for actor initialization
        if result.is_err() {
            let err = result.unwrap_err();
            assert!(
                err.message.contains("workflow") || err.message.contains("Workflow"),
                "Error should be workflow-related: {}",
                err.message
            );
        }
    }

    // ============================================================
    // Agent Context Tool Adapter Tests (PMAT-470)
    // ============================================================
}
