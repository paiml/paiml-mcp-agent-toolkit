#![cfg_attr(coverage_nightly, coverage(off))]
// Agent system with Actix actors
pub mod analyzer_actor;
pub mod messages;
pub mod transformer_actor;
pub mod validator_actor;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
/// Agent response.
pub enum AgentResponse {
    Success(serde_json::Value),
    Analyzed(crate::modules::analyzer::Metrics),
    Transformed(crate::modules::transformer::TransformResult),
    Validated(crate::modules::validator::ValidationResult),
    Error(String),
}

#[derive(Debug, thiserror::Error)]
/// Error variants for agent operations.
pub enum AgentError {
    #[error("Agent processing failed: {0}")]
    ProcessingFailed(String),
}

// Removed AgentHandle for now - will implement properly with specific actor types

#[cfg(test)]
mod message_types_tests;
