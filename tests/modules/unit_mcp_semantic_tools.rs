use pmat::mcp::tools::semantic_search_tools::*;

#[test]
fn test_semantic_search_schema() {
    let schema = SemanticSearchTool::schema();

    assert_eq!(schema["name"], "semantic_search");
    assert!(schema["description"].is_string());
    assert_eq!(schema["parameters"]["type"], "object");
    assert!(schema["parameters"]["properties"]["query"].is_object());
    assert!(schema["parameters"]["properties"]["mode"].is_object());
    assert!(schema["parameters"]["required"].is_array());
}
