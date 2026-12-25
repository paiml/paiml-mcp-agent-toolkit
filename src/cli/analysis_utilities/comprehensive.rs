// Comprehensive and serve handlers - extracted for file health (CB-040)
// Split into submodules for maintainability (PMAT-503)

// Serve handlers (HTTP, WebSocket, SSE, hybrid, full server)

// Type definitions (reports, violations, quality gate results)
include!("comprehensive_types.rs");

// Analysis runner functions (complexity, SATD, TDG, dead code, defects, duplicates)

// Helper functions for handle_analyze_comprehensive
// Toyota Way Extract Method: Reduce complexity by separating analysis execution from output formatting
