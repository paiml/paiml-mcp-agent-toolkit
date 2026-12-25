// Tests for polyglot analyzer
// Extracted for file health compliance (CB-040)

use super::*;

mod tests {
    use super::*;

    #[test]
    fn test_polyglot_analyzer_creation() {
        let analyzer = PolyglotAnalyzer::new();
        assert!(!analyzer.language_patterns.is_empty());
        assert!(!analyzer.architecture_signatures.is_empty());
    }

    #[test]
    fn test_language_pattern_initialization() {
        let analyzer = PolyglotAnalyzer::new();
        let rust_pattern = analyzer.language_patterns.get("rust").unwrap();
        assert!(rust_pattern.file_extensions.contains(&".rs".to_string()));
        assert!(rust_pattern
            ._build_files
            .contains(&"Cargo.toml".to_string()));
    }
}
