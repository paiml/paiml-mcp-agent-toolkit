    /// Test Debug implementation for McpRequest
    #[test]
    fn test_mcp_request_debug() {
        let request = McpRequest {
            jsonrpc: "2.0".to_string(),
            id: json!(1),
            method: "test".to_string(),
            params: None,
        };

        let debug_str = format!("{:?}", request);
        assert!(debug_str.contains("McpRequest"));
        assert!(debug_str.contains("test"));
    }

    /// Test Debug implementation for McpResponse
    #[test]
    fn test_mcp_response_debug() {
        let response = McpResponse::success(json!(1), json!({"ok": true}));

        let debug_str = format!("{:?}", response);
        assert!(debug_str.contains("McpResponse"));
    }

    /// Test Debug implementation for McpError
    #[test]
    fn test_mcp_error_debug() {
        let error = McpError {
            code: -32600,
            message: "Invalid request".to_string(),
            data: None,
        };

        let debug_str = format!("{:?}", error);
        assert!(debug_str.contains("McpError"));
        assert!(debug_str.contains("-32600"));
    }

    /// Test Debug implementation for ToolCallParams
    #[test]
    fn test_tool_call_params_debug() {
        let params = ToolCallParams {
            name: "analyze".to_string(),
            arguments: json!({}),
        };

        let debug_str = format!("{:?}", params);
        assert!(debug_str.contains("analyze"));
    }

    /// Test Debug implementation for GenerateTemplateArgs
    #[test]
    fn test_generate_template_args_debug() {
        let args = GenerateTemplateArgs {
            resource_uri: "test://uri".to_string(),
            parameters: serde_json::Map::new(),
        };

        let debug_str = format!("{:?}", args);
        assert!(debug_str.contains("test://uri"));
    }

    /// Test Debug implementation for ListTemplatesArgs
    #[test]
    fn test_list_templates_args_debug() {
        let args = ListTemplatesArgs {
            toolchain: Some("rust".to_string()),
            category: None,
        };

        let debug_str = format!("{:?}", args);
        assert!(debug_str.contains("rust"));
    }


    /// Test Debug implementation for ValidateTemplateArgs
    #[test]
    fn test_validate_template_args_debug() {
        let args = ValidateTemplateArgs {
            resource_uri: "validate://test".to_string(),
            parameters: serde_json::Map::new(),
        };

        let debug_str = format!("{:?}", args);
        assert!(debug_str.contains("validate://test"));
    }

    /// Test Debug implementation for ScaffoldProjectArgs
    #[test]
    fn test_scaffold_project_args_debug() {
        let args = ScaffoldProjectArgs {
            toolchain: "rust".to_string(),
            templates: vec!["makefile".to_string()],
            parameters: serde_json::Map::new(),
        };

        let debug_str = format!("{:?}", args);
        assert!(debug_str.contains("rust"));
        assert!(debug_str.contains("makefile"));
    }

    /// Test Debug implementation for SearchTemplatesArgs
    #[test]
    fn test_search_templates_args_debug() {
        let args = SearchTemplatesArgs {
            query: "search query".to_string(),
            toolchain: None,
        };

        let debug_str = format!("{:?}", args);
        assert!(debug_str.contains("search query"));
    }




    /// Test deserialization from malformed JSON
    #[test]
    fn test_mcp_request_invalid_json() {
        let invalid = "not valid json";
        let result: Result<McpRequest, _> = serde_json::from_str(invalid);
        assert!(result.is_err());
    }

    /// Test deserialization with missing required fields
    #[test]
    fn test_mcp_request_missing_fields() {
        let incomplete = r#"{"jsonrpc": "2.0"}"#;
        let result: Result<McpRequest, _> = serde_json::from_str(incomplete);
        assert!(result.is_err());
    }

    /// Test MCP standard error codes
    #[test]
    fn test_mcp_standard_error_codes() {
        let error_codes = [
            (-32700, "Parse error"),
            (-32600, "Invalid Request"),
            (-32601, "Method not found"),
            (-32602, "Invalid params"),
            (-32603, "Internal error"),
        ];

        for (code, message) in error_codes {
            let response = McpResponse::error(json!(1), code, message.to_string());
            let error = response.error.unwrap();
            assert_eq!(error.code, code);
            assert_eq!(error.message, message);
        }
    }

    /// Test serialization with skip_serializing_if
    #[test]
    fn test_skip_serializing_if_behavior() {
        // McpResponse with None result should skip result field
        let error_response = McpResponse::error(json!(1), -32600, "Error".to_string());
        let json = serde_json::to_string(&error_response).unwrap();

        // Result should not appear in JSON when None (using skip_serializing_if)
        assert!(!json.contains("\"result\":null") || !json.contains("\"result\""));

        // Similarly, error should not appear in success response
        let success_response = McpResponse::success(json!(1), json!({}));
        let json = serde_json::to_string(&success_response).unwrap();
        assert!(!json.contains("\"error\":null") || !json.contains("\"error\""));
    }

