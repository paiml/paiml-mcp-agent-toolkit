// Extracted from unified_ast_types.rs for file health (CB-040)
#[cfg_attr(coverage_nightly, coverage(off))]
mod unified_ast_types_tests {
    use super::*;

    // ============================================================================
    // Language Tests
    // ============================================================================

    #[test]
    fn test_language_variants() {
        assert_eq!(Language::Rust as u8, 0);
        assert_eq!(Language::TypeScript as u8, 1);
        assert_eq!(Language::JavaScript as u8, 2);
        assert_eq!(Language::Python as u8, 3);
        assert_eq!(Language::Markdown as u8, 4);
        assert_eq!(Language::WebAssembly as u8, 15);
    }

    #[test]
    fn test_language_equality() {
        assert_eq!(Language::Rust, Language::Rust);
        assert_ne!(Language::Rust, Language::Python);
    }

    #[test]
    fn test_language_serialization() {
        let lang = Language::TypeScript;
        let json = serde_json::to_string(&lang).unwrap();
        let deserialized: Language = serde_json::from_str(&json).unwrap();
        assert_eq!(lang, deserialized);
    }

    // ============================================================================
    // NodeFlags Tests
    // ============================================================================

    // ============================================================================
    // FunctionKind Tests
    // ============================================================================

    #[test]
    fn test_function_kind_variants() {
        assert_eq!(FunctionKind::Regular, FunctionKind::Regular);
        assert_ne!(FunctionKind::Regular, FunctionKind::Method);
        assert_ne!(FunctionKind::Constructor, FunctionKind::Destructor);
    }

    #[test]
    fn test_function_kind_serialization() {
        let kind = FunctionKind::Lambda;
        let json = serde_json::to_string(&kind).unwrap();
        let deserialized: FunctionKind = serde_json::from_str(&json).unwrap();
        assert_eq!(kind, deserialized);
    }

    // ============================================================================
    // ClassKind Tests
    // ============================================================================

    #[test]
    fn test_class_kind_variants() {
        assert_eq!(ClassKind::Regular, ClassKind::Regular);
        assert_ne!(ClassKind::Interface, ClassKind::Trait);
        assert_ne!(ClassKind::Struct, ClassKind::Enum);
    }

    #[test]
    fn test_class_kind_serialization() {
        let kind = ClassKind::Abstract;
        let json = serde_json::to_string(&kind).unwrap();
        let deserialized: ClassKind = serde_json::from_str(&json).unwrap();
        assert_eq!(kind, deserialized);
    }

    // ============================================================================
    // BytePos Tests
    // ============================================================================

    #[test]
    fn test_byte_pos_creation() {
        let pos = BytePos(100);
        assert_eq!(pos.0, 100);
    }

    #[test]
    fn test_byte_pos_ordering() {
        let pos1 = BytePos(10);
        let pos2 = BytePos(20);
        assert!(pos1 < pos2);
        assert!(pos2 > pos1);
        assert!(pos1 <= pos1);
        assert!(pos1 >= pos1);
    }

    #[test]
    fn test_byte_pos_equality() {
        let pos1 = BytePos(50);
        let pos2 = BytePos(50);
        assert_eq!(pos1, pos2);
    }

    // ============================================================================
    // Span Tests
    // ============================================================================

    #[test]
    fn test_span_new() {
        let span = Span::new(10, 50);
        assert_eq!(span.start.0, 10);
        assert_eq!(span.end.0, 50);
    }

    #[test]
    fn test_span_is_empty() {
        let empty = Span::new(10, 10);
        assert!(empty.is_empty());

        let non_empty = Span::new(10, 20);
        assert!(!non_empty.is_empty());

        let invalid = Span::new(20, 10); // end < start
        assert!(invalid.is_empty());
    }

    // ============================================================================
    // Location Tests
    // ============================================================================

    #[test]
    fn test_location_new() {
        let loc = Location::new(PathBuf::from("test.rs"), 100, 200);
        assert_eq!(loc.file_path, PathBuf::from("test.rs"));
        assert_eq!(loc.span.start.0, 100);
        assert_eq!(loc.span.end.0, 200);
    }

    // ============================================================================
    // QualifiedName Tests
    // ============================================================================

    #[test]
    fn test_qualified_name_new() {
        let qname = QualifiedName::new(
            vec!["std".to_string(), "collections".to_string()],
            "HashMap".to_string(),
        );
        assert_eq!(qname.module_path, vec!["std", "collections"]);
        assert_eq!(qname.name, "HashMap");
        assert!(qname.disambiguator.is_none());
    }

    #[test]
    fn test_qualified_name_from_string() {
        let qname = QualifiedName::from_string("std::collections::HashMap").unwrap();
        assert_eq!(qname.module_path, vec!["std", "collections"]);
        assert_eq!(qname.name, "HashMap");
    }

    #[test]
    fn test_qualified_name_from_string_simple() {
        let qname = QualifiedName::from_string("main").unwrap();
        assert!(qname.module_path.is_empty());
        assert_eq!(qname.name, "main");
    }

    #[test]
    fn test_qualified_name_from_string_empty() {
        let result = QualifiedName::from_string("");
        assert!(result.is_err());
    }

