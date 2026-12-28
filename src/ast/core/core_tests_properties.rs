    // ==================== Property-Based Tests ====================

    proptest! {
        #[test]
        fn prop_column_store_push_returns_sequential_keys(count in 1usize..100) {
            let mut store: ColumnStore<i32> = ColumnStore::new(count);
            let keys: Vec<_> = (0..count).map(|i| store.push(i as i32)).collect();

            for (expected_key, actual_key) in keys.iter().enumerate() {
                prop_assert_eq!(*actual_key, expected_key as NodeKey);
            }
        }

    }

    // ==================== Edge Case Tests ====================

    #[test]
    fn test_proof_annotation_with_all_optional_fields() {
        let annotation = ProofAnnotation {
            annotation_id: Uuid::new_v4(),
            property_proven: PropertyType::FunctionalCorrectness("spec".to_string()),
            specification_id: Some("spec_id".to_string()),
            method: VerificationMethod::FormalProof {
                prover: "Coq".to_string(),
            },
            tool_name: "coqc".to_string(),
            tool_version: "8.15".to_string(),
            confidence_level: ConfidenceLevel::High,
            assumptions: vec!["assumption1".to_string(), "assumption2".to_string()],
            evidence_type: EvidenceType::ProofScriptReference {
                uri: "file://proof.v".to_string(),
            },
            evidence_location: Some("/proofs/memory.v".to_string()),
            date_verified: Utc::now(),
        };

        let json = serde_json::to_string(&annotation).expect("serialization failed");
        let deserialized: ProofAnnotation =
            serde_json::from_str(&json).expect("deserialization failed");

        assert_eq!(annotation.specification_id, deserialized.specification_id);
        assert_eq!(annotation.assumptions.len(), deserialized.assumptions.len());
        assert_eq!(annotation.evidence_location, deserialized.evidence_location);
    }

    #[test]
    fn test_language_parsers_default() {
        let parsers = LanguageParsers::default();
        // Just verify it can be created - it's a placeholder struct
        let _ = parsers;
    }

