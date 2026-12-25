// Tests for AST core
// Extracted for file health compliance (CB-040)
// Split into include files for module size compliance (PMAT-503)

use super::*;
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use uuid::Uuid;

mod tests {
    use super::*;

    #[test]
    fn test_node_size() {
        // Ensure our node structure is within expected bounds
        // With proof annotations, the size is larger than the original 64 bytes
        let size = std::mem::size_of::<UnifiedAstNode>();
        assert!(
            size <= 128,
            "Node size {size} exceeds maximum expected size of 128 bytes"
        );
        // Structure should be at least 64 bytes for the core data
        assert!(
            size >= 64,
            "Node size {size} is smaller than minimum expected size of 64 bytes"
        );
    }

    #[test]
    fn test_node_alignment() {
        // Ensure proper alignment for SIMD operations
        assert_eq!(std::mem::align_of::<UnifiedAstNode>(), 32);
    }
}

/// Comprehensive EXTREME TDD tests for ast/core module
/// Tests all public structs, enums, and functions with edge cases
mod coverage_tests {
    use super::*;
    use crate::models::unified_ast::BytePos;
    use crate::models::unified_ast::Location;
    use crate::models::unified_ast::ProofMap;
    use crate::models::unified_ast::QualifiedName;
    use crate::models::unified_ast::Span;
    use chrono::Utc;
    use proptest::prelude::*;
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::path::PathBuf;

    // --- Enum variant tests (Language, NodeFlags, AstKind, FunctionKind, etc.) ---
    include!("core_tests_enums.rs");

    // --- Type and value tests (ConfidenceLevel, PropertyType, BytePos, Span, Location, QualifiedName) ---
    include!("core_tests_types.rs");

    // --- Node and container tests (RelativeLocation, NodeMetadata, ProofAnnotation, UnifiedAstNode, ColumnStore, AstDag, ClassKind) ---
    include!("core_tests_nodes.rs");

    // --- Property-based tests and edge case tests ---
    include!("core_tests_properties.rs");
}
