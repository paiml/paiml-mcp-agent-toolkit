#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests { use std::path::Path;
    use super::*;
    use std::path::PathBuf;



    #[test]
    fn test_qualified_name_parsing() {
        let qname = QualifiedName::from_string("std::collections::HashMap").unwrap();
        assert_eq!(qname.module_path, vec!["std", "collections"]);
        assert_eq!(qname.name, "HashMap");
        assert_eq!(qname.to_string(), "std::collections::HashMap");
    }


    // ============ SymbolTable Tests ============



    #[test]
    fn test_symbol_table_debug() {
        let table = SymbolTable::new();
        let debug = format!("{:?}", table);
        assert!(debug.contains("SymbolTable"));
    }















    // ============ SymbolTableBuilder Tests ============




    // ============ Module Path Inference Tests ============












}

