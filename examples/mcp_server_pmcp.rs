//! Runs the MCP server of pmat inside another program.
//!
//! ```bash
//! cargo run --example mcp_server_pmcp            # speaks MCP on stdin and stdout
//! cargo run --example mcp_server_pmcp -- --list  # prints the tools and ends
//! ```

use pmat::mcp_pmcp::tool_manifest::LIVE_MCP_TOOLS;
use pmat::mcp_pmcp::UnifiedServer;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|arg| arg == "--list") {
        for (tool, _) in LIVE_MCP_TOOLS {
            println!("{tool}");
        }
        return Ok(());
    }
    UnifiedServer::new()?.run().await
}
