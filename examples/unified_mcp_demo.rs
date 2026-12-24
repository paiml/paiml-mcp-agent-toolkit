//! Example demonstrating the unified MCP server with quality proxy integration
//!
//! This example shows how the unified MCP server consolidates all tools
//! into a single pmcp-based implementation.
//!
//! Run with: cargo run --example unified_mcp_demo

use pmat::mcp_pmcp::UnifiedServer;
use serde_json::json;
use std::io::{self, Write};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("=== PMAT Unified MCP Server Demo ===\n");

    // Create the unified server
    println!("Creating unified MCP server...");
    let _server = UnifiedServer::new()?;

    println!("✅ Server created successfully");
    println!("\nThe unified server provides:");
    println!("  • Analysis tools (complexity, SATD, dead code, etc.)");
    println!("  • Quality tools (quality_gate, quality_proxy)");
    println!("  • Context tools (git, generate_context, scaffold)");
    println!("\nKey features:");
    println!("  • Single implementation using pmcp SDK");
    println!("  • Type-safe tool handlers");

    // Demonstrate quality proxy configuration
    println!("\n=== Quality Proxy Configuration ===");
    let quality_config = json!({
        "max_complexity": 10,
        "allow_satd": false,
        "require_docs": true,
        "auto_format": true
    });

    println!("Quality enforcement settings:");
    println!("{}", serde_json::to_string_pretty(&quality_config)?);

    // Demonstrate tool discovery
    println!("\n=== Available Tools ===");
    let tools = vec![
        ("analyze_complexity", "Analyze code complexity metrics"),
        ("analyze_satd", "Detect self-admitted technical debt"),
        ("analyze_dead_code", "Find unused code"),
        ("quality_proxy", "Proxy code changes through quality gates"),
        ("quality_gate", "Run comprehensive quality checks"),
        ("generate_context", "Generate project context"),
    ];

    for (name, desc) in &tools {
        println!("  • {}: {}", name, desc);
    }

    // Demonstrate a sample quality proxy request
    println!("\n=== Sample Quality Proxy Request ===");
    let proxy_request = json!({
        "operation": "write",
        "file_path": "example.rs",
        "content": "fn hello() { println!(\"Hello!\"); }",
        "mode": "advisory",
        "quality_config": quality_config
    });

    println!("Request to quality_proxy tool:");
    println!("{}", serde_json::to_string_pretty(&proxy_request)?);

    println!("\n=== Running the Server ===");
    println!("To run the unified MCP server:");
    println!("  $ pmat --mode mcp");
    println!("\nOr programmatically:");
    println!("  let server = UnifiedServer::new()?;");
    println!("  server.run().await?;");

    println!("\n✅ Demo complete!");
    println!("\nPress Enter to exit...");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;

    Ok(())
}
