// Tests for refactor engine
// Extracted for file health compliance (CB-040)

use super::*;

mod tests {
    use super::*;
    use crate::cli::ExplainLevel;
    use std::path::PathBuf;

    include!("refactor_engine_tests_basic.rs");
}

mod coverage_tests {
    use super::*;
    use crate::cli::ExplainLevel;
    use std::path::PathBuf;
    use std::process::Command;
    use tempfile::tempdir;

    // Type and sync tests (RingBuffer, ExplainLevel, Command, EngineError,
    // InteractiveState, ComplexityInfo, UnifiedEngine)
    include!("refactor_engine_tests_types.rs");

    // Async engine state-machine tests

    // Checkpoint save/load and analyze_incremental tests

    // should_emit, create_payload, and run_batch tests

    // State export edge cases, rollback, JS/JSX/TSX, TDG,
    // engine metrics mutation, and StateInfo struct tests
}
