// High-performance MCP tool discovery system
//
// Implements the optimizations from docs/implementation/mcp-discovery-fixes.md:
// - Zero-copy initialization with compile-time tool registry
// - Trigram-based fuzzy matching for >90% discovery success
// - Contextual aliases via static dispatch table
// - Sub-10ms initialization time

// Include generated optimization tables from build.rs
include!(concat!(env!("OUT_DIR"), "/tool_registry.rs"));
include!(concat!(env!("OUT_DIR"), "/alias_table.rs"));
include!(concat!(env!("OUT_DIR"), "/trigram_index.rs"));

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_trigram_similarity() {
        let index = TrigramIndex;

        // Exact match
        assert_eq!(index.similarity_score("test", "test"), 1.0);

        // Partial match
        let score = index.similarity_score("complexity", "complex");
        assert!(score > 0.5);

        // No match
        let score = index.similarity_score("abc", "xyz");
        assert!(score < 0.1);
    }
}

// Include comprehensive integration tests
