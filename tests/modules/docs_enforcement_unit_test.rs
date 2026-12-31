//! Unit test for documentation enforcement quality check
//!
//! PMAT-7001 Phase 3

use super::docs_enforcement::mcp_checker::{load_mcp_tool_definitions, validate_mcp_documentation};

#[test]
fn test_load_and_validate_mcp_tools() {
    let tools_result = load_mcp_tool_definitions();
    assert!(
        tools_result.is_ok(),
        "Should load MCP tools: {:?}",
        tools_result.err()
    );

    let tools = tools_result.unwrap();
    assert!(!tools.is_empty(), "Should have at least one tool");

    println!("Loaded {} MCP tools", tools.len());

    for tool in tools {
        println!("Validating tool: {}", tool.name);
        let report = validate_mcp_documentation(&tool);
        assert!(
            report.is_ok(),
            "Validation should succeed for {}: {:?}",
            tool.name,
            report.err()
        );

        let report = report.unwrap();
        println!(
            "  Tool {} valid: {}, issues: {}",
            tool.name,
            report.is_valid(),
            report.issues.len()
        );
        println!(
            "    has_description: {}, description_length: {}, description_is_generic: {}",
            report.has_description, report.description_length, report.description_is_generic
        );
        println!(
            "    has_input_schema: {}, parameters: {}",
            report.has_input_schema,
            report.parameters.len()
        );

        for param in &report.parameters {
            if !param.is_valid() {
                println!("    Invalid param: {}", param.name);
                println!("      has_description: {}, description_is_generic: {}, has_type: {}, issues: {}",
                    param.has_description, param.description_is_generic, param.has_type, param.issues.len());
                for issue in &param.issues {
                    println!("        - {}", issue);
                }
            }
        }

        if !report.is_valid() {
            for issue in &report.issues {
                println!("    Issue: {}", issue);
            }
        }
    }
}
