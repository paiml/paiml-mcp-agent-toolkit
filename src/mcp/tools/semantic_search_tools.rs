#![cfg_attr(coverage_nightly, coverage(off))]
// MCP Semantic Search Tools
// PMAT-SEARCH-006: Expose semantic search via MCP protocol
//
// GREEN Phase: Full implementation

use crate::services::semantic::{HybridSearchEngine, HybridSearchMode, HybridSearchQuery};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;

/// MCP Tool trait
#[async_trait]
pub trait McpTool: Send + Sync {
    fn name(&self) -> &str;
    fn schema(&self) -> Value;
    async fn execute(&self, params: Value) -> Result<Value, String>;
}

// ============================================================================
// semantic_search Tool
// ============================================================================

/// Semantic search tool.
pub struct SemanticSearchTool {
    engine: Arc<HybridSearchEngine>,
}

impl SemanticSearchTool {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new(engine: Arc<HybridSearchEngine>) -> Self {
        Self { engine }
    }

    /// Schema.
    pub fn schema() -> Value {
        json!({
            "name": "semantic_search",
            "description": "Search code by natural language query using hybrid semantic + keyword search",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Natural language search query"
                    },
                    "mode": {
                        "type": "string",
                        "enum": ["keyword", "vector", "hybrid"],
                        "description": "Search mode (default: hybrid)",
                        "default": "hybrid"
                    },
                    "language": {
                        "type": "string",
                        "enum": ["rust", "typescript", "python", "c", "cpp", "go"],
                        "description": "Filter by programming language (optional)"
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of results (default: 10, max: 100)",
                        "minimum": 1,
                        "maximum": 100,
                        "default": 10
                    }
                },
                "required": ["query"]
            }
        })
    }
}

#[async_trait]
impl McpTool for SemanticSearchTool {
    fn name(&self) -> &str {
        "semantic_search"
    }

    fn schema(&self) -> Value {
        Self::schema()
    }

    async fn execute(&self, params: Value) -> Result<Value, String> {
        let start = Instant::now();

        // Extract parameters
        let query = params["query"]
            .as_str()
            .ok_or("Missing required parameter: query")?;

        if query.trim().is_empty() {
            return Err("Query cannot be empty".to_string());
        }

        let mode_str = params["mode"].as_str().unwrap_or("hybrid");
        let mode = match mode_str {
            "keyword" => HybridSearchMode::KeywordOnly,
            "vector" => HybridSearchMode::VectorOnly,
            "hybrid" => HybridSearchMode::Hybrid,
            _ => return Err(format!("Invalid mode: {mode_str}")),
        };

        let language_filter =
            crate::services::agent_context::query::raw_search::normalize_language_filter(
                params["language"].as_str(),
            )?;
        let limit = params["limit"].as_u64().unwrap_or(10) as usize;

        if limit > 100 {
            return Err("Limit exceeds maximum of 100".to_string());
        }

        // Execute search
        let query_params = HybridSearchQuery {
            query: query.to_string(),
            mode,
            keyword_weight: 0.5,
            vector_weight: 0.5,
            language_filter,
            file_pattern: None,
            limit,
        };

        let results = self.engine.search(&query_params).await?;

        // Format response
        let query_time_ms = start.elapsed().as_millis() as u64;

        let results_json: Vec<Value> = results
            .iter()
            .map(|r| {
                json!({
                    "file_path": r.file_path,
                    "chunk_name": r.chunk_name,
                    "chunk_type": r.chunk_type,
                    "language": r.language,
                    "score": r.hybrid_score,
                    "keyword_score": r.keyword_score,
                    "vector_score": r.vector_score,
                    "snippet": r.snippet,
                    "start_line": r.start_line,
                    "end_line": r.end_line
                })
            })
            .collect();

        Ok(json!({
            "results": results_json,
            "total": results.len(),
            "mode": mode_str,
            "query_time_ms": query_time_ms
        }))
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::agent_context::query::raw_search::normalize_language_filter;

    #[test]
    fn language_filter_is_lowercased_before_matching() {
        // The semantic index stores lowercase language names, so `--language Rust`
        // must become `rust` or it matches nothing and succeeds with zero hits.
        assert_eq!(
            normalize_language_filter(Some("Rust")).unwrap(),
            Some("rust".to_string())
        );
        assert_eq!(normalize_language_filter(None).unwrap(), None);
        assert!(normalize_language_filter(Some("cobol")).is_err());
    }

    #[test]
    fn test_semantic_search_schema_structure() {
        let schema = SemanticSearchTool::schema();
        assert_eq!(schema["name"], "semantic_search");
        assert!(schema["parameters"]["properties"]["query"].is_object());
    }

    #[test]
    fn test_all_tool_names() {
        assert_eq!(SemanticSearchTool::schema()["name"], "semantic_search");
    }
}
