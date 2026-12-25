// Tests for similarity service
// Extracted for file health compliance (CB-040)
// Split into submodules via include!() for line-count compliance (PMAT-503)

use super::*;

mod property_tests {
    // Property-based and SIMD equivalence tests
    include!("similarity_tests_property_simd.rs");
}
