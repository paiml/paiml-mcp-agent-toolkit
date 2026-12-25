#![allow(unused)]
#![cfg_attr(coverage_nightly, coverage(off))]
//! Enhanced AST visitor that preserves real source locations and qualified names
//!
//! This module provides an enhanced visitor that extracts actual AST information
//! instead of generating placeholders, enabling MCP tools to query precise
//! code locations and symbol names.

use crate::services::context::AstItem;
use crate::services::source_line_index::FunctionSpans;
use std::path::{Path, PathBuf};
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{ItemEnum, ItemFn, ItemImpl, ItemMod, ItemStruct, ItemTrait, ItemUse, Visibility};

/// Enhanced AST visitor that preserves real source information
pub struct EnhancedAstVisitor {
    items: Vec<AstItem>,

    file_path: PathBuf,
    module_path: Vec<String>,
    /// Source text, used to resolve REAL 1-based line numbers.
    ///
    /// Without it the visitor had nothing to resolve against and fell back to
    /// an enumeration index -- see `resolve_line`.
    source: String,
    /// The lines of the functions that are still to come.
    spans: FunctionSpans,
    /// The lines that begin an `impl` block and are still to come.
    impl_lines: Vec<usize>,
    /// The type whose `impl` block is being read.
    owner: Option<String>,
}

impl EnhancedAstVisitor {
    /// Creates a new enhanced visitor for a given file
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(file_path: &Path, source: &str) -> Self {
        Self {
            items: Vec::new(),
            file_path: file_path.to_path_buf(),
            module_path: vec![],
            source: source.to_string(),
            spans: FunctionSpans::from_source(source),
            impl_lines: impl_lines(source),
            owner: None,
        }
    }

    /// Extracts all AST items with real source information
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn extract_items(mut self, syntax_tree: &syn::File) -> Vec<AstItem> {
        self.visit_file(syntax_tree);
        self.items
    }

