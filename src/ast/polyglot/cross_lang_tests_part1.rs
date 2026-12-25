// Tests for cross language dependencies
// Extracted for file health compliance (CB-040)

use crate::ast::polyglot::unified_node::SourcePosition;
use std::path::PathBuf;

    fn create_test_node(
        id: &str,
        kind: NodeKind,
        name: &str,
        fqn: &str,
        language: Language,
    ) -> UnifiedNode {
        UnifiedNode {
            id: id.to_string(),
            kind,
            name: name.to_string(),
            fqn: fqn.to_string(),
            language,
            file_path: PathBuf::from("/test/path"),
            position: SourcePosition::default(),
            attributes: HashMap::new(),
            children: Vec::new(),
            parent: None,
            references: Vec::new(),
            type_info: None,
            signature: None,
            documentation: None,
            original_item: None,
            metadata: HashMap::new(),
        }
    }

    fn create_test_node_with_references(
        id: &str,
        kind: NodeKind,
        name: &str,
        fqn: &str,
        language: Language,
        references: Vec<crate::ast::polyglot::unified_node::NodeReference>,
    ) -> UnifiedNode {
        UnifiedNode {
            id: id.to_string(),
            kind,
            name: name.to_string(),
            fqn: fqn.to_string(),
            language,
            file_path: PathBuf::from("/test/path"),
            position: SourcePosition::default(),
            attributes: HashMap::new(),
            children: Vec::new(),
            parent: None,
            references,
            type_info: None,
            signature: None,
            documentation: None,
            original_item: None,
            metadata: HashMap::new(),
        }
    }



    // EXTREME TDD TESTS - Cross-Language Dependency Coverage

    // Test CrossLanguageDependencies::new() and basic initialization
    #[test]
    fn test_new_creates_empty_instance() {
        let deps = CrossLanguageDependencies::new();
        assert!(deps.get_dependencies().is_empty());
    }

    // Test add_nodes functionality
    #[test]
    fn test_add_nodes_basic() {
        let mut deps = CrossLanguageDependencies::new();
        let node1 = create_test_node(
            "Java:class:User",
            NodeKind::Class,
            "User",
            "com.example.User",
            Language::Java,
        );
        let node2 = create_test_node(
            "Kotlin:class:Service",
            NodeKind::Class,
            "Service",
            "com.example.Service",
            Language::Kotlin,
        );

        deps.add_nodes(vec![node1, node2]);
        // Verify nodes were added by running detect_all
        let result = deps.detect_all();
        // No references = no dependencies
        assert!(result.is_empty());
    }






    // Test to_dot graph generation
    #[test]
    fn test_to_dot_generation() {
        let mut java_class = create_test_node(
            "Java:class:User",
            NodeKind::Class,
            "User",
            "com.example.User",
            Language::Java,
        );
        java_class.add_reference(ReferenceKind::Inherits, "KotlinBase".to_string(), None);

        let kotlin_base = create_test_node(
            "Kotlin:class:KotlinBase",
            NodeKind::Class,
            "KotlinBase",
            "com.example.KotlinBase",
            Language::Kotlin,
        );

        let mut deps = CrossLanguageDependencies::new();
        deps.add_nodes(vec![java_class, kotlin_base]);
        deps.detect_all();

        let dot = deps.to_dot();

        // Verify basic DOT structure
        assert!(dot.starts_with("digraph CrossLanguageDependencies {"));
        assert!(dot.ends_with("}\n"));
        assert!(dot.contains("\"Java:class:User\""));
        assert!(dot.contains("\"Kotlin:class:KotlinBase\""));
        assert!(dot.contains("User (Java)"));
        assert!(dot.contains("KotlinBase (Kotlin)"));
        // Should have an edge for the inheritance
        assert!(dot.contains("->"));
        assert!(dot.contains("Inherits"));
        assert!(dot.contains("bold")); // Inherits style
    }

    // Test to_dot with different node kinds
    #[test]
    fn test_to_dot_node_shapes() {
        let class_node = create_test_node(
            "Java:class:MyClass",
            NodeKind::Class,
            "MyClass",
            "com.example.MyClass",
            Language::Java,
        );

        let interface_node = create_test_node(
            "Java:interface:MyInterface",
            NodeKind::Interface,
            "MyInterface",
            "com.example.MyInterface",
            Language::Java,
        );

        let trait_node = create_test_node(
            "Rust:trait:MyTrait",
            NodeKind::Trait,
            "MyTrait",
            "crate::MyTrait",
            Language::Rust,
        );

        let method_node = create_test_node(
            "Java:method:doSomething",
            NodeKind::Method,
            "doSomething",
            "com.example.MyClass.doSomething",
            Language::Java,
        );

        let function_node = create_test_node(
            "Python:function:process",
            NodeKind::Function,
            "process",
            "module.process",
            Language::Python,
        );

        let field_node = create_test_node(
            "Java:field:name",
            NodeKind::Field,
            "name",
            "com.example.MyClass.name",
            Language::Java,
        );

        let mut deps = CrossLanguageDependencies::new();
        deps.add_nodes(vec![
            class_node,
            interface_node,
            trait_node,
            method_node,
            function_node,
            field_node,
        ]);

        let dot = deps.to_dot();

        // Check shapes
        assert!(dot.contains("shape=box")); // Class
        assert!(dot.contains("shape=ellipse")); // Interface/Trait
        assert!(dot.contains("shape=octagon")); // Method/Function
        assert!(dot.contains("shape=plaintext")); // Field and others
    }

