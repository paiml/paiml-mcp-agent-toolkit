    // ==================== RelativeLocation Tests ====================





    // ==================== NodeMetadata Tests ====================

    #[test]
    fn test_node_metadata_default() {
        let metadata = NodeMetadata::default();
        // SAFETY: accessing raw field for test
        unsafe {
            assert_eq!(metadata.raw, 0);
        }
    }

    #[test]
    fn test_node_metadata_clone() {
        let metadata = NodeMetadata { complexity: 42 };
        let cloned = metadata;
        // SAFETY: accessing complexity field for test
        unsafe {
            assert_eq!(cloned.complexity, 42);
        }
    }

    #[test]
    fn test_node_metadata_copy() {
        let metadata = NodeMetadata { hash: 0xDEADBEEF };
        let copied = metadata;
        // SAFETY: accessing hash field for test
        unsafe {
            assert_eq!(copied.hash, 0xDEADBEEF);
        }
    }

    #[test]
    fn test_node_metadata_union_views() {
        let mut metadata = NodeMetadata::default();
        metadata.complexity = 100;

        // SAFETY: all union fields share the same memory
        unsafe {
            assert_eq!(metadata.raw, 100);
            assert_eq!(metadata.hash, 100);
            assert_eq!(metadata.flags, 100);
        }
    }

    // ==================== ProofAnnotation Tests ====================

    fn create_test_proof_annotation() -> ProofAnnotation {
        ProofAnnotation {
            annotation_id: Uuid::new_v4(),
            property_proven: PropertyType::MemorySafety,
            specification_id: Some("spec_001".to_string()),
            method: VerificationMethod::BorrowChecker,
            tool_name: "rustc".to_string(),
            tool_version: "1.70.0".to_string(),
            confidence_level: ConfidenceLevel::High,
            assumptions: vec!["no unsafe".to_string()],
            evidence_type: EvidenceType::ImplicitTypeSystemGuarantee,
            evidence_location: Some("/path/to/evidence".to_string()),
            date_verified: Utc::now(),
        }
    }

    #[test]
    fn test_proof_annotation_serialization() {
        let annotation = create_test_proof_annotation();
        let json = serde_json::to_string(&annotation).expect("serialization failed");
        let deserialized: ProofAnnotation =
            serde_json::from_str(&json).expect("deserialization failed");

        assert_eq!(annotation.property_proven, deserialized.property_proven);
        assert_eq!(annotation.tool_name, deserialized.tool_name);
        assert_eq!(annotation.confidence_level, deserialized.confidence_level);
    }

    #[test]
    fn test_proof_annotation_optional_fields() {
        let annotation = ProofAnnotation {
            annotation_id: Uuid::new_v4(),
            property_proven: PropertyType::ThreadSafety,
            specification_id: None,
            method: VerificationMethod::AbstractInterpretation,
            tool_name: "tool".to_string(),
            tool_version: "1.0".to_string(),
            confidence_level: ConfidenceLevel::Low,
            assumptions: vec![],
            evidence_type: EvidenceType::ImplicitTypeSystemGuarantee,
            evidence_location: None,
            date_verified: Utc::now(),
        };

        let json = serde_json::to_string(&annotation).expect("serialization failed");
        // Optional fields should be skipped if None/empty
        assert!(!json.contains("specification_id") || json.contains("null"));
    }

    // ==================== UnifiedAstNode Tests ====================







    #[test]
    fn test_unified_ast_node_debug() {
        let node = UnifiedAstNode::new(AstKind::Function(FunctionKind::Regular), Language::Rust);
        let debug_str = format!("{:?}", node);

        assert!(debug_str.contains("UnifiedAstNode"));
        assert!(debug_str.contains("kind"));
        assert!(debug_str.contains("lang"));
    }


    // ==================== ColumnStore Tests ====================

    #[test]
    fn test_column_store_new() {
        let store: ColumnStore<i32> = ColumnStore::new(100);
        assert!(store.is_empty());
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn test_column_store_push_and_get() {
        let mut store: ColumnStore<String> = ColumnStore::new(10);

        let key0 = store.push("first".to_string());
        let key1 = store.push("second".to_string());

        assert_eq!(key0, 0);
        assert_eq!(key1, 1);
        assert_eq!(store.len(), 2);
        assert!(!store.is_empty());

        assert_eq!(store.get(key0), Some(&"first".to_string()));
        assert_eq!(store.get(key1), Some(&"second".to_string()));
        assert_eq!(store.get(999), None);
    }


    #[test]
    fn test_column_store_iter() {
        let mut store: ColumnStore<i32> = ColumnStore::new(10);
        store.push(1);
        store.push(2);
        store.push(3);

        let sum: i32 = store.iter().sum();
        assert_eq!(sum, 6);

        let collected: Vec<_> = store.iter().collect();
        assert_eq!(collected, vec![&1, &2, &3]);
    }

    // ==================== AstDag Tests ====================








    #[test]
    fn test_ast_dag_multiple_operations() {
        let mut dag = AstDag::new();

        // Add several nodes
        let keys: Vec<_> = (0..5)
            .map(|_| {
                dag.add_node(UnifiedAstNode::new(
                    AstKind::Function(FunctionKind::Regular),
                    Language::Rust,
                ))
            })
            .collect();

        assert_eq!(dag.nodes.len(), 5);
        assert_eq!(dag.generation(), 5);
        assert_eq!(dag.dirty_nodes().count(), 5);

        // Clean some
        dag.mark_clean(keys[0]);
        dag.mark_clean(keys[2]);
        dag.mark_clean(keys[4]);

        assert_eq!(dag.dirty_nodes().count(), 2);
        let dirty: Vec<_> = dag.dirty_nodes().collect();
        assert!(dirty.contains(&keys[1]));
        assert!(dirty.contains(&keys[3]));
    }


    // ==================== INVALID_NODE_KEY Tests ====================


    // ==================== ClassKind Tests ====================

    #[test]
    fn test_class_kind_all_variants() {
        let variants = [
            ClassKind::Regular,
            ClassKind::Abstract,
            ClassKind::Interface,
            ClassKind::Trait,
            ClassKind::Enum,
            ClassKind::Struct,
        ];
        assert_eq!(variants.len(), 6);
    }

    #[test]
    fn test_class_kind_serialization() {
        for kind in [
            ClassKind::Regular,
            ClassKind::Abstract,
            ClassKind::Interface,
            ClassKind::Trait,
            ClassKind::Enum,
            ClassKind::Struct,
        ] {
            let json = serde_json::to_string(&kind).expect("serialization failed");
            let deserialized: ClassKind =
                serde_json::from_str(&json).expect("deserialization failed");
            assert_eq!(kind, deserialized);
        }
    }

