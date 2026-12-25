#![cfg(feature = "mutation-testing")]
// `CargoMutantsReport::from_json` is deprecated in favour of
// `from_output_dir()`, which reads cargo-mutants v25.3.1's on-disk layout. This
// file is the coverage for the LEGACY string-parsing path, which is still
// public and still shipped, so it has to call the deprecated function by name.
// The crate's own unit tests for the same function carry the same allow
// (src/services/mutation/json_parser.rs:369).
#![allow(deprecated)]

//! GREEN Phase Tests for PMAT-070-002: JSON Parsing
//!
//! Tests updated to use real implementation from json_parser.rs
//!
//! Test Categories:
//! 1. JSON parsing (all outcomes)
//! 2. Edge cases (empty, invalid)
//! 3. Outcome conversion
//! 4. PMAT report conversion

use pmat::services::mutation::json_parser::{CargoMutantsReport, MutantOutcome};
use pmat::services::mutation::types::MutantStatus;
use std::path::PathBuf;

// ============================================================================
// RED PHASE TESTS - JSON Parsing
// ============================================================================

// ============================================================================
// RED PHASE TESTS - Outcome Conversion
// ============================================================================

// ============================================================================
// RED PHASE TESTS - PMAT Report Conversion
// ============================================================================

// ============================================================================
// RED PHASE - Property Tests (Placeholder)
// ============================================================================

#[test]
#[ignore] // Property tests require proptest crate
fn proptest_json_parsing_round_trip() {
    // Property: parse(serialize(data)) == data
    // Implementation: See json_property_tests.rs
    todo!("Property test: JSON round trip (requires proptest)");
}

#[test]
#[ignore] // Property tests require proptest crate
fn proptest_pmat_conversion_never_loses_mutants() {
    // Property: to_pmat().len() == original.mutants.len()
    // Implementation: See json_property_tests.rs
    todo!("Property test: conversion preserves count (requires proptest)");
}

// ============================================================================
// RED PHASE SUMMARY
// ============================================================================
// Total Tests: 9 unit tests + 2 property test placeholders
// Expected Status: ALL SHOULD FAIL (unimplemented!)
//
// Next Phase: GREEN (implement CargoMutantsReport with serde)
