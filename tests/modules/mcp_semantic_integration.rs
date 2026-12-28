// MCP Semantic Search Integration Tests
// Sprint 33 (PMAT-SEARCH-012)
//
// Tests for semantic search tool adapters in MCP integration framework

use pmat::mcp_integration::tools::*;
use pmat::mcp_integration::McpTool;
use pmat::services::semantic::HybridSearchEngine;
use serde_json::json;
use std::sync::Arc;

// Helper function to create test engine (returns None if no API key)
async fn create_test_engine() -> Option<Arc<HybridSearchEngine>> {
    // No API key. Semantic search moved to LOCAL embeddings, so `new` dropped
    // its `api_key` parameter — and the `OPENAI_API_KEY` lookup that used to sit
    // here was also a skip-guard: it returned None on any machine without that
    // variable, which would now skip this test for a feature that does not use
    // a key.
    let temp_dir = tempfile::tempdir().ok()?;
    let db_path = temp_dir.path().join("test.db");
    let workspace = temp_dir.path();

    HybridSearchEngine::new(&db_path.to_string_lossy(), workspace)
        .await
        .ok()
        .map(Arc::new)
}

// Test 1: SemanticSearchToolAdapter metadata
#[tokio::test]
async fn test_semantic_search_adapter_metadata() {
    let engine = match create_test_engine().await {
        Some(e) => e,
        None => {
            eprintln!("Skipping test: the local-embedding engine could not be built");
            return;
        }
    };

    let tool = SemanticSearchToolAdapter::new(engine);
    let metadata = tool.metadata();

    assert_eq!(metadata.name, "semantic_search");
    assert!(metadata.description.contains("Search") || metadata.description.contains("search"));
    assert_eq!(metadata.input_schema["type"], "object");
    assert!(metadata.input_schema["properties"]["query"].is_object());
}

// Test 5: Semantic search with missing query parameter
#[tokio::test]
async fn test_semantic_search_missing_query() {
    let engine = match create_test_engine().await {
        Some(e) => e,
        None => {
            eprintln!("Skipping test: the local-embedding engine could not be built");
            return;
        }
    };

    let tool = SemanticSearchToolAdapter::new(engine);
    let params = json!({});

    let result = tool.execute(params).await;
    assert!(result.is_err());

    if let Err(err) = result {
        assert!(err.message.contains("query") || err.message.contains("required"));
    }
}

// Test 6: Semantic search with empty query
#[tokio::test]
async fn test_semantic_search_empty_query() {
    let engine = match create_test_engine().await {
        Some(e) => e,
        None => {
            eprintln!("Skipping test: the local-embedding engine could not be built");
            return;
        }
    };

    let tool = SemanticSearchToolAdapter::new(engine);
    let params = json!({
        "query": ""
    });

    let result = tool.execute(params).await;
    assert!(result.is_err());

    if let Err(err) = result {
        assert!(err.message.contains("empty") || err.message.contains("Query"));
    }
}

// Test 7: Semantic search with invalid mode
#[tokio::test]
async fn test_semantic_search_invalid_mode() {
    let engine = match create_test_engine().await {
        Some(e) => e,
        None => {
            eprintln!("Skipping test: the local-embedding engine could not be built");
            return;
        }
    };

    let tool = SemanticSearchToolAdapter::new(engine);
    let params = json!({
        "query": "test query",
        "mode": "invalid_mode"
    });

    let result = tool.execute(params).await;
    assert!(result.is_err());

    if let Err(err) = result {
        assert!(err.message.contains("Invalid") || err.message.contains("mode"));
    }
}

// Test 12: Error conversion from String to McpError
#[tokio::test]
async fn test_error_conversion() {
    let engine = match create_test_engine().await {
        Some(e) => e,
        None => {
            eprintln!("Skipping test: the local-embedding engine could not be built");
            return;
        }
    };

    let tool = SemanticSearchToolAdapter::new(engine);
    let params = json!({
        "query": "test",
        "limit": 999  // Exceeds max limit of 100
    });

    let result = tool.execute(params).await;
    assert!(result.is_err());

    if let Err(err) = result {
        // Should be McpError with INTERNAL_ERROR code
        assert_eq!(err.code, pmat::mcp_integration::error_codes::INTERNAL_ERROR);
        assert!(!err.message.is_empty());
    }
}

// Test 13: Metadata input schema structure for semantic_search
#[tokio::test]
async fn test_semantic_search_schema_structure() {
    let engine = match create_test_engine().await {
        Some(e) => e,
        None => {
            eprintln!("Skipping test: the local-embedding engine could not be built");
            return;
        }
    };

    let tool = SemanticSearchToolAdapter::new(engine);
    let metadata = tool.metadata();

    // Verify schema has required properties
    let properties = &metadata.input_schema["properties"];
    assert!(properties["query"].is_object());
    assert!(properties["mode"].is_object());
    assert!(properties["limit"].is_object());

    // Verify required fields
    let required = metadata.input_schema["required"].as_array();
    assert!(required.is_some());
    let required = required.unwrap();
    assert!(required.iter().any(|v| v.as_str() == Some("query")));
}
