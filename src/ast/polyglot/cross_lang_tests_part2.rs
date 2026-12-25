    // Test to_dot with implements relationship (dashed style)
    #[test]
    fn test_to_dot_implements_style() {
        let mut java_class = create_test_node(
            "Java:class:User",
            NodeKind::Class,
            "User",
            "com.example.User",
            Language::Java,
        );
        java_class.add_reference(
            ReferenceKind::Implements,
            "KotlinInterface".to_string(),
            None,
        );

        let kotlin_interface = create_test_node(
            "Kotlin:interface:KotlinInterface",
            NodeKind::Interface,
            "KotlinInterface",
            "com.example.KotlinInterface",
            Language::Kotlin,
        );

        let mut deps = CrossLanguageDependencies::new();
        deps.add_nodes(vec![java_class, kotlin_interface]);
        deps.detect_all();

        let dot = deps.to_dot();
        assert!(dot.contains("dashed")); // Implements style
    }

    // Test language_color for all languages
    #[test]
    fn test_language_colors() {
        let deps = CrossLanguageDependencies::new();

        // Test all specific language colors
        assert_eq!(deps.language_color(Language::Java), "\"#b07219\"");
        assert_eq!(deps.language_color(Language::Kotlin), "\"#A97BFF\"");
        assert_eq!(deps.language_color(Language::Scala), "\"#c22d40\"");
        assert_eq!(deps.language_color(Language::TypeScript), "\"#2b7489\"");
        assert_eq!(deps.language_color(Language::JavaScript), "\"#f1e05a\"");
        assert_eq!(deps.language_color(Language::Python), "\"#3572A5\"");
        assert_eq!(deps.language_color(Language::Rust), "\"#dea584\"");
        assert_eq!(deps.language_color(Language::Go), "\"#00ADD8\"");
        assert_eq!(deps.language_color(Language::Cpp), "\"#f34b7d\"");
        // Test fallback for other languages
        assert_eq!(deps.language_color(Language::Ruby), "\"#bbbbbb\"");
        assert_eq!(deps.language_color(Language::Swift), "\"#bbbbbb\"");
        assert_eq!(deps.language_color(Language::Php), "\"#bbbbbb\"");
        assert_eq!(deps.language_color(Language::CSharp), "\"#bbbbbb\"");
        assert_eq!(deps.language_color(Language::Other(999)), "\"#bbbbbb\"");
    }













