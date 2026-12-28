// correlation_engine_unit_tests.rs — Unit tests for the correlation engine
// Included by correlation_engine.rs — no `use` imports or inner attributes allowed

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_engine_creation() {
        let _engine = CorrelationEngine::new();
    }

    #[test]
    fn test_correlate_empty_inputs() {
        let engine = CorrelationEngine::new();
        let result = engine.correlate(&[], &[]);
        assert!(result.is_ok());
        assert_eq!(result.unwrap().len(), 0);
    }

    #[test]
    fn test_correlate_dwarf_only() {
        let engine = CorrelationEngine::new();

        let dwarf_entries = vec![DwarfDebugEntry {
            die_offset: 100,
            tag: "DW_TAG_subprogram".to_string(),
            name: Some("test_function".to_string()),
        }];

        let result = engine.correlate(&dwarf_entries, &[]).unwrap();

        // Should create mappings from DWARF only
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].confidence, 0.75); // DWARF only
        assert!(result[0].dwarf_die.is_some());
        assert!(result[0].source_map_entry.is_none());
    }

    #[test]
    fn test_correlate_dwarf_and_source_map_match() {
        let engine = CorrelationEngine::new();

        let dwarf_entries = vec![DwarfDebugEntry {
            die_offset: 200,
            tag: "DW_TAG_subprogram".to_string(),
            name: Some("matched_function".to_string()),
        }];

        let source_map_entries = vec![SourceMapEntry {
            generated_line: 15,
            generated_column: 10,
            original_line: 100,
            original_column: 20,
            source: "lib.rs".to_string(),
            name: Some("matched_function".to_string()),
        }];

        let result = engine
            .correlate(&dwarf_entries, &source_map_entries)
            .unwrap();

        // Should create high-confidence mapping from DWARF + source map match
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].confidence, 0.95); // High confidence match
        assert!(result[0].dwarf_die.is_some());
        assert!(result[0].source_map_entry.is_some());
        assert_eq!(result[0].source_file, PathBuf::from("lib.rs"));
        assert_eq!(result[0].source_location.line, 100);
    }

    #[test]
    fn test_estimate_function_index() {
        assert_eq!(estimate_function_index(0), 0);
        assert_eq!(estimate_function_index(100), 1);
        assert_eq!(estimate_function_index(250), 2);
        assert_eq!(estimate_function_index(1000), 10);
    }
}
