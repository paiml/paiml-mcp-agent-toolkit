#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    // Helper to create test items
    fn create_function(name: &str, visibility: &str, is_async: bool, line: usize) -> AstItem {
        AstItem::Function {
            name: name.to_string(),
            visibility: visibility.to_string(),
            is_async,
            line,
        }
    }

    fn create_struct(name: &str, visibility: &str, fields_count: usize, line: usize) -> AstItem {
        AstItem::Struct {
            name: name.to_string(),
            visibility: visibility.to_string(),
            fields_count,
            derives: vec![],
            line,
        }
    }

    fn create_enum(name: &str, visibility: &str, line: usize) -> AstItem {
        AstItem::Enum {
            name: name.to_string(),
            visibility: visibility.to_string(),
            variants_count: 3,
            line,
        }
    }

    fn create_trait(name: &str, visibility: &str, line: usize) -> AstItem {
        AstItem::Trait {
            name: name.to_string(),
            visibility: visibility.to_string(),
            line,
        }
    }

    fn create_impl(type_name: &str, trait_name: Option<&str>, line: usize) -> AstItem {
        AstItem::Impl {
            type_name: type_name.to_string(),
            trait_name: trait_name.map(|s| s.to_string()),
            line,
        }
    }

    fn create_use(path: &str, line: usize) -> AstItem {
        AstItem::Use {
            path: path.to_string(),
            line,
        }
    }

    fn create_module(name: &str, visibility: &str, line: usize) -> AstItem {
        AstItem::Module {
            name: name.to_string(),
            visibility: visibility.to_string(),
            line,
        }
    }

    fn create_import(module: &str, line: usize) -> AstItem {
        AstItem::Import {
            module: module.to_string(),
            items: vec![],
            alias: None,
            line,
        }
    }

    // === extract_name Tests ===

    #[test]
    fn test_extract_name() {
        let item = AstItem::Function {
            name: "test_func".to_string(),
            visibility: "pub".to_string(),
            is_async: false,
            line: 10,
        };
        assert_eq!(extract_name(&item), "test_func");
    }

    #[test]
    fn test_extract_name_struct() {
        let item = create_struct("MyStruct", "pub", 3, 5);
        assert_eq!(extract_name(&item), "MyStruct");
    }

    #[test]
    fn test_extract_name_enum() {
        let item = create_enum("MyEnum", "pub(crate)", 10);
        assert_eq!(extract_name(&item), "MyEnum");
    }

    #[test]
    fn test_extract_name_trait() {
        let item = create_trait("MyTrait", "pub", 15);
        assert_eq!(extract_name(&item), "MyTrait");
    }

    #[test]
    fn test_extract_name_impl() {
        let item = create_impl("MyType", None, 20);
        assert_eq!(extract_name(&item), "MyType");
    }

    #[test]
    fn test_extract_name_use() {
        let item = create_use("std::collections::HashMap", 25);
        assert_eq!(extract_name(&item), "std::collections::HashMap");
    }

    #[test]
    fn test_extract_name_module() {
        let item = create_module("my_module", "pub", 30);
        assert_eq!(extract_name(&item), "my_module");
    }

    #[test]
    fn test_extract_name_import() {
        let item = create_import("external_crate", 35);
        assert_eq!(extract_name(&item), "external_crate");
    }

    // === extract_kind Tests ===

    #[test]
    fn test_extract_kind() {
        let item = AstItem::Struct {
            name: "TestStruct".to_string(),
            visibility: "pub".to_string(),
            fields_count: 3,
            derives: vec![],
            line: 5,
        };
        assert_eq!(extract_kind(&item), "struct");
    }

    #[test]
    fn test_extract_kind_function() {
        let item = create_function("test", "pub", false, 1);
        assert_eq!(extract_kind(&item), "function");
    }

    #[test]
    fn test_extract_kind_enum() {
        let item = create_enum("MyEnum", "pub", 1);
        assert_eq!(extract_kind(&item), "enum");
    }

    #[test]
    fn test_extract_kind_trait() {
        let item = create_trait("MyTrait", "pub", 1);
        assert_eq!(extract_kind(&item), "trait");
    }

    #[test]
    fn test_extract_kind_impl() {
        let item = create_impl("MyType", None, 1);
        assert_eq!(extract_kind(&item), "impl");
    }

    #[test]
    fn test_extract_kind_use() {
        let item = create_use("std::io", 1);
        assert_eq!(extract_kind(&item), "use");
    }

    #[test]
    fn test_extract_kind_module() {
        let item = create_module("mod1", "pub", 1);
        assert_eq!(extract_kind(&item), "module");
    }

    #[test]
    fn test_extract_kind_import() {
        let item = create_import("crate1", 1);
        assert_eq!(extract_kind(&item), "import");
    }

    // === extract_visibility Tests ===

    // === extract_line Tests ===

    // === extract_complexity Tests ===

    #[test]
    fn test_extract_complexity_function() {
        let item = create_function("test", "pub", false, 1);
        assert_eq!(extract_complexity(&item), 5);
    }

    #[test]
    fn test_extract_complexity_impl() {
        let item = create_impl("Test", None, 1);
        assert_eq!(extract_complexity(&item), 3);
    }

    #[test]
    fn test_extract_complexity_struct() {
        let item = create_struct("Test", "pub", 0, 1);
        assert_eq!(extract_complexity(&item), 2);
    }

    #[test]
    fn test_extract_complexity_enum() {
        let item = create_enum("Test", "pub", 1);
        assert_eq!(extract_complexity(&item), 2);
    }

    #[test]
    fn test_extract_complexity_trait() {
        let item = create_trait("Test", "pub", 1);
        assert_eq!(extract_complexity(&item), 2);
    }

    #[test]
    fn test_extract_complexity_module() {
        let item = create_module("test", "pub", 1);
        assert_eq!(extract_complexity(&item), 1);
    }

    #[test]
    fn test_extract_complexity_use() {
        let item = create_use("std::io", 1);
        assert_eq!(extract_complexity(&item), 1);
    }

    #[test]
    fn test_extract_complexity_import() {
        let item = create_import("crate1", 1);
        assert_eq!(extract_complexity(&item), 1);
    }

    // === extract_all_info Tests ===

    // === is_function Tests ===

    // === is_struct Tests ===

    // === is_enum Tests ===

    // === is_trait Tests ===

    // === is_impl Tests ===

    // === is_module Tests ===

    // === is_async Tests ===

}
