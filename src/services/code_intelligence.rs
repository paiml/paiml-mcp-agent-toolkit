//! Unified code intelligence interface
//!
//! Provides a comprehensive analysis interface that combines DAG representation,
//! duplicate detection, dead code analysis, and more into a single API.

#![cfg_attr(coverage_nightly, coverage(off))]

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod property_tests {
    use proptest::prelude::*;

    include!("code_intelligence_proptests.rs");
}
