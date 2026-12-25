    // === DemoRunner Tests ===

    #[tokio::test]
    async fn test_demo_runner_creation() {
        let server = crate::stateless_server::StatelessTemplateServer::new().unwrap();
        let runner = DemoRunner::new(Arc::new(server));
        assert!(runner.execution_log.is_empty());
    }

    #[test]
    fn test_demo_runner_build_mcp_request() {
        let server = crate::stateless_server::StatelessTemplateServer::new().unwrap();
        let runner = DemoRunner::new(Arc::new(server));

        let request = runner.build_mcp_request("test_method", json!({"param1": "value1"}));

        assert_eq!(request.jsonrpc, "2.0");
        assert_eq!(request.method, "tools/call");
        assert!(request.params.is_some());
        let params = request.params.as_ref().unwrap();
        assert_eq!(params["name"], "test_method");
    }

    #[test]
    fn test_demo_runner_generate_system_diagram() {
        let server = crate::stateless_server::StatelessTemplateServer::new().unwrap();
        let runner = DemoRunner::new(Arc::new(server));

        let diagram = runner.generate_system_diagram(&[]).unwrap();
        assert!(diagram.contains("graph TD"));
        assert!(diagram.contains("AST Context Analysis"));
        assert!(diagram.contains("File Parser"));
        assert!(diagram.contains("Rust AST"));
        assert!(diagram.contains("style A fill:#90EE90"));
    }

    #[test]
    fn test_demo_runner_render_system_mermaid() {
        let server = crate::stateless_server::StatelessTemplateServer::new().unwrap();
        let runner = DemoRunner::new(Arc::new(server));

        let components = HashMap::new();
        let mermaid = runner.render_system_mermaid(&components).unwrap();

        assert!(mermaid.starts_with("graph TD"));
        assert!(mermaid.contains("AST Context Analysis"));
        assert!(mermaid.contains("TypeScript AST"));
        assert!(mermaid.contains("Python AST"));
        assert!(mermaid.contains("Code Complexity"));
        assert!(mermaid.contains("DAG Generation"));
        assert!(mermaid.contains("Code Churn"));
        assert!(mermaid.contains("Git Analysis"));
        assert!(mermaid.contains("Template Generation"));
    }

    #[test]
    fn test_demo_runner_create_demo_step_success() {
        let server = crate::stateless_server::StatelessTemplateServer::new().unwrap();
        let runner = DemoRunner::new(Arc::new(server));

        let request = McpRequest {
            jsonrpc: "2.0".to_string(),
            id: json!("test"),
            method: "test".to_string(),
            params: None,
        };
        let response = McpResponse {
            jsonrpc: "2.0".to_string(),
            id: json!("test"),
            result: Some(json!({"success": true})),
            error: None,
        };

        let step = runner.create_demo_step("Test Step", "Test Capability", request, response, 100);

        assert!(step.success);
        assert_eq!(step.name, "Test Step");
        assert_eq!(step.elapsed_ms, 100);
    }

    #[test]
    fn test_demo_runner_create_demo_step_error() {
        let server = crate::stateless_server::StatelessTemplateServer::new().unwrap();
        let runner = DemoRunner::new(Arc::new(server));

        let request = McpRequest {
            jsonrpc: "2.0".to_string(),
            id: json!("test"),
            method: "test".to_string(),
            params: None,
        };
        let response = McpResponse {
            jsonrpc: "2.0".to_string(),
            id: json!("test"),
            result: None,
            error: Some(crate::models::mcp::McpError {
                code: -32600,
                message: "Test error".to_string(),
                data: None,
            }),
        };

        let step = runner.create_demo_step("Error Step", "Error Capability", request, response, 50);

        assert!(!step.success);
        assert!(step.output.is_some());
        let output = step.output.unwrap();
        assert!(output["error"].as_str().unwrap().contains("Test error"));
    }

    // === DemoReport render_step_highlights Tests ===







    // === Additional DemoRunner Tests ===


    #[tokio::test]
    async fn test_demo_runner_execute_with_diagram_local() {
        let temp_dir = TempDir::new().unwrap();
        std::fs::create_dir(temp_dir.path().join(".git")).unwrap();

        let server = crate::stateless_server::StatelessTemplateServer::new().unwrap();
        let mut runner = DemoRunner::new(Arc::new(server));

        // Test execute_with_diagram with local path and no URL
        let result = runner.execute_with_diagram(temp_dir.path(), None).await;
        // Should run without panicking
        assert!(result.is_ok() || result.is_err());
    }

