// Tests for analysis handlers
// Extracted for file health compliance (CB-040)
// Split into submodules via include!() for file size compliance.

#[allow(unused_imports)]
use super::*;

mod tests {
    use super::*;
    use crate::cli::{DagType, DeepContextCacheStrategy, DeepContextDagType};

    include!("analysis_tests_active.rs");
}

