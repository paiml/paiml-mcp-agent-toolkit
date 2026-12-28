// Tests for CrossLanguageDependencies::is_reference_match.
// Extracted sibling file to cross_lang_tests_part*.rs to keep each part
// under the 500-line file-health gate.

/// Name match branch: empty target_id forces name comparison;
/// target_name == target.name returns true.
#[test]
fn test_is_reference_match_name() {
    let deps = CrossLanguageDependencies::new();

    let source = create_test_node(
        "Java:class:A",
        NodeKind::Class,
        "A",
        "com.example.A",
        Language::Java,
    );
    let target = create_test_node(
        "Kotlin:class:Shared",
        NodeKind::Class,
        "Shared",
        "pkg.Shared",
        Language::Kotlin,
    );
    let reference = crate::ast::polyglot::unified_node::NodeReference {
        kind: ReferenceKind::Uses,
        target_id: String::new(),
        target_name: "Shared".to_string(),
        target_language: None,
    };

    assert!(deps.is_reference_match(
        &source,
        &reference,
        &target,
        Language::Java,
        Language::Kotlin,
    ));
}

/// FQN match branch: target_name matches target.fqn (not target.name).
#[test]
fn test_is_reference_match_fqn() {
    let deps = CrossLanguageDependencies::new();

    let source = create_test_node(
        "Java:class:A",
        NodeKind::Class,
        "A",
        "com.example.A",
        Language::Java,
    );
    let target = create_test_node(
        "Kotlin:module:Mod",
        NodeKind::Module,
        "Mod",
        "com.example.Shared",
        Language::Kotlin,
    );
    let reference = crate::ast::polyglot::unified_node::NodeReference {
        kind: ReferenceKind::Imports,
        target_id: String::new(),
        target_name: "com.example.Shared".to_string(),
        target_language: None,
    };

    assert!(deps.is_reference_match(
        &source,
        &reference,
        &target,
        Language::Java,
        Language::Kotlin,
    ));
}

/// No-match branch: unrelated names/ids and no resolver path → false.
#[test]
fn test_is_reference_match_none() {
    let deps = CrossLanguageDependencies::new();

    let source = create_test_node(
        "Python:class:Foo",
        NodeKind::Class,
        "Foo",
        "pkg.Foo",
        Language::Python,
    );
    let target = create_test_node(
        "Python:class:Bar",
        NodeKind::Class,
        "Bar",
        "pkg.Bar",
        Language::Python,
    );
    let reference = crate::ast::polyglot::unified_node::NodeReference {
        kind: ReferenceKind::Uses,
        target_id: "OtherId".to_string(),
        target_name: "OtherName".to_string(),
        target_language: None,
    };

    assert!(!deps.is_reference_match(
        &source,
        &reference,
        &target,
        Language::Python,
        Language::Python,
    ));
}

