#![cfg_attr(coverage_nightly, coverage(off))]
//! Data processing functions for demo analysis results.

// Step processing and extraction/parsing functions
include!("processing_extraction.rs");

// Web demo analysis helper functions

// Unit tests and property tests
include!("processing_tests.rs");