    #[test]
    fn test_qualified_name_to_qualified_string() {
        let qname = QualifiedName::new(
            vec!["crate".to_string(), "module".to_string()],
            "function".to_string(),
        );
        assert_eq!(qname.to_qualified_string(), "crate::module::function");
    }

    #[test]
    fn test_qualified_name_to_qualified_string_simple() {
        let qname = QualifiedName::new(vec![], "main".to_string());
        assert_eq!(qname.to_qualified_string(), "main");
    }

    #[test]
    fn test_qualified_name_from_str() {
        let qname: QualifiedName = "std::io::Error".parse().unwrap();
        assert_eq!(qname.module_path, vec!["std", "io"]);
        assert_eq!(qname.name, "Error");
    }

    #[test]
    fn test_qualified_name_display() {
        let qname = QualifiedName::new(
            vec!["std".to_string()],
            "Vec".to_string(),
        );
        assert_eq!(format!("{}", qname), "std::Vec");
    }

    // ============================================================================
    // AstKind Tests
    // ============================================================================

    #[test]
    fn test_ast_kind_variants() {
        let func = AstKind::Function(FunctionKind::Regular);
        let class = AstKind::Class(ClassKind::Struct);
        assert_ne!(func, class);
    }

    #[test]
    fn test_ast_kind_serialization() {
        let kind = AstKind::Function(FunctionKind::Method);
        let json = serde_json::to_string(&kind).unwrap();
        let deserialized: AstKind = serde_json::from_str(&json).unwrap();
        assert_eq!(kind, deserialized);
    }

    // ============================================================================
    // ConfidenceLevel Tests
    // ============================================================================

    #[test]
    fn test_confidence_level_ordering() {
        assert!(ConfidenceLevel::Low < ConfidenceLevel::Medium);
        assert!(ConfidenceLevel::Medium < ConfidenceLevel::High);
    }

    #[test]
    fn test_confidence_level_values() {
        assert_eq!(ConfidenceLevel::Low as u8, 1);
        assert_eq!(ConfidenceLevel::Medium as u8, 2);
        assert_eq!(ConfidenceLevel::High as u8, 3);
    }

    // ============================================================================
    // ColumnStore Tests
    // ============================================================================

    // ============================================================================
    // UnifiedAstNode Tests
    // ============================================================================

    // ============================================================================
    // AstDag Tests
    // ============================================================================

    // ============================================================================
    // NodeMetadata Tests
    // ============================================================================

    #[test]
    fn test_node_metadata_default() {
        let metadata = NodeMetadata::default();
        // SAFETY: Test-only: NodeMetadata is a Copy union initialized to zero; reading `raw` is sound.
        unsafe {
            assert_eq!(metadata.raw, 0);
        }
    }

    #[test]
    fn test_node_metadata_clone() {
        let metadata = NodeMetadata { complexity: 42 };
        // Invoke the explicit Clone impl (not the implicit Copy) so the
        // `impl Clone for NodeMetadata` body is exercised for coverage.
        // `clone_from` defaults to `*self = source.clone()`, so it reaches that body without `clippy::clone_on_copy`.
        let mut cloned = NodeMetadata { complexity: 0 };
        cloned.clone_from(&metadata);
        // SAFETY: Test-only: reading the same union field (`complexity`) that was just written, no UB.
        unsafe {
            assert_eq!(metadata.complexity, cloned.complexity);
        }
    }

    // ============================================================================
    // LanguageParsers Tests
    // ============================================================================

    #[test]
    fn test_language_parsers_default() {
        let _parsers = LanguageParsers::default();
        // Just verify it can be instantiated
    }

    // ============================================================================
    // PropertyType Tests
    // ============================================================================

    #[test]
    fn test_property_type_equality() {
        assert_eq!(PropertyType::MemorySafety, PropertyType::MemorySafety);
        assert_ne!(PropertyType::MemorySafety, PropertyType::ThreadSafety);
    }

    #[test]
    fn test_property_type_serialization() {
        let prop = PropertyType::Termination;
        let json = serde_json::to_string(&prop).unwrap();
        let deserialized: PropertyType = serde_json::from_str(&json).unwrap();
        assert_eq!(prop, deserialized);
    }

    // ============================================================================
    // VerificationMethod Tests
    // ============================================================================

    #[test]
    fn test_verification_method_serialization() {
        let method = VerificationMethod::BorrowChecker;
        let json = serde_json::to_string(&method).unwrap();
        let deserialized: VerificationMethod = serde_json::from_str(&json).unwrap();
        assert_eq!(method, deserialized);
    }

    // ============================================================================
    // EvidenceType Tests
    // ============================================================================

    #[test]
    fn test_evidence_type_serialization() {
        let evidence = EvidenceType::ProofScriptReference {
            uri: "proof.v".to_string(),
        };
        let json = serde_json::to_string(&evidence).unwrap();
        let deserialized: EvidenceType = serde_json::from_str(&json).unwrap();
        assert_eq!(evidence, deserialized);
    }

    // ============================================================================
    // RelativeLocation Tests
    // ============================================================================

}
