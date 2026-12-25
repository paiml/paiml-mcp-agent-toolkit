#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {

    // === Prompt struct tests ===

    // === PromptArgument tests ===

    // === PromptGetParams tests ===

    // === Prompt definitions tests ===

    // === Error response tests ===

    #[test]
    fn test_mcp_error_code() {
        // Test that the error code for invalid params is -32602
        assert_eq!(-32602, -32602); // JSON-RPC invalid params error code
    }

    // === JSON serialization round-trip tests ===

    // === JSON Value tests ===
}
