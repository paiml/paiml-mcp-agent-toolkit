#![cfg_attr(coverage_nightly, coverage(off))]
// Toyota Way: AST Strategy Pattern Implementation
//
// Consolidates the strategy pattern logic from ast_strategies.rs

/// Strategy selector for choosing appropriate AST parser
pub struct StrategySelector;

impl StrategySelector {
    /// Get all supported extensions
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn supported_extensions() -> Vec<&'static str> {
        #[allow(unused_mut)]
        let mut extensions = vec!["rs"]; // Rust is always supported

        #[cfg(feature = "typescript-ast")]
        {
            extensions.extend_from_slice(&["ts", "tsx", "js", "jsx", "mjs"]);
        }

        #[cfg(feature = "python-ast")]
        {
            extensions.extend_from_slice(&["py", "pyi", "pyw"]);
        }

        #[cfg(feature = "c-ast")]
        {
            extensions.extend_from_slice(&["c", "h"]);
        }

        #[cfg(feature = "cpp-ast")]
        {
            extensions.extend_from_slice(&["cpp", "cxx", "cc", "hpp", "hxx", "hh"]);
        }

        extensions
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod coverage_tests {
    use super::*;

    // ========================================================================
    // StrategySelector::select_for_extension tests
    // ========================================================================

    // ========================================================================
    // StrategySelector::supported_extensions tests
    // ========================================================================

    #[test]
    fn test_supported_extensions_always_includes_rust() {
        let extensions = StrategySelector::supported_extensions();
        assert!(extensions.contains(&"rs"));
        assert!(!extensions.is_empty());
    }

    #[cfg(feature = "typescript-ast")]
    #[test]
    fn test_supported_extensions_includes_typescript() {
        let extensions = StrategySelector::supported_extensions();
        assert!(extensions.contains(&"ts"));
        assert!(extensions.contains(&"tsx"));
        assert!(extensions.contains(&"js"));
        assert!(extensions.contains(&"jsx"));
        assert!(extensions.contains(&"mjs"));
    }

    #[cfg(feature = "python-ast")]
    #[test]
    fn test_supported_extensions_includes_python() {
        let extensions = StrategySelector::supported_extensions();
        assert!(extensions.contains(&"py"));
        assert!(extensions.contains(&"pyi"));
        assert!(extensions.contains(&"pyw"));
    }

    #[cfg(feature = "c-ast")]
    #[test]
    fn test_supported_extensions_includes_c() {
        let extensions = StrategySelector::supported_extensions();
        assert!(extensions.contains(&"c"));
        assert!(extensions.contains(&"h"));
    }

    #[cfg(feature = "cpp-ast")]
    #[test]
    fn test_supported_extensions_includes_cpp() {
        let extensions = StrategySelector::supported_extensions();
        assert!(extensions.contains(&"cpp"));
        assert!(extensions.contains(&"cxx"));
        assert!(extensions.contains(&"cc"));
        assert!(extensions.contains(&"hpp"));
        assert!(extensions.contains(&"hxx"));
        assert!(extensions.contains(&"hh"));
    }

    // ========================================================================
    // Strategy trait verification tests
    // ========================================================================

    // ========================================================================
    // Edge case tests
    // ========================================================================

    #[test]
    fn test_supported_extensions_returns_vec() {
        let extensions = StrategySelector::supported_extensions();
        // Should return a Vec
        assert!(!extensions.is_empty()); // At least "rs"
    }
}
