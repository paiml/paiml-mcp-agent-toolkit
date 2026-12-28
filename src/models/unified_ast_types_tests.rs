// Extracted from unified_ast_types.rs for file health (CB-040)
#[cfg_attr(coverage_nightly, coverage(off))]
mod unified_ast_types_tests {
    use super::*;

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
}
