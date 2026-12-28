// Property-based tests for Template system - TICKET-PMAT-5002

use super::*;
use proptest::prelude::*;

// Generator for valid project names (same as in scaffold property_tests)
fn valid_project_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,63}".prop_map(|s| s.to_string())
}

// Generator for author names
fn valid_author() -> impl Strategy<Value = String> {
    "[A-Za-z ]{3,30}".prop_map(|s| s.to_string())
}

proptest! {
    #[test]
    fn prop_pforge_yaml_valid(
        name in valid_project_name(),
        author in valid_author()
    ) {
        let template = Template::pforge_yaml();
        let mut vars = HashMap::new();
        vars.insert("project_name".into(), name.clone());
        vars.insert("author".into(), author);
        vars.insert("description".into(), "Test project".into());

        let rendered = template.render(&vars).unwrap();

        // Property: Rendered output is valid YAML
        let parsed: crate::yaml::Value = crate::yaml::from_str(&rendered).unwrap();
        prop_assert!(parsed.is_object());

        // Property: Contains expected structure
        prop_assert!(parsed.get("forge").is_some());
        prop_assert_eq!(parsed["forge"]["name"].as_str(), Some(name.as_str()));
    }

    #[test]
    fn prop_cargo_toml_contains_name(
        name in valid_project_name(),
        author in valid_author()
    ) {
        let template = Template::cargo_toml();
        let mut vars = HashMap::new();
        vars.insert("project_name".into(), name.clone());
        vars.insert("author".into(), author);

        let rendered = template.render(&vars).unwrap();

        // Property: Contains package name
        let package_name = format!("name = \"{}\"", name);
        prop_assert!(rendered.contains(&package_name));

        // Property: Contains required sections
        prop_assert!(rendered.contains("[package]"));
        prop_assert!(rendered.contains("[dependencies]"));
    }

    #[test]
    fn prop_handler_compiles_syntax(
        handler_name in "[A-Z][a-zA-Z]{3,20}"
    ) {
        let template = Template::handler_rs();
        let mut vars = HashMap::new();
        vars.insert("handler_name".into(), handler_name.clone());
        vars.insert("handler_description".into(), "Test handler".into());

        let rendered = template.render(&vars).unwrap();

        // Property: Contains expected Rust syntax
        let input_struct = format!("pub struct {}Input", handler_name);
        let output_struct = format!("pub struct {}Output", handler_name);
        prop_assert!(rendered.contains(&input_struct));
        prop_assert!(rendered.contains(&output_struct));
        prop_assert!(rendered.contains("pub async fn execute"));

        // Property: Has test module
        prop_assert!(rendered.contains("#[cfg(test)]"));
        prop_assert!(rendered.contains("#[tokio::test]"));
    }

    #[test]
    fn prop_wasm_cargo_has_cdylib(name in valid_project_name(), author in valid_author()) {
        let template = Template::wasm_cargo_toml();
        let mut vars = HashMap::new();
        vars.insert("project_name".into(), name);
        vars.insert("author".into(), author);

        let rendered = template.render(&vars).unwrap();

        // Property: WASM projects have cdylib crate type
        prop_assert!(rendered.contains("cdylib"));
        prop_assert!(rendered.contains("wasm-bindgen"));
    }

    #[test]
    fn prop_wasm_makefile_has_targets(name in valid_project_name()) {
        let template = Template::wasm_makefile();
        let mut vars = HashMap::new();
        vars.insert("project_name".into(), name);

        let rendered = template.render(&vars).unwrap();

        // Property: WASM Makefile has required targets
        prop_assert!(rendered.contains("wasm-full"));
        prop_assert!(rendered.contains("quality"));
        prop_assert!(rendered.contains("wasm32-unknown-unknown"));
    }

    #[test]
    fn prop_wasm_lib_valid_rust(name in valid_project_name()) {
        let template = Template::wasm_lib_rs();
        let mut vars = HashMap::new();
        vars.insert("project_name".into(), name);
        vars.insert("description".into(), "Test".into());

        let rendered = template.render(&vars).unwrap();

        // Property: Contains valid Rust WASM structure
        prop_assert!(rendered.contains("#[wasm_bindgen]"));
        prop_assert!(rendered.contains("use wasm_bindgen::prelude::*;"));
        prop_assert!(rendered.contains("pub fn process"));
    }
}
