// Tests for similarity service
// Extracted for file health compliance (CB-040)
// Split into submodules via include!() for line-count compliance (PMAT-503)

use super::*;

mod tests {
    use super::*;
    use crate::entropy::EntropyCalculator;
    use crate::models::unified_ast::Location;
    use crate::roadmap::Priority;

    // SimilarityConfig, CloneType, SimilarityDetector core method tests

    // Winnowing, TokenAnalyzer, EntropyCalculator, and type clone tests

    // Internal helpers, serialization, and integration tests
}

mod property_tests {
    // Property-based and SIMD equivalence tests
    include!("similarity_tests_property_simd.rs");
}
