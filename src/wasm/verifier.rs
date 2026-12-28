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

// ---------------------------------------------------------------------------
// Implementations (split into include files)
// ---------------------------------------------------------------------------

include!("verifier_core.rs");
include!("verifier_tests.rs");
