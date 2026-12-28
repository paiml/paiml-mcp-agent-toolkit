#![cfg_attr(coverage_nightly, coverage(off))]
//! WebAssembly language detection
//!
//! This module provides language detection for WebAssembly variants.

/// WebAssembly language detector
pub struct WasmLanguageDetector;

impl WasmLanguageDetector {
    /// Create a new language detector
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self
    }

    /// Detect if content is `AssemblyScript`
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn is_assemblyscript(&self, content: &str) -> bool {
        // Check for AssemblyScript-specific keywords and patterns
        content.contains("@global")
            || content.contains("@inline")
            || content.contains("@external")
            || content.contains("i32")
            || content.contains("f64")
            || content.contains("memory.")
            || (content.contains("export") && content.contains("function"))
    }
}

impl Default for WasmLanguageDetector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detector_new() {
        let detector = WasmLanguageDetector::new();
        let _ = detector; // Verify creation
    }

    #[test]
    fn test_detector_default() {
        let detector = WasmLanguageDetector;
        let _ = detector;
    }

    #[test]
    fn test_assemblyscript_detection() {
        let detector = WasmLanguageDetector::new();

        let as_content = "export function test(): i32 { return 42; }";
        assert!(detector.is_assemblyscript(as_content));

        let js_content = "function test() { return 42; }";
        assert!(!detector.is_assemblyscript(js_content));
    }

    #[test]
    fn test_assemblyscript_keywords() {
        let detector = WasmLanguageDetector::new();

        // Test each keyword pattern
        assert!(detector.is_assemblyscript("@global decorator"));
        assert!(detector.is_assemblyscript("@inline function"));
        assert!(detector.is_assemblyscript("@external import"));
        assert!(detector.is_assemblyscript("let x: i32 = 0"));
        assert!(detector.is_assemblyscript("let y: f64 = 0.0"));
        assert!(detector.is_assemblyscript("memory.grow(1)"));
    }
}