    /// Gets visibility as a string
    fn get_visibility(&self, vis: &Visibility) -> String {
        match vis {
            Visibility::Public(_) => "pub".to_string(),
            Visibility::Restricted(r) => {
                if r.path.is_ident("crate") {
                    "pub(crate)".to_string()
                } else if r.path.is_ident("super") {
                    "pub(super)".to_string()
                } else if r.path.is_ident("self") {
                    "pub(self)".to_string()
                } else {
                    #[cfg(feature = "rust-ast")]
                    {
                        format!("pub(in {})", quote::quote!(#r.path))
                    }
                    #[cfg(not(feature = "rust-ast"))]
                    {
                        format!("pub(in {:?})", r.path)
                    }
                }
            }
            Visibility::Inherited => "private".to_string(),
        }
    }

    /// Resolves the real 1-based source line of `keyword name` in the file.
    ///
    /// This replaces `get_line`/`get_line_from_span_debug`, which parsed a
    /// `line: N` field out of a span's Debug string and, failing that, returned
    /// `self.items.len() + 1` -- an ENUMERATION INDEX. proc-macro2 only carries
    /// line information when its `span-locations` feature is enabled, and pmat
    /// does not enable it, so the Debug string never contained `line:` and the
    /// fallback fired every single time. `context --format json` therefore
    /// reported functions at lines 1,2,3,4,5 whose real lines were
    /// 6,651,776,777,778, while `quality-gate` reported the true lines for the
    /// same file. Any tool jumping to code from context JSON landed nowhere
    /// near the definition.
    ///
    /// Returns `None` when the declaration cannot be located, so the caller can
    /// omit the location rather than invent one. See
    /// contracts/pmat-no-fabrication-v1.yaml, `source_location_fidelity`.
    fn resolve_line(&self, keyword: &str, name: &str) -> Option<usize> {
        let needle_kw = format!("{keyword} ");
        for (idx, raw) in self.source.lines().enumerate() {
            let trimmed = raw.trim();
            let Some(pos) = trimmed.find(&needle_kw) else {
                continue;
            };
            let before = trimmed.get(..pos).unwrap_or_default();
            if before.contains("//") || before.contains("/*") {
                continue;
            }
            let after = trimmed.get(pos + needle_kw.len()..).unwrap_or_default();
            let end = after
                .find(|c: char| c == '(' || c == '<' || c == '{' || c == ':' || c.is_whitespace())
                .unwrap_or(after.len());
            if after.get(..end).unwrap_or_default().trim() == name {
                return Some(idx + 1);
            }
        }
        None
    }

    /// Line for a declaration, falling back to 0 ("unknown") rather than to a
    /// counter. Zero is outside any file's 1-based numbering, so a consumer can
    /// tell it apart from a real location; an index cannot be told apart.
    fn line_of(&self, keyword: &str, name: &str) -> usize {
        self.resolve_line(keyword, name).unwrap_or(0)
    }

    /// The line of the next `impl` block, if it names `owner`.
    fn line_of_impl(&mut self, owner: &str) -> usize {
        let text = |line: &usize| self.source.lines().nth(line - 1).unwrap_or_default();
        match (self.impl_lines.iter()).position(|line| text(line).contains(owner)) {
            Some(at) => self.impl_lines.drain(..=at).next_back().unwrap_or(0),
            None => 0,
        }
    }

    fn push_function(&mut self, signature: &syn::Signature, visibility: &Visibility) {
        let ident = signature.ident.to_string();
        let name = match &self.owner {
            Some(owner) => format!("{owner}::{ident}"),
            None => ident.clone(),
        };
        self.items.push(AstItem::Function {
            name: self.get_qualified_name(&name),
            visibility: self.get_visibility(visibility),
            is_async: signature.asyncness.is_some(),
            line: self
                .spans
                .take(&ident)
                .map_or(0, |span| span.start as usize),
        });
    }

    /// Creates a qualified name for the current module context
    fn get_qualified_name(&self, name: &str) -> String {
        if self.module_path.is_empty() {
            name.to_string()
        } else {
            format!("{}::{}", self.module_path.join("::"), name)
        }
    }
}

/// The lines that begin an `impl` block.
fn impl_lines(source: &str) -> Vec<usize> {
    let begins = |line: &str| {
        let line = line.trim_start().trim_start_matches("unsafe ");
        line.starts_with("impl ") || line.starts_with("impl<")
    };
    let lines = source.lines().enumerate();
    lines
        .filter(|(_, line)| begins(line))
        .map(|(at, _)| at + 1)
        .collect()
}

/// `quote!` writes `std :: vec :: Vec < u8 >`.
#[cfg(feature = "rust-ast")]
fn tidy(tokens: impl quote::ToTokens) -> String {
    let pairs = [
        (" :: ", "::"),
        (":: ", "::"),
        (" <", "<"),
        ("< ", "<"),
        (" >", ">"),
        ("& ", "&"),
        (" ,", ","),
    ];
    let text = tokens.to_token_stream().to_string();
    pairs
        .iter()
        .fold(text, |text, (from, to)| text.replace(from, to))
}

impl<'ast> Visit<'ast> for EnhancedAstVisitor {
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        // A function inside of a method is not a method.
        let owner = self.owner.take();
        self.push_function(&node.sig, &node.vis);
        syn::visit::visit_item_fn(self, node);
        self.owner = owner;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.push_function(&node.sig, &node.vis);
        syn::visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if node.default.is_some() {
            self.push_function(&node.sig, &Visibility::Inherited);
        }
        syn::visit::visit_trait_item_fn(self, node);
    }

    fn visit_item_struct(&mut self, node: &'ast ItemStruct) {
        let __line = self.line_of("struct", &node.ident.to_string());
        let name = self.get_qualified_name(&node.ident.to_string());
        let visibility = self.get_visibility(&node.vis);
        let fields_count = node.fields.len();
        let line = __line;

        // Extract derives
        let mut derives = Vec::new();
        for attr in &node.attrs {
            if attr.path().is_ident("derive") {
                if let Ok(syn::Meta::List(meta_list)) = attr.parse_args::<syn::Meta>() {
                    // Extract derive macro names
                    #[cfg(feature = "rust-ast")]
                    {
                        let tokens = quote::quote!(#meta_list);
                        let derive_str = tokens.to_string();
                        derives.push(derive_str);
                    }
                    #[cfg(not(feature = "rust-ast"))]
                    {
                        let derive_str = format!("{:?}", meta_list);
                        derives.push(derive_str);
                    }
                }
            }
        }

        self.items.push(AstItem::Struct {
            name,
            visibility,
            fields_count,
            derives,
            line,
        });

        syn::visit::visit_item_struct(self, node);
    }

    fn visit_item_enum(&mut self, node: &'ast ItemEnum) {
        let __line = self.line_of("enum", &node.ident.to_string());
        let name = self.get_qualified_name(&node.ident.to_string());
        let visibility = self.get_visibility(&node.vis);
        let variants_count = node.variants.len();
        let line = __line;

        self.items.push(AstItem::Enum {
            name,
            visibility,
            variants_count,
            line,
        });

        syn::visit::visit_item_enum(self, node);
    }

    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        let __line = self.line_of("trait", &node.ident.to_string());
        let name = self.get_qualified_name(&node.ident.to_string());
        let visibility = self.get_visibility(&node.vis);
        let line = __line;

        self.items.push(AstItem::Trait {
            name,
            visibility,
            line,
        });

        let outer = self.owner.replace(node.ident.to_string());
        syn::visit::visit_item_trait(self, node);
        self.owner = outer;
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        #[cfg(feature = "rust-ast")]
        let type_name = tidy(&node.self_ty);
        #[cfg(not(feature = "rust-ast"))]
        let type_name = format!("{:?}", node.self_ty);
        #[cfg(feature = "rust-ast")]
        let trait_name = node.trait_.as_ref().map(|(_, path, _)| tidy(path));
        #[cfg(not(feature = "rust-ast"))]
        let trait_name = node
            .trait_
            .as_ref()
            .map(|(_, path, _)| format!("{:?}", path));
        let owner = match &*node.self_ty {
            syn::Type::Path(path) => path.path.segments.last().map(|last| last.ident.to_string()),
            _ => None,
        };
        let owner = owner.unwrap_or_else(|| type_name.clone());
        let line = self.line_of_impl(&owner);

        self.items.push(AstItem::Impl {
            type_name,
            trait_name,
            line,
        });

        let outer = self.owner.replace(owner);
        syn::visit::visit_item_impl(self, node);
        self.owner = outer;
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let __line = self.line_of("mod", &node.ident.to_string());
        let name = node.ident.to_string();
        let visibility = self.get_visibility(&node.vis);
        let line = __line;

        self.items.push(AstItem::Module {
            name: self.get_qualified_name(&name),
            visibility,
            line,
        });

        // Track module path for nested items
        self.module_path.push(name);
        syn::visit::visit_item_mod(self, node);
        self.module_path.pop();
    }

    fn visit_item_use(&mut self, node: &'ast ItemUse) {
        #[cfg(feature = "rust-ast")]
        let path = quote::quote!(#node.tree).to_string();
        #[cfg(not(feature = "rust-ast"))]
        let path = format!("{:?}", node.tree);
        // A `use` has no ident to match; 0 means "not located" rather than a
        // counter masquerading as a line.
        let line = 0;

        self.items.push(AstItem::Use { path, line });

        syn::visit::visit_item_use(self, node);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    /// GH-2747: methods were missing, and an `impl` block had its source text for a name.
    #[test]
    fn methods_have_their_type_and_their_line() {
        let code = "trait T {\n    fn go(&self);\n    fn twice(&self) {}\n}\nstruct A<X>(X);\nimpl<X> T for A<X> {\n    \
                    fn go(&self) {\n        fn inner() {}\n    }\n}\nimpl std::fmt::Debug for B {\n    \
                    pub async fn go() {}\n}\nfn go() {}\n";
        let syntax = syn::parse_file(code).expect("test");
        let items = EnhancedAstVisitor::new(Path::new("a.rs"), code).extract_items(&syntax);
        let mut found = Vec::new();
        for item in &items {
            match item {
                AstItem::Function { name, line, .. } => found.push((name.clone(), *line)),
                AstItem::Impl {
                    type_name,
                    trait_name: Some(name),
                    line,
                } => found.push((format!("{name} for {type_name}"), *line)),
                _ => {}
            }
        }
        let expected = [
            ("T::twice", 3),
            ("T for A<X>", 6),
            ("A::go", 7),
            ("inner", 8),
            ("std::fmt::Debug for B", 11),
            ("B::go", 12),
            ("go", 14),
        ];
        assert_eq!(found, expected.map(|(name, line)| (name.to_string(), line)));
    }

    /// Test enhanced visitor extracts real function names
    #[test]
    fn test_extract_real_function_names() {
        let code = r#"
            /// Calculate complexity.
            pub fn calculate_complexity() -> u32 { 42 }
            async fn process_data(input: &str) -> Result<String, Error> { Ok(input.to_string()) }
            pub(crate) fn helper_function() {}
        "#;

        let syntax = syn::parse_file(code).unwrap();
        let visitor = EnhancedAstVisitor::new(Path::new("test.rs"), code);
        let items = visitor.extract_items(&syntax);

        assert_eq!(items.len(), 3);

        // Verify real names are extracted
        match &items[0] {
            AstItem::Function {
                name,
                visibility,
                is_async,
                ..
            } => {
                assert_eq!(name, "calculate_complexity");
                assert_eq!(visibility, "pub");
                assert!(!is_async);
            }
            _ => panic!("Expected Function"),
        }

        match &items[1] {
            AstItem::Function {
                name,
                visibility,
                is_async,
                ..
            } => {
                assert_eq!(name, "process_data");
                assert_eq!(visibility, "private");
                assert!(is_async);
            }
            _ => panic!("Expected Function"),
        }
    }

    /// Test enhanced visitor preserves module hierarchy
    #[test]
    fn test_preserve_module_hierarchy() {
        let code = r#"
            mod services {
                #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
                /// Service function.
                pub fn service_function() {}

                mod internal {
                    fn internal_helper() {}
                }
            }
        "#;

        let syntax = syn::parse_file(code).unwrap();
        let visitor = EnhancedAstVisitor::new(Path::new("test.rs"), code);
        let items = visitor.extract_items(&syntax);

        // Find the service_function
        let service_fn = items.iter().find(|item| {
            matches!(item, AstItem::Function { name, .. } if name.contains("service_function"))
        });

        assert!(service_fn.is_some());
        if let Some(AstItem::Function { name, .. }) = service_fn {
            assert_eq!(name, "services::service_function");
        }
    }

    /// Test enhanced visitor extracts struct information
    #[test]
    fn test_extract_struct_details() {
        let code = r#"
            #[derive(Debug, Clone)]
            /// Configuration.
            pub struct Configuration {
                pub name: String,
                value: u32,
                internal: bool,
            }
        "#;

        let syntax = syn::parse_file(code).unwrap();
        let visitor = EnhancedAstVisitor::new(Path::new("test.rs"), code);
        let items = visitor.extract_items(&syntax);

        assert_eq!(items.len(), 1);
        match &items[0] {
            AstItem::Struct {
                name,
                visibility,
                fields_count,
                ..
            } => {
                assert_eq!(name, "Configuration");
                assert_eq!(visibility, "pub");
                assert_eq!(*fields_count, 3);
            }
            _ => panic!("Expected Struct"),
        }
    }

    /// Test enhanced visitor handles complex visibility modifiers
    #[test]
    fn test_visibility_modifiers() {
        let code = r#"
            #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
            /// Public fn.
            pub fn public_fn() {}
            pub(crate) fn crate_fn() {}
            pub(super) fn super_fn() {}
            fn private_fn() {}
        "#;

        let syntax = syn::parse_file(code).unwrap();
        let visitor = EnhancedAstVisitor::new(Path::new("test.rs"), code);
        let items = visitor.extract_items(&syntax);

        let visibilities: Vec<String> = items
            .iter()
            .filter_map(|item| match item {
                AstItem::Function { visibility, .. } => Some(visibility.clone()),
                _ => None,
            })
            .collect();

        assert_eq!(
            visibilities,
            vec!["pub", "pub(crate)", "pub(super)", "private"]
        );
    }
}

/// Property tests for enhanced AST visitor
#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Property: visitor always produces valid AST items
        #[test]
        fn visitor_produces_valid_items(seed in 0u64..1000) {
            // Generate deterministic test code based on seed
            let code = generate_test_code(seed);

            if let Ok(syntax) = syn::parse_file(&code) {
                let visitor = EnhancedAstVisitor::new(Path::new("test.rs"), &code);
                let items = visitor.extract_items(&syntax);

                // All items should have non-empty names
                for item in &items {
                    match item {
                        AstItem::Function { name, .. } |
                        AstItem::Struct { name, .. } |
                        AstItem::Enum { name, .. } |
                        AstItem::Trait { name, .. } |
                        AstItem::Module { name, .. } => {
                            prop_assert!(!name.is_empty());
                        }
                        AstItem::Impl { type_name, .. } => {
                            prop_assert!(!type_name.is_empty());
                        }
                        AstItem::Use { path, .. } => {
                            prop_assert!(!path.is_empty());
                        }
                        _ => {}
                    }
                }
            }
        }

        /// Property: qualified names preserve module hierarchy
        #[test]
        fn qualified_names_preserve_hierarchy(module_depth in 0usize..5) {
            let code = generate_nested_modules(module_depth);

            if let Ok(syntax) = syn::parse_file(&code) {
                let visitor = EnhancedAstVisitor::new(Path::new("test.rs"), &code);
                let items = visitor.extract_items(&syntax);

                // Functions in nested modules should have qualified names
                for item in &items {
                    if let AstItem::Function { name, .. } = item {
                        let separators = name.matches("::").count();
                        prop_assert!(separators <= module_depth);
                    }
                }
            }
        }
    }

    fn generate_test_code(seed: u64) -> String {
        let fn_count = (seed % 5) + 1;
        let mut code = String::new();

        for i in 0..fn_count {
            code.push_str(&format!("fn function_{}() {{}}\n", i));
        }

        if seed.is_multiple_of(3) {
            code.push_str("pub struct TestStruct { field: u32 }\n");
        }

        if seed.is_multiple_of(5) {
            code.push_str("enum TestEnum { Variant1, Variant2 }\n");
        }

        code
    }

    fn generate_nested_modules(depth: usize) -> String {
        let mut code = String::new();
        let mut indent = String::new();

        for i in 0..depth {
            code.push_str(&format!("{}mod level_{} {{\n", indent, i));
            indent.push_str("    ");
        }

        code.push_str(&format!("{}fn nested_function() {{}}\n", indent));

        for _ in 0..depth {
            indent.truncate(indent.len().saturating_sub(4));
            code.push_str(&format!("{}}}\n", indent));
        }

        code
    }
}
