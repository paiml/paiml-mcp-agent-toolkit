#![cfg_attr(coverage_nightly, coverage(off))]
use super::*;

// Example request types
#[derive(Debug, Serialize, Deserialize)]
/// Request for analyze operation.
pub struct AnalyzeRequest {
    pub code: String,
}

#[derive(Debug, Serialize, Deserialize)]
/// Request for transform operation.
pub struct TransformRequest {
    pub code: String,
    pub transform_type: String,
}

#[derive(Debug, Serialize, Deserialize)]
/// Request for validate operation.
pub struct ValidateRequest {
    pub code: String,
    pub rules: Vec<String>,
}

// --- Tests ---
include!("request_response_tests.rs");
