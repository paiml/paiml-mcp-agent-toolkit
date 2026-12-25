#![cfg_attr(coverage_nightly, coverage(off))]
// MCP Tools Module
// PMAT-SEARCH-006: MCP Tools Integration
// PMAT-470: Agent Context Tools

pub mod agent_context_tools;
pub mod semantic_search_tools;

pub use agent_context_tools::{
    FindSimilarTool, GetFunctionTool, IndexManager, IndexStatsTool, QueryCodeTool,
};
pub use semantic_search_tools::{
    AnalyzeTopicsTool, ClusterCodeTool, FindSimilarCodeTool, McpTool, SemanticSearchTool,
};
