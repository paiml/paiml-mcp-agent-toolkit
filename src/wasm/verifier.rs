#![cfg_attr(coverage_nightly, coverage(off))]
//! Checks of a WASM module: the specification's own rules, and accesses outside the memory

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use wasmparser::{
    Encoding, FunctionBody, ImportSectionReader, MemArg, MemArgTarget, MemoryType, Operator,
    Parser, Payload, TypeRef,
};

// ---------------------------------------------------------------------------
// Type definitions
// ---------------------------------------------------------------------------

/// Verifier of a module: see [`IncrementalVerifier::verify_module`]
pub struct IncrementalVerifier;

/// Verification result types
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum VerificationResult {
    Safe,
    OutOfBounds {
        offset: usize,
        size: usize,
    },
    TypeError {
        expected: String,
        found: Option<String>,
    },
    StackUnderflow,
    StackOverflow,
    InvalidIndirectCall,
    IntegerOverflow,
}

/// Differential testing for cross-runtime validation
pub struct DifferentialTester {
    test_cases: Vec<TestCase>,
}

/// Test case for differential testing
#[derive(Debug, Clone, PartialEq)]
pub struct TestCase {
    pub inputs: Vec<i32>,
    pub expected_output: Option<Vec<i32>>,
}

/// Differential testing result
#[derive(Debug, Clone, PartialEq)]
pub enum DifferentialResult {
    Consistent,
    NotMeasured {
        reason: String,
    },
    Divergence {
        test_case: TestCase,
        runtime1_result: Vec<i32>,
        runtime2_result: Vec<i32>,
    },
}

// ---------------------------------------------------------------------------
// Implementations (split into include files)
// ---------------------------------------------------------------------------

include!("verifier_core.rs");
include!("verifier_differential.rs");
include!("verifier_tests.rs");
