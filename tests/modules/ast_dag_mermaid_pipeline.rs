//! AST→DAG→Mermaid Pipeline Integration Tests
//!
//! Tests the complete data flow from AST analysis through DAG generation to Mermaid visualization.
//! Verifies that metadata propagation and data integrity are maintained throughout the pipeline.

use pmat::models::dag::NodeType;

#[test]
fn test_metadata_serialization() {
    // Test that metadata can be properly serialized/deserialized
    let mut metadata = rustc_hash::FxHashMap::default();
    metadata.insert("file_path".to_string(), "src/main.rs".to_string());
    metadata.insert("module_path".to_string(), "main".to_string());
    metadata.insert("display_name".to_string(), "main".to_string());
    metadata.insert("node_type".to_string(), "Function".to_string());
    metadata.insert("language".to_string(), "rust".to_string());

    let node = pmat::models::dag::NodeInfo {
        id: "test_node".to_string(),
        label: "Test Node".to_string(),
        node_type: NodeType::Function,
        file_path: "src/main.rs".to_string(),
        line_number: 42,
        complexity: 5,
        metadata,
    };

    // Test serialization
    let serialized = serde_json::to_string(&node).unwrap();
    assert!(serialized.contains("file_path"));
    assert!(serialized.contains("src/main.rs"));

    // Test deserialization
    let deserialized: pmat::models::dag::NodeInfo = serde_json::from_str(&serialized).unwrap();

    assert_eq!(deserialized.id, "test_node");
    assert_eq!(
        deserialized.metadata.get("file_path"),
        Some(&"src/main.rs".to_string())
    );
    assert_eq!(
        deserialized.metadata.get("language"),
        Some(&"rust".to_string())
    );
}
