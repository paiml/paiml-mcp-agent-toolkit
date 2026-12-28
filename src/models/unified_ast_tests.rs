use super::*;

// === Node size and alignment tests ===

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

// === Language enum tests ===

#[test]
fn test_language_values() {
    assert_eq!(Language::Rust as u8, 0);
    assert_eq!(Language::TypeScript as u8, 1);
    assert_eq!(Language::JavaScript as u8, 2);
    assert_eq!(Language::Python as u8, 3);
    assert_eq!(Language::Markdown as u8, 4);
    assert_eq!(Language::Makefile as u8, 5);
}

#[test]
fn test_language_clone() {
    let lang = Language::Rust;
    let cloned = lang;
    assert_eq!(lang, cloned);
}

#[test]
fn test_language_equality() {
    assert_eq!(Language::Rust, Language::Rust);
    assert_ne!(Language::Rust, Language::Python);
}

#[test]
fn test_language_debug() {
    let lang = Language::TypeScript;
    let debug_str = format!("{:?}", lang);
    assert_eq!(debug_str, "TypeScript");
}

// === NodeFlags tests ===

// === BytePos tests ===

#[test]
fn test_byte_pos_ordering() {
    let pos1 = BytePos(10);
    let pos2 = BytePos(20);
    assert!(pos1 < pos2);
    assert!(pos2 > pos1);
    assert!(pos1 <= pos1);
}

#[test]
fn test_byte_pos_equality() {
    let pos1 = BytePos(50);
    let pos2 = BytePos(50);
    assert_eq!(pos1, pos2);
}

// === Span tests ===

#[test]
fn test_span_new() {
    let span = Span::new(10, 50);
    assert_eq!(span.start.0, 10);
    assert_eq!(span.end.0, 50);
}

#[test]
fn test_span_is_empty() {
    let empty_span = Span::new(10, 10);
    assert!(empty_span.is_empty());

    let non_empty = Span::new(0, 1);
    assert!(!non_empty.is_empty());
}

#[test]
fn test_span_is_empty_invalid() {
    let invalid_span = Span::new(50, 30);
    assert!(invalid_span.is_empty());
}

#[test]
fn test_span_equality() {
    let span1 = Span::new(0, 100);
    let span2 = Span::new(0, 100);
    assert_eq!(span1, span2);
}

// === Location tests ===

#[test]
fn test_location_new() {
    let loc = Location::new(PathBuf::from("test.rs"), 0, 100);
    assert_eq!(loc.file_path, PathBuf::from("test.rs"));
    assert_eq!(loc.span.start.0, 0);
    assert_eq!(loc.span.end.0, 100);
}

#[test]
fn test_location_equality() {
    let loc1 = Location::new(PathBuf::from("test.rs"), 0, 100);
    let loc2 = Location::new(PathBuf::from("test.rs"), 0, 100);
    assert_eq!(loc1, loc2);
}

// === QualifiedName tests ===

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
fn test_qualified_name_empty_module_path() {
    let qname = QualifiedName::new(vec![], "foo".to_string());
    assert!(qname.module_path.is_empty());
    assert_eq!(qname.name, "foo");
}

#[test]
fn test_qualified_name_to_qualified_string() {
    let qname = QualifiedName::new(
        vec!["std".to_string(), "io".to_string()],
        "Write".to_string(),
    );
    assert_eq!(qname.to_qualified_string(), "std::io::Write");
}

#[test]
fn test_qualified_name_single_name_to_string() {
    let qname = QualifiedName::new(vec![], "main".to_string());
    assert_eq!(qname.to_qualified_string(), "main");
}

#[test]
fn test_qualified_name_equality() {
    let qname1 = QualifiedName::new(vec!["a".to_string()], "b".to_string());
    let qname2 = QualifiedName::new(vec!["a".to_string()], "b".to_string());
    assert_eq!(qname1, qname2);
}

#[test]
fn test_qualified_name_from_str() {
    let qname: QualifiedName = "std::collections::HashMap".parse().unwrap();
    assert_eq!(qname.module_path, vec!["std", "collections"]);
    assert_eq!(qname.name, "HashMap");
}

#[test]
fn test_qualified_name_from_str_simple() {
    let qname: QualifiedName = "main".parse().unwrap();
    assert!(qname.module_path.is_empty());
    assert_eq!(qname.name, "main");
}

// === AstDag tests ===

#[test]
fn test_ast_dag_generation() {
    let dag = AstDag::new();
    let gen = dag.generation.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(gen, 0);
}

// === INVALID_NODE_KEY tests ===

// === UnifiedAstNode tests ===
