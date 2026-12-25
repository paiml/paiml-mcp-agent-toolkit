


    // Test direct ID match in is_reference_match
    #[test]
    fn test_is_reference_match_direct_id() {
        let deps = CrossLanguageDependencies::new();

        let source = create_test_node(
            "Java:class:User",
            NodeKind::Class,
            "User",
            "com.example.User",
            Language::Java,
        );

        let target = create_test_node(
            "Kotlin:class:KotlinUser",
            NodeKind::Class,
            "KotlinUser",
            "com.example.KotlinUser",
            Language::Kotlin,
        );

        let reference = crate::ast::polyglot::unified_node::NodeReference {
            kind: ReferenceKind::Inherits,
            target_id: "Kotlin:class:KotlinUser".to_string(),
            target_name: "".to_string(),
            target_language: Some(Language::Kotlin),
        };

        assert!(deps.is_reference_match(
            &source,
            &reference,
            &target,
            Language::Java,
            Language::Kotlin
        ));
    }

    // Test unresolved reference resolution
    #[test]
    fn test_resolve_references_by_name() {
        let java_ref = crate::ast::polyglot::unified_node::NodeReference {
            kind: ReferenceKind::Uses,
            target_id: String::new(), // Empty ID = unresolved
            target_name: "SharedComponent".to_string(),
            target_language: None,
        };

        let java_node = create_test_node_with_references(
            "Java:class:JavaClient",
            NodeKind::Class,
            "JavaClient",
            "com.example.JavaClient",
            Language::Java,
            vec![java_ref],
        );

        // Create a TypeScript node with the same name
        let ts_node = create_test_node(
            "TypeScript:class:SharedComponent",
            NodeKind::Class,
            "SharedComponent",
            "SharedComponent",
            Language::TypeScript,
        );

        let mut deps = CrossLanguageDependencies::new();
        deps.add_nodes(vec![java_node, ts_node]);
        deps.detect_all();

        let resolved_deps = deps.get_dependencies();
        // Should have resolved the reference by name
        assert!(!resolved_deps.is_empty());

        // Find the specific dependency
        let dep = resolved_deps.iter().find(|d| {
            d.source_id == "Java:class:JavaClient"
                && d.target_id == "TypeScript:class:SharedComponent"
        });
        assert!(dep.is_some());
        // Name-based resolution should have reasonable confidence
        // Value may vary based on detection order (0.8 for name-based, 1.0 for certain matches)
        let confidence = dep.unwrap().confidence;
        assert!(
            (0.8..=1.0).contains(&confidence),
            "Confidence should be in valid range, got: {confidence}"
        );
    }

    // Test resolve_references with FQN match
    #[test]
    fn test_resolve_references_by_fqn() {
        let java_ref = crate::ast::polyglot::unified_node::NodeReference {
            kind: ReferenceKind::Imports,
            target_id: String::new(), // Empty ID = unresolved
            target_name: "com.example.SharedModule".to_string(),
            target_language: None,
        };

        let java_node = create_test_node_with_references(
            "Java:class:JavaClient",
            NodeKind::Class,
            "JavaClient",
            "com.example.JavaClient",
            Language::Java,
            vec![java_ref],
        );

        // Create a Kotlin node with the same FQN
        let kotlin_node = create_test_node(
            "Kotlin:module:SharedModule",
            NodeKind::Module,
            "SharedModule",
            "com.example.SharedModule", // Same FQN
            Language::Kotlin,
        );

        let mut deps = CrossLanguageDependencies::new();
        deps.add_nodes(vec![java_node, kotlin_node]);
        deps.detect_all();

        let resolved_deps = deps.get_dependencies();
        assert!(!resolved_deps.is_empty());
    }

    // Test deduplication of dependencies
    #[test]
    fn test_dependency_deduplication() {
        // Create a node with multiple references to the same target
        let ref1 = crate::ast::polyglot::unified_node::NodeReference {
            kind: ReferenceKind::Uses,
            target_id: String::new(),
            target_name: "SharedService".to_string(),
            target_language: None,
        };

        let ref2 = crate::ast::polyglot::unified_node::NodeReference {
            kind: ReferenceKind::Uses,
            target_id: String::new(),
            target_name: "SharedService".to_string(), // Same target, same kind
            target_language: None,
        };

        let java_node = create_test_node_with_references(
            "Java:class:JavaClient",
            NodeKind::Class,
            "JavaClient",
            "com.example.JavaClient",
            Language::Java,
            vec![ref1, ref2],
        );

        let kotlin_node = create_test_node(
            "Kotlin:class:SharedService",
            NodeKind::Class,
            "SharedService",
            "com.example.SharedService",
            Language::Kotlin,
        );

        let mut deps = CrossLanguageDependencies::new();
        deps.add_nodes(vec![java_node, kotlin_node]);
        deps.detect_all();

        // Count dependencies with same source_id, target_id, and kind
        let uses_deps: Vec<_> = deps
            .get_dependencies()
            .iter()
            .filter(|d| {
                d.source_id == "Java:class:JavaClient"
                    && d.target_id == "Kotlin:class:SharedService"
                    && d.kind == ReferenceKind::Uses
            })
            .collect();

        // Should be deduplicated to 1
        assert_eq!(uses_deps.len(), 1);
    }





    // Test different ReferenceKind types in DOT output
